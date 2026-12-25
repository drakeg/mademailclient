//! One receive worker, replaceable selection and bounded account refresh queue; UI IDs never serve as IMAP UIDs.
use super::{FlagChange, Flags, Folder, Page, Reference};
use crate::accounts;
use made_mail_core::{Account, Mailbox, Message, MessageKey};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc,
};
#[derive(Clone)]
enum Request {
    Page {
        account: String,
        folder: String,
        list: bool,
    },
    Older {
        account: String,
        cursor: Reference,
    },
    Body {
        key: MessageKey,
        reference: Reference,
    },
    Flag {
        key: MessageKey,
        reference: Reference,
        change: FlagChange,
    },
}
impl Request {
    fn account(&self) -> &str {
        match self {
            Self::Page { account, .. } | Self::Older { account, .. } => account,
            Self::Body { key, .. } | Self::Flag { key, .. } => &key.account,
        }
    }
}
enum Answer {
    Page(Page),
    Body(String),
    Flags(Flags),
}
struct Pending {
    generation: u64,
    request: Request,
    receiver: mpsc::Receiver<Result<Answer, &'static str>>,
}
#[derive(Default)]
pub struct Receiving {
    pub folders: HashMap<String, Vec<Folder>>,
    references: HashMap<MessageKey, Reference>,
    labels: HashMap<String, String>,
    worker: Option<Pending>,
    queued: Option<Request>,
    refresh_queue: VecDeque<Request>,
    generation: u64,
    next_id: u64,
    exhausted: HashSet<(String, String)>,
    uncertain: HashSet<MessageKey>,
    pub action_status: String,
}
impl Receiving {
    pub fn load_account(&mut self, id: String, label: String) {
        self.labels.insert(id.clone(), label);
        self.enqueue(Request::Page {
            account: id,
            folder: "INBOX".into(),
            list: true,
        });
    }
    pub fn folder(&mut self, account: &str, path: &str) {
        if self.labels.contains_key(account) {
            self.enqueue(Request::Page {
                account: account.into(),
                folder: path.into(),
                list: false,
            });
        }
    }
    pub fn open(&mut self, key: &MessageKey) {
        if let Some(reference) = self.references.get(key) {
            self.enqueue(Request::Body {
                key: key.clone(),
                reference: reference.clone(),
            });
        }
    }
    pub fn can_auto_refresh(&self) -> bool {
        !self.labels.is_empty()
            && self.worker.is_none()
            && self.queued.is_none()
            && self.refresh_queue.is_empty()
    }
    pub fn flag_unavailable(&self, key: &MessageKey) -> Option<&'static str> {
        if !self.references.contains_key(key) {
            Some("Select a loaded server message.")
        } else if self.uncertain.contains(key) {
            Some("Refresh this folder to confirm its flags before changing them again.")
        } else if self.worker.is_some() || self.queued.is_some() || !self.refresh_queue.is_empty() {
            Some("Wait for the current mail operation.")
        } else {
            None
        }
    }
    pub fn flag(&mut self, key: &MessageKey, change: FlagChange) {
        if self.flag_unavailable(key).is_none()
            && let Some(reference) = self.references.get(key).cloned()
        {
            self.enqueue(Request::Flag {
                key: key.clone(),
                reference,
                change,
            });
            self.action_status = "Changing message flag on server…".into();
        }
    }
    pub fn refresh(&mut self, scope: &made_mail_core::Scope) {
        if matches!(self.queued, Some(Request::Flag { .. })) {
            return;
        }
        match scope {
            made_mail_core::Scope::Inbox(account) => self.folder(account, "INBOX"),
            made_mail_core::Scope::Folder { account, path } => self.folder(account, path),
            made_mail_core::Scope::AllInboxes => {
                let mut accounts: Vec<_> = self.labels.keys().cloned().collect();
                accounts.sort();
                self.generation += 1;
                self.queued = None;
                self.refresh_queue = accounts
                    .into_iter()
                    .map(|account| Request::Page {
                        account,
                        folder: "INBOX".into(),
                        list: true,
                    })
                    .collect();
            }
        }
    }
    pub fn older_unavailable(&self, scope: &made_mail_core::Scope) -> Option<&'static str> {
        if self.worker.is_some() || self.queued.is_some() || !self.refresh_queue.is_empty() {
            return Some("Loading mail…");
        }
        let (account, folder) = match scope {
            made_mail_core::Scope::Inbox(account) => (account, "INBOX"),
            made_mail_core::Scope::Folder { account, path } => (account, path.as_str()),
            _ => return Some("Choose an individual folder to load older messages."),
        };
        if self.exhausted.contains(&(account.clone(), folder.into())) {
            return Some("No older messages. Refresh to check again.");
        }
        let references: Vec<_> = self
            .references
            .iter()
            .filter(|(key, reference)| &key.account == account && reference.folder == folder)
            .map(|(_, reference)| reference)
            .collect();
        if references.is_empty() {
            Some("Load this folder before requesting older messages.")
        } else if references.len() >= 1000 {
            Some("Loaded message limit reached (1,000). Refresh to reset.")
        } else if references.iter().any(|reference| reference.uid == 1) {
            Some("No older messages. Refresh to check again.")
        } else {
            None
        }
    }
    pub fn load_older(&mut self, scope: &made_mail_core::Scope) {
        if self.older_unavailable(scope).is_some() {
            return;
        }
        let (account, folder) = match scope {
            made_mail_core::Scope::Inbox(account) => (account, "INBOX"),
            made_mail_core::Scope::Folder { account, path } => (account, path.as_str()),
            _ => return,
        };
        if let Some(cursor) = self
            .references
            .iter()
            .filter(|(k, r)| &k.account == account && r.folder == folder)
            .map(|(_, r)| r)
            .min_by_key(|r| r.uid)
            .cloned()
        {
            self.enqueue(Request::Older {
                account: account.clone(),
                cursor,
            });
        }
    }
    pub fn is_remote(&self, key: &MessageKey) -> bool {
        self.references.contains_key(key)
    }
    pub fn remove(&mut self, id: &str, mailbox: &mut Mailbox) {
        self.labels.remove(id);
        self.exhausted.retain(|(account, _)| account != id);
        self.folders.remove(id);
        self.references.retain(|k, _| k.account != id);
        self.uncertain.retain(|k| k.account != id);
        mailbox.accounts.retain(|a| a.id != id);
        mailbox.messages.retain(|m| m.key.account != id);
        if self.queued.as_ref().is_some_and(|r| r.account() == id) {
            if matches!(self.queued, Some(Request::Flag { .. })) {
                self.action_status =
                    "Pending flag change cancelled because the account was removed.".into();
            }
            self.queued = None;
        }
        self.refresh_queue.retain(|r| r.account() != id);
        // An already authenticated request may finish, but cannot repopulate the removed account.
        self.generation += 1;
    }
    fn enqueue(&mut self, request: Request) {
        if matches!(self.queued, Some(Request::Flag { .. })) {
            return;
        }
        self.generation += 1;
        self.refresh_queue.clear();
        self.queued = Some(request);
    }
    pub fn poll(
        &mut self,
        mailbox: &mut Mailbox,
        status: &mut String,
        ctx: &eframe::egui::Context,
    ) {
        if let Some(worker) = &self.worker {
            let result = match worker.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(if matches!(worker.request, Request::Flag { .. }) {
                        "Flag change not confirmed. Refresh this folder before trying again."
                    } else {
                        "Receiving stopped. Refresh to try again."
                    }))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let Some(worker) = self.worker.take() else {
                    return;
                };
                if let Request::Flag { key, reference, .. } = &worker.request {
                    // Selection changes do not hide a submitted write result. An account removed
                    // in the meantime cannot be repopulated.
                    if self.references.get(key) == Some(reference)
                        && self.labels.contains_key(&key.account)
                    {
                        match result.and_then(|answer| self.apply(&worker.request, answer, mailbox))
                        {
                            Ok(()) => self.action_status = "Server confirmed message flags.".into(),
                            Err(error) => {
                                self.uncertain.insert(key.clone());
                                self.action_status = error.into();
                            }
                        }
                    } else {
                        self.action_status =
                            "Account or message changed during flag operation. Refresh to confirm."
                                .into();
                    }
                } else if worker.generation == self.generation
                    && self.labels.contains_key(worker.request.account())
                {
                    match result.and_then(|answer| self.apply(&worker.request, answer, mailbox)) {
                        Ok(()) => {
                            *status = "Mail loaded · up to 1,000 loaded messages per folder".into()
                        }
                        Err(error) => *status = error.into(),
                    }
                }
            }
        }
        if self.worker.is_none()
            && let Some(request) = self
                .queued
                .take()
                .or_else(|| self.refresh_queue.pop_front())
        {
            let (tx, receiver) = mpsc::channel();
            let task = request.clone();
            let ctx = ctx.clone();
            self.worker = Some(Pending {
                generation: self.generation,
                request,
                receiver,
            });
            *status = "Loading mail securely…".into();
            std::thread::spawn(move || {
                // Release the credential-store lock before network I/O; only this account is loaded.
                let settings = accounts::OsStore::open()
                    .and_then(|store| accounts::load(&store, task.account()));
                let result = settings.and_then(|settings| match &task {
                    Request::Page { folder, list, .. } => {
                        super::page(&settings, folder, *list).map(Answer::Page)
                    }
                    Request::Older { cursor, .. } => {
                        super::older(&settings, cursor).map(Answer::Page)
                    }
                    Request::Flag {
                        reference, change, ..
                    } => super::change_flag(&settings, reference, *change).map(Answer::Flags),
                    Request::Body { reference, .. } => {
                        super::body(&settings, reference).map(Answer::Body)
                    }
                });
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
    }
    fn apply(
        &mut self,
        request: &Request,
        answer: Answer,
        mailbox: &mut Mailbox,
    ) -> Result<(), &'static str> {
        match (request, answer) {
            (
                Request::Page {
                    account, folder, ..
                },
                Answer::Page(page),
            ) => {
                // Reset exhaustion for replaced/evicted pages; preserve the other cached scope.
                self.exhausted.retain(|(id, path)| {
                    id != account
                        || (path.eq_ignore_ascii_case("INBOX")
                            != folder.eq_ignore_ascii_case("INBOX"))
                });
                // Keep each Inbox plus at most one additional folder per account in memory.
                let keep = |key: &MessageKey, path: &str| {
                    key.account != *account
                        || (path.eq_ignore_ascii_case("INBOX")
                            != folder.eq_ignore_ascii_case("INBOX"))
                };
                let previous: HashMap<_, _> = self
                    .references
                    .iter()
                    .filter(|(key, r)| key.account == *account && r.folder == *folder)
                    .map(|(key, r)| ((r.validity, r.uid), key.clone()))
                    .collect();
                let cached_bodies: HashMap<_, _> = mailbox
                    .messages
                    .iter()
                    .filter(|m| m.key.account == *account && m.folder == *folder)
                    .filter_map(|m| {
                        self.references
                            .get(&m.key)
                            .map(|r| (m.key.clone(), (r.clone(), m.body.clone())))
                    })
                    .collect();
                mailbox.messages.retain(|m| keep(&m.key, &m.folder));
                self.references.retain(|key, r| keep(key, &r.folder));
                self.uncertain
                    .retain(|key| self.references.contains_key(key));
                if !mailbox.accounts.iter().any(|a| a.id == *account) {
                    mailbox.accounts.push(Account {
                        id: account.clone(),
                        label: self.labels.get(account).cloned().unwrap_or_default(),
                    });
                }
                if let Some(folders) = page.folders {
                    self.folders.insert(account.clone(), folders);
                }
                for header in page.headers {
                    let key = if let Some(key) =
                        previous.get(&(header.reference.validity, header.reference.uid))
                    {
                        key.clone()
                    } else {
                        self.next_id = self
                            .next_id
                            .checked_add(1)
                            .ok_or("Session message limit reached. Restart the evaluation.")?;
                        MessageKey {
                            account: account.clone(),
                            id: self.next_id,
                        }
                    };
                    let body = cached_bodies.get(&key)
                        .filter(|(reference, _)| reference == &header.reference)
                        .map(|(_, body)| body.clone())
                        .unwrap_or_else(|| "Select this message to load its text. Messages larger than 1 MiB cannot be opened in this evaluation.".into());
                    self.references.insert(key.clone(), header.reference);
                    mailbox.messages.push(Message {
                        key,
                        sender: header.sender,
                        subject: header.subject,
                        body,
                        folder: folder.clone(),
                        unread: header.unread,
                        flagged: header.flagged,
                    });
                }
            }
            (Request::Older { account, cursor }, Answer::Page(page)) => {
                if !self
                    .references
                    .iter()
                    .any(|(k, r)| k.account == *account && r == cursor)
                {
                    return Err("Folder changed. Refresh before loading older mail.");
                }
                if page.headers.is_empty() {
                    self.exhausted
                        .insert((account.clone(), cursor.folder.clone()));
                    return Ok(());
                }
                let loaded = self
                    .references
                    .iter()
                    .filter(|(k, r)| k.account == *account && r.folder == cursor.folder)
                    .count();
                if loaded + page.headers.len() > 1000 {
                    return Err(
                        "Loaded message limit reached (1,000 per folder). Refresh to reset.",
                    );
                }
                for header in page.headers {
                    if header.reference.validity != cursor.validity
                        || header.reference.folder != cursor.folder
                        || header.reference.uid >= cursor.uid
                    {
                        return Err("Unexpected older message identity.");
                    }
                    if self.references.iter().any(|(k, r)| {
                        k.account == *account
                            && r.folder == cursor.folder
                            && r.uid == header.reference.uid
                    }) {
                        continue;
                    }
                    self.next_id = self
                        .next_id
                        .checked_add(1)
                        .ok_or("Session message limit reached.")?;
                    let key = MessageKey {
                        account: account.clone(),
                        id: self.next_id,
                    };
                    self.references.insert(key.clone(), header.reference);
                    mailbox.messages.push(Message {
                        key,
                        sender: header.sender,
                        subject: header.subject,
                        body: "Select this message to load its text.".into(),
                        folder: cursor.folder.clone(),
                        unread: header.unread,
                        flagged: header.flagged,
                    });
                }
            }
            (Request::Flag { key, reference, .. }, Answer::Flags(flags)) => {
                if self.references.get(key) != Some(reference) {
                    return Err("Message changed. Refresh the folder.");
                }
                let message = mailbox
                    .messages
                    .iter_mut()
                    .find(|m| &m.key == key)
                    .ok_or("Message is no longer loaded.")?;
                message.unread = flags.unread;
                message.flagged = flags.flagged;
                self.uncertain.remove(key);
            }
            (Request::Body { key, reference }, Answer::Body(body)) => {
                if self.references.get(key) != Some(reference) {
                    return Err("Folder changed. Select the message again.");
                }
                // Bound body cache to one selected message; previously viewed messages can be reloaded.
                for message in &mut mailbox.messages {
                    if &message.key == key {
                        message.body = body.clone();
                    } else {
                        message.body = "Select this message to load its text.".into();
                    }
                }
            }
            _ => return Err("Unexpected receiving result."),
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn page(folder: &str) -> Page {
        Page {
            folders: None,
            headers: vec![super::super::Header {
                reference: Reference {
                    folder: folder.into(),
                    validity: 1,
                    uid: 1,
                    size: 12,
                },
                sender: "Fixture".into(),
                subject: folder.into(),
                unread: true,
                flagged: false,
            }],
        }
    }
    #[test]
    fn auto_refresh_requires_loaded_accounts_and_idle_queue() {
        let mut state = Receiving::default();
        assert!(!state.can_auto_refresh());
        state.load_account("a".into(), "A".into());
        assert!(!state.can_auto_refresh());
        state.queued = None;
        assert!(state.can_auto_refresh());
        state.refresh(&made_mail_core::Scope::AllInboxes);
        assert!(!state.can_auto_refresh());
    }
    #[test]
    fn pagination_exhaustion_is_scoped_and_refresh_resets_it() {
        let mut state = Receiving::default();
        let mut mail = Mailbox::sample();
        let scope = made_mail_core::Scope::Inbox("a".into());
        assert!(state.older_unavailable(&scope).is_some());
        let mut first = page("INBOX");
        first.headers[0].reference.uid = 10;
        let cursor = first.headers[0].reference.clone();
        let refresh = Request::Page {
            account: "a".into(),
            folder: "INBOX".into(),
            list: false,
        };
        state
            .apply(&refresh, Answer::Page(first), &mut mail)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(state.older_unavailable(&scope).is_none());
        state.load_older(&scope);
        let generation = state.generation;
        state.load_older(&scope);
        assert_eq!(
            state.generation, generation,
            "Repeated clicks must not supersede pending pagination"
        );
        assert_eq!(state.older_unavailable(&scope), Some("Loading mail…"));
        state.queued = None;
        state
            .apply(
                &Request::Older {
                    account: "a".into(),
                    cursor,
                },
                Answer::Page(Page {
                    folders: None,
                    headers: vec![],
                }),
                &mut mail,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(state.older_unavailable(&scope).is_some());
        state.load_older(&scope);
        assert!(state.queued.is_none());
        state.exhausted.insert(("b".into(), "INBOX".into()));
        let mut replacement = page("INBOX");
        replacement.headers[0].reference.uid = 20;
        state
            .apply(&refresh, Answer::Page(replacement), &mut mail)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(state.older_unavailable(&scope).is_none());
        assert!(state.exhausted.contains(&("b".into(), "INBOX".into())));
        state.remove("b", &mut mail);
        assert!(!state.exhausted.contains(&("b".into(), "INBOX".into())));
    }
    #[test]
    fn uid_one_and_cache_cap_prevent_more_pagination() {
        let mut state = Receiving::default();
        let scope = made_mail_core::Scope::Inbox("a".into());
        for uid in 2..1002 {
            state.references.insert(
                MessageKey {
                    account: "a".into(),
                    id: u64::from(uid),
                },
                Reference {
                    folder: "INBOX".into(),
                    validity: 1,
                    uid,
                    size: 12,
                },
            );
        }
        assert!(
            state
                .older_unavailable(&scope)
                .is_some_and(|reason| reason.contains("1,000"))
        );
        state.references.clear();
        state.references.insert(
            MessageKey {
                account: "a".into(),
                id: 1,
            },
            Reference {
                folder: "INBOX".into(),
                validity: 1,
                uid: 1,
                size: 12,
            },
        );
        assert!(
            state
                .older_unavailable(&scope)
                .is_some_and(|reason| reason.starts_with("No older"))
        );
    }
    #[test]
    fn older_page_appends_without_duplicates() {
        let mut state = Receiving::default();
        let mut mail = Mailbox {
            accounts: vec![],
            messages: vec![],
        };
        let mut first = page("INBOX");
        first.headers[0].reference.uid = 10;
        let cursor = first.headers[0].reference.clone();
        state
            .apply(
                &Request::Page {
                    account: "a".into(),
                    folder: "INBOX".into(),
                    list: false,
                },
                Answer::Page(first),
                &mut mail,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let request = Request::Older {
            account: "a".into(),
            cursor,
        };
        for _ in 0..2 {
            state
                .apply(&request, Answer::Page(page("INBOX")), &mut mail)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(mail.messages.len(), 2);
    }
    #[test]
    fn same_uid_in_two_folders_never_reuses_ui_identity() {
        let mut state = Receiving::default();
        state.labels.insert("a".into(), "a@example.invalid".into());
        let mut mail = Mailbox {
            accounts: vec![],
            messages: vec![],
        };
        for folder in ["INBOX", "Archive"] {
            let request = Request::Page {
                account: "a".into(),
                folder: folder.into(),
                list: false,
            };
            state
                .apply(&request, Answer::Page(page(folder)), &mut mail)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(mail.messages.len(), 2);
        assert_ne!(mail.messages[0].key, mail.messages[1].key);
        let old = mail.messages[1].key.clone();
        let reference = state.references[&old].clone();
        state
            .apply(
                &Request::Page {
                    account: "a".into(),
                    folder: "Other".into(),
                    list: false,
                },
                Answer::Page(page("Other")),
                &mut mail,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            state
                .apply(
                    &Request::Body {
                        key: old,
                        reference
                    },
                    Answer::Body("stale".into()),
                    &mut mail
                )
                .is_err()
        );
        assert!(!mail.messages.iter().any(|m| m.body == "stale"));
    }
    #[test]
    fn pending_selection_is_replaced_and_removal_clears_data() {
        let mut state = Receiving::default();
        let mut mail = Mailbox::sample();
        state.load_account("sample-a".into(), "fixture".into());
        state.folder("sample-a", "Archive");
        assert!(matches!(state.queued,Some(Request::Page{ref folder,..})if folder=="Archive"));
        state.remove("sample-a", &mut mail);
        assert!(state.queued.is_none());
        assert!(mail.messages.iter().all(|m| m.key.account != "sample-a"));
    }
    #[test]
    fn refresh_preserves_identity_and_other_folder_but_not_replaced_uidvalidity() {
        let mut state = Receiving::default();
        let mut mail = Mailbox {
            accounts: vec![],
            messages: vec![],
        };
        for folder in ["INBOX", "Archive", "INBOX"] {
            let request = Request::Page {
                account: "a".into(),
                folder: folder.into(),
                list: false,
            };
            state
                .apply(&request, Answer::Page(page(folder)), &mut mail)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(mail.messages.len(), 2);
        let inbox = mail
            .messages
            .iter()
            .find(|m| m.folder == "INBOX")
            .unwrap_or_else(|| panic!("missing inbox"));
        assert_eq!(inbox.key.id, 1);
        let mut changed = page("INBOX");
        changed.headers[0].reference.validity = 2;
        state
            .apply(
                &Request::Page {
                    account: "a".into(),
                    folder: "INBOX".into(),
                    list: false,
                },
                Answer::Page(changed),
                &mut mail,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(mail.messages.iter().all(|m| m.key.id != 1));
    }
    #[test]
    fn unified_refresh_queues_every_account_and_selection_cancels_batch() {
        let mut state = Receiving::default();
        state.load_account("b".into(), "B".into());
        state.load_account("a".into(), "A".into());
        state.refresh(&made_mail_core::Scope::AllInboxes);
        assert!(state.queued.is_none());
        assert_eq!(
            state
                .refresh_queue
                .iter()
                .map(Request::account)
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        state.folder("a", "Archive");
        assert!(state.refresh_queue.is_empty());
    }
    #[test]
    fn obsolete_worker_reply_cannot_populate_the_mailbox() {
        let mut state = Receiving::default();
        state.labels.insert("a".into(), "fixture".into());
        let (tx, receiver) = mpsc::channel();
        state.worker = Some(Pending {
            generation: 0,
            request: Request::Page {
                account: "a".into(),
                folder: "INBOX".into(),
                list: true,
            },
            receiver,
        });
        state.generation = 1;
        assert!(tx.send(Ok(Answer::Page(page("INBOX")))).is_ok());
        let mut mail = Mailbox {
            accounts: vec![],
            messages: vec![],
        };
        let mut status = String::new();
        state.poll(&mut mail, &mut status, &eframe::egui::Context::default());
        assert!(mail.messages.is_empty());
        assert!(state.worker.is_none());
    }

    #[test]
    fn flag_result_survives_selection_change_but_never_changes_another_account() {
        let mut state = Receiving::default();
        let mut mail = Mailbox {
            accounts: vec![],
            messages: vec![],
        };
        for id in ["a", "b"] {
            state.labels.insert(id.into(), id.into());
            let request = Request::Page {
                account: id.into(),
                folder: "INBOX".into(),
                list: false,
            };
            assert!(
                state
                    .apply(&request, Answer::Page(page("INBOX")), &mut mail)
                    .is_ok()
            );
        }
        let key = mail.messages[0].key.clone();
        let reference = state.references[&key].clone();
        state.flag(&key, FlagChange::Read(true));
        state.flag(&key, FlagChange::Star(true));
        state.folder("b", "INBOX");
        let Some(request @ Request::Flag { .. }) = state.queued.take() else {
            panic!("write lost")
        };
        let (tx, receiver) = mpsc::channel();
        state.worker = Some(Pending {
            generation: state.generation,
            request,
            receiver,
        });
        state.generation += 1;
        assert!(
            tx.send(Ok(Answer::Flags(Flags {
                unread: false,
                flagged: true
            })))
            .is_ok()
        );
        let mut status = String::new();
        state.poll(&mut mail, &mut status, &eframe::egui::Context::default());
        assert!(!mail.messages[0].unread);
        assert!(mail.messages[0].flagged);
        assert!(mail.messages[1].unread);
        assert!(!mail.messages[1].flagged);
        assert_eq!(state.references[&key], reference);
        assert!(state.action_status.contains("confirmed"));
        state.uncertain.insert(key.clone());
        assert!(state.flag_unavailable(&key).is_some());
        let request = Request::Page {
            account: "a".into(),
            folder: "INBOX".into(),
            list: false,
        };
        assert!(
            state
                .apply(&request, Answer::Page(page("INBOX")), &mut mail)
                .is_ok()
        );
        assert!(state.flag_unavailable(&key).is_none());
    }
}
