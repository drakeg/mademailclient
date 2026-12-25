//! UI-independent mailbox state. No network, credential access or persistence.
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unified_inbox_keeps_account_identity_and_excludes_other_folders() {
        let state = Mailbox::sample();
        assert_eq!(state.visible(&Scope::AllInboxes).len(), 2);
        assert_eq!(state.visible(&Scope::Inbox("sample-a".into())).len(), 1);
        assert_eq!(state.visible(&Scope::Inbox("missing".into())).len(), 0);
    }
    #[test]
    fn opening_marks_only_the_selected_account_message_read() {
        let mut state = Mailbox::sample();
        let key = MessageKey {
            account: "sample-a".into(),
            id: 1,
        };
        assert!(state.open(&key).is_some());
        assert!(!state.messages[0].unread);
        assert!(state.messages[1].unread);
        assert!(
            state
                .open(&MessageKey {
                    account: "missing".into(),
                    id: 1
                })
                .is_none()
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageKey {
    pub account: String,
    pub id: u64,
}
#[derive(Clone, Debug)]
pub struct Message {
    pub key: MessageKey,
    pub sender: String,
    pub subject: String,
    pub body: String,
    pub folder: String,
    pub unread: bool,
    pub flagged: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    AllInboxes,
    Inbox(String),
    Folder { account: String, path: String },
}
pub struct Account {
    pub id: String,
    pub label: String,
}
pub struct Mailbox {
    pub accounts: Vec<Account>,
    pub messages: Vec<Message>,
}
impl Mailbox {
    pub fn visible(&self, scope: &Scope) -> Vec<&Message> {
        self.messages
            .iter()
            .filter(|m| match scope {
                Scope::AllInboxes => m.folder.eq_ignore_ascii_case("INBOX"),
                Scope::Inbox(id) => &m.key.account == id && m.folder.eq_ignore_ascii_case("INBOX"),
                Scope::Folder { account, path } => &m.key.account == account && &m.folder == path,
            })
            .collect()
    }
    /// Filter only loaded headers within the selected mailbox scope.
    pub fn filtered(&self, scope: &Scope, query: &str, unread_only: bool) -> Vec<&Message> {
        let query = query.trim().to_lowercase();
        self.visible(scope)
            .into_iter()
            .filter(|m| {
                (!unread_only || m.unread)
                    && (query.is_empty()
                        || m.sender.to_lowercase().contains(&query)
                        || m.subject.to_lowercase().contains(&query))
            })
            .collect()
    }
    pub fn triage(
        &self,
        scope: &Scope,
        query: &str,
        unread_only: bool,
        flagged_only: bool,
    ) -> Vec<&Message> {
        self.filtered(scope, query, unread_only)
            .into_iter()
            .filter(|m| !flagged_only || m.flagged)
            .collect()
    }
    /// Count unread headers in memory, independent of the current search/filter.
    /// This is not a server-wide unread total.
    pub fn loaded_unread(&self, scope: &Scope) -> usize {
        self.visible(scope)
            .iter()
            .filter(|message| message.unread)
            .count()
    }
    pub fn navigation_label(&self, scope: &Scope, label: &str) -> String {
        let count = self.loaded_unread(scope);
        if count == 0 {
            label.into()
        } else {
            format!("{label} · {count} loaded unread")
        }
    }
    pub fn open(&mut self, key: &MessageKey) -> Option<&Message> {
        let message = self.messages.iter_mut().find(|m| &m.key == key)?;
        message.unread = false;
        Some(message)
    }
    pub fn sample() -> Self {
        Self {
            accounts: vec![
                Account { id: "sample-a".into(), label: "alex@example.invalid".into() },
                Account { id: "sample-b".into(), label: "sam@example.invalid".into() },
            ],
            messages: vec![
                Message { key: MessageKey { account: "sample-a".into(), id: 1 }, sender: "Morgan".into(), subject: "Welcome to Made Mail".into(), body: "This is the original Rust desktop foundation for Made Mail.\n\nThis window uses fictional mail only. Your existing accounts and messages have not been opened.\n\nChoose an account’s Inbox or All Inboxes on the left.".into(), folder: "INBOX".into(), unread: true, flagged: false },
                Message { key: MessageKey { account: "sample-b".into(), id: 1 }, sender: "Jamie".into(), subject: "One inbox, multiple accounts".into(), body: "Both sample accounts appear in All Inboxes. Individual account folders remain available.\n\nThis fictional sample does not use a network connection. Read-only receiving is available separately through Accounts; sending and deletion are not yet connected.".into(), folder: "INBOX".into(), unread: true, flagged: false },
                Message { key: MessageKey { account: "sample-a".into(), id: 2 }, sender: "Alex".into(), subject: "Sent fixture".into(), body: "Not an Inbox message.".into(), folder: "Sent".into(), unread: false, flagged: false },
            ],
        }
    }
}

#[cfg(test)]
mod folder_tests {
    use super::*;
    #[test]
    fn folder_scope_does_not_mix_accounts_or_inboxes() {
        let mut mailbox = Mailbox::sample();
        mailbox.messages[0].folder = "inbox".into();
        assert_eq!(mailbox.visible(&Scope::AllInboxes).len(), 2);
        assert_eq!(
            mailbox
                .visible(&Scope::Folder {
                    account: "sample-a".into(),
                    path: "Sent".into()
                })
                .len(),
            1
        );
        assert!(
            mailbox
                .visible(&Scope::Folder {
                    account: "sample-b".into(),
                    path: "Sent".into()
                })
                .is_empty()
        );
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    #[test]
    fn filters_loaded_headers_without_crossing_scope_or_searching_bodies() {
        let mut mailbox = Mailbox::sample();
        assert_eq!(
            mailbox
                .filtered(&Scope::AllInboxes, "  MORGAN ", false)
                .len(),
            1
        );
        assert!(
            mailbox
                .filtered(&Scope::Inbox("sample-b".into()), "Morgan", false)
                .is_empty()
        );
        assert!(
            mailbox
                .filtered(&Scope::AllInboxes, "Sent fixture", false)
                .is_empty()
        );
        assert!(
            mailbox
                .filtered(&Scope::AllInboxes, "fictional", false)
                .is_empty()
        );
        mailbox.messages[0].unread = false;
        assert_eq!(mailbox.filtered(&Scope::AllInboxes, "", true).len(), 1);
        assert_eq!(mailbox.filtered(&Scope::AllInboxes, "", false).len(), 2);
    }
}

#[cfg(test)]
mod navigation_count_tests {
    use super::*;
    #[test]
    fn counts_follow_account_folder_and_local_read_state_without_filters() {
        let mut mailbox = Mailbox::sample();
        mailbox.messages[2].unread = true;
        assert_eq!(mailbox.loaded_unread(&Scope::AllInboxes), 2);
        assert_eq!(mailbox.loaded_unread(&Scope::Inbox("sample-a".into())), 1);
        let sent = Scope::Folder {
            account: "sample-a".into(),
            path: "Sent".into(),
        };
        assert_eq!(mailbox.loaded_unread(&sent), 1);
        assert_eq!(
            mailbox.navigation_label(&sent, "Sent"),
            "Sent · 1 loaded unread"
        );
        assert!(
            mailbox
                .filtered(&Scope::AllInboxes, "no match", true)
                .is_empty()
        );
        assert_eq!(mailbox.loaded_unread(&Scope::AllInboxes), 2);
        let key = mailbox.messages[0].key.clone();
        mailbox.open(&key);
        assert_eq!(mailbox.loaded_unread(&Scope::AllInboxes), 1);
        mailbox.messages.retain(|m| m.key.account != "sample-b");
        assert_eq!(
            mailbox.navigation_label(&Scope::AllInboxes, "All Inboxes"),
            "All Inboxes"
        );
        assert_eq!(mailbox.loaded_unread(&sent), 1);
        assert_eq!(
            mailbox.loaded_unread(&Scope::Folder {
                account: "sample-b".into(),
                path: "Sent".into()
            }),
            0
        );
    }
}

#[cfg(test)]
mod triage_tests {
    use super::*;
    #[test]
    fn starred_and_unread_filters_combine_with_account_scope() {
        let mut mailbox = Mailbox::sample();
        mailbox.messages[0].flagged = true;
        mailbox.messages[2].flagged = true;
        assert_eq!(
            mailbox
                .triage(&Scope::AllInboxes, "Morgan", true, true)
                .len(),
            1
        );
        assert!(
            mailbox
                .triage(&Scope::Inbox("sample-b".into()), "", false, true)
                .is_empty()
        );
        mailbox.messages[0].unread = false;
        assert!(
            mailbox
                .triage(&Scope::AllInboxes, "", true, true)
                .is_empty()
        );
        assert_eq!(mailbox.triage(&Scope::AllInboxes, "", false, true).len(), 1);
    }
}
