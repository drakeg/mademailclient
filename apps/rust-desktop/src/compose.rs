//! Original native plain-text composer and durable single-draft submission guard.
use crate::accounts::{self, SecretStore};
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::sync::mpsc;

type Result<T> = std::result::Result<T, &'static str>;
const KEY: &str = "compose-v1";
const CHUNK: usize = 2200;
const LIMIT: usize = CHUNK * 8;
const SLOTS: usize = LIMIT / CHUNK;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    #[default]
    Editing,
    Submitted,
    Accepted,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    account: String,
    from: String,
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    body: String,
    reply_id: String,
    phase: Phase,
}
pub struct Submission {
    pub from: String,
    pub recipients: Vec<String>,
    pub data: String,
}
#[derive(Clone, Copy)]
pub enum Outcome {
    Accepted,
    NotSent(&'static str),
    Uncertain,
}
fn address(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && value.len() <= 254
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_~".contains(&b))
        && domain.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
fn addresses(value: &str) -> Result<Vec<String>> {
    if value.trim().is_empty() {
        return Ok(vec![]);
    }
    value
        .split([',', ';'])
        .map(|v| {
            let v = v.trim();
            if address(v) {
                Ok(v.to_owned())
            } else {
                Err("Use plain email addresses separated by commas or semicolons.")
            }
        })
        .collect()
}
fn folded(label: &str, addresses: &[String]) -> String {
    if addresses.is_empty() {
        return String::new();
    }
    format!("{label}: {}\r\n", addresses.join(",\r\n "))
}
fn subject_header(value: &str) -> String {
    // RFC 2047 encoded words, each <= 75 characters and split at UTF-8 boundaries.
    let mut words = vec![];
    let mut part = String::new();
    for c in value.chars() {
        if part.len() + c.len_utf8() > 42 {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&part)));
            part.clear();
        }
        part.push(c);
    }
    if !part.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(part)));
    }
    words.join("\r\n ")
}
fn message_id(value: &str) -> bool {
    value.len() <= 240 && address(value)
}
impl Draft {
    fn encode(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(self).map_err(|_| "Could not encode the draft.")?;
        if bytes.len() > LIMIT {
            return Err(
                "Draft exceeds the 17,600-byte secure recovery limit. Shorten it before saving or sending.",
            );
        }
        Ok(bytes)
    }
    fn submission(&self) -> Result<Submission> {
        self.encode()?;
        if self.phase != Phase::Editing || self.account.is_empty() || !address(&self.from) {
            return Err("Choose a valid saved sending account and an editable draft.");
        }
        if self.subject.chars().any(char::is_control) || self.subject.len() > 512 {
            return Err("Subject must be a single line, at most 512 bytes.");
        }
        if self
            .body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            return Err("Remove unsupported control characters from the message.");
        }
        let to = addresses(&self.to)?;
        let cc = addresses(&self.cc)?;
        let bcc = addresses(&self.bcc)?;
        let mut recipients = vec![];
        for recipient in to.iter().chain(&cc).chain(&bcc) {
            if !recipients
                .iter()
                .any(|r: &String| r.eq_ignore_ascii_case(recipient))
            {
                recipients.push(recipient.clone());
            }
        }
        if recipients.is_empty() || recipients.len() > 32 {
            return Err("Enter between 1 and 32 recipients.");
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Check the system clock.")?
            .as_secs();
        let date = mail_parser::DateTime::from_timestamp(
            i64::try_from(now).map_err(|_| "Check the system clock.")?,
        )
        .to_rfc822();
        let domain = self.from.split_once('@').ok_or("Invalid From address.")?.1;
        let mut data = format!(
            "From: {}\r\n{}{}Subject: {}\r\nDate: {}\r\nMessage-ID: <{}@{}>\r\n",
            self.from,
            folded("To", &to),
            folded("Cc", &cc),
            subject_header(&self.subject),
            date,
            uuid::Uuid::new_v4(),
            domain
        );
        if message_id(&self.reply_id) {
            data.push_str(&format!(
                "In-Reply-To: <{}>\r\nReferences: <{}>\r\n",
                self.reply_id, self.reply_id
            ));
        }
        data.push_str("MIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n");
        let normalized = self
            .body
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n");
        let encoded = STANDARD.encode(normalized);
        for line in encoded.as_bytes().chunks(76) {
            data.push_str(std::str::from_utf8(line).map_err(|_| "Could not encode message.")?);
            data.push_str("\r\n");
        }
        Ok(Submission {
            from: self.from.clone(),
            recipients,
            data,
        })
    }
}
#[derive(Clone, Default)]
pub struct ReplyInfo {
    pub from: Vec<String>,
    pub reply_to: Vec<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub id: String,
    pub overflow: bool,
}
#[derive(Clone, Copy)]
pub enum Mode {
    Reply,
    ReplyAll,
    Forward,
}
fn reply(draft: &mut Draft, mode: Mode, info: &ReplyInfo, subject: &str, body: &str) {
    let prefix = if matches!(mode, Mode::Forward) {
        "Fwd:"
    } else {
        "Re:"
    };
    draft.subject = if subject
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
    {
        subject.into()
    } else {
        format!("{prefix} {subject}")
    };
    if !matches!(mode, Mode::Forward) {
        let source = if info.reply_to.is_empty() {
            &info.from
        } else {
            &info.reply_to
        };
        let mut seen = vec![draft.from.to_ascii_lowercase()];
        let mut take = |list: &[String]| -> String {
            list.iter()
                .filter(|a| address(a))
                .filter(|a| {
                    let lower = a.to_ascii_lowercase();
                    if seen.contains(&lower) {
                        false
                    } else {
                        seen.push(lower);
                        true
                    }
                })
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        draft.to = take(source);
        if matches!(mode, Mode::ReplyAll) {
            let extra = take(&info.to);
            if !extra.is_empty() {
                if !draft.to.is_empty() {
                    draft.to.push_str(", ");
                }
                draft.to.push_str(&extra);
            }
            draft.cc = take(&info.cc);
        }
        draft.reply_id = info.id.clone();
    }
    // Preserve only a bounded quoted excerpt to leave room for the reply in the secure draft.
    let excerpt: String = body.chars().take(1800).collect();
    let excerpt = if body.chars().count() > 1800 {
        format!("{excerpt}\n[Quoted text shortened]")
    } else {
        excerpt
    };
    draft.body = format!("\n\n--- Original message ---\n{excerpt}");
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    slot: u8,
    length: usize,
}
fn manifest(store: &dyn SecretStore) -> Result<Option<Manifest>> {
    store
        .read(KEY)?
        .map(|bytes| {
            let m: Manifest = serde_json::from_slice(&bytes)
                .map_err(|_| "Invalid saved draft index. Existing data preserved.")?;
            if m.slot > 1 || m.length == 0 || m.length > LIMIT {
                return Err("Invalid saved draft index. Existing data preserved.");
            }
            Ok(m)
        })
        .transpose()
}
fn chunk_key(slot: u8, index: usize) -> String {
    format!("compose-v1-{slot}-{index}")
}
pub fn valid_store_key(key: &str) -> bool {
    key == KEY || (0..=1).any(|slot| (0..SLOTS).any(|i| key == chunk_key(slot, i)))
}
fn read(store: &dyn SecretStore) -> Result<Option<Draft>> {
    let Some(m) = manifest(store)? else {
        return Ok(None);
    };
    let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(m.length));
    for i in 0..m.length.div_ceil(CHUNK) {
        let chunk = store
            .read(&chunk_key(m.slot, i))?
            .ok_or("Saved draft is incomplete. Existing data preserved.")?;
        if chunk.len() != (m.length - i * CHUNK).min(CHUNK) {
            return Err("Invalid saved draft chunk. Existing data preserved.");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| "Saved draft is invalid. Existing data preserved.")
}
fn write(store: &dyn SecretStore, draft: &Draft) -> Result<()> {
    // A/B generations: publish the index only after all bounded secure chunks succeed.
    // On interruption the prior complete generation remains recoverable.
    let bytes = zeroize::Zeroizing::new(draft.encode()?);
    let slot = manifest(store)?.map_or(0, |m| 1 - m.slot);
    for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
        store.write(&chunk_key(slot, i), chunk)?;
    }
    let index = serde_json::to_vec(&Manifest {
        slot,
        length: bytes.len(),
    })
    .map_err(|_| "Could not encode draft index.")?;
    store.write(KEY, &index)
}
fn remove(store: &dyn SecretStore) -> Result<()> {
    store.remove(KEY)?;
    // Both bounded generations are OS-encrypted and are cleared on explicit discard.
    for slot in 0..=1 {
        for i in 0..SLOTS {
            store.remove(&chunk_key(slot, i))?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Composer {
    open: bool,
    draft: Draft,
    choices: Vec<(String, String)>,
    lock: Option<std::fs::File>,
    worker: Option<mpsc::Receiver<Outcome>>,
    status: String,
    dirty: bool,
    last_edit: Option<std::time::Instant>,
    sample: bool,
    discard: bool,
    confirm: bool,
}
impl Composer {
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn open(
        &mut self,
        sample: bool,
        mailbox: &made_mail_core::Mailbox,
        seed: Option<(&made_mail_core::Message, &ReplyInfo, Mode)>,
    ) -> Result<()> {
        if self.open {
            return Ok(());
        }
        self.sample = sample;
        self.status.clear();
        self.confirm = false;
        self.discard = false;
        self.choices = if sample {
            mailbox
                .accounts
                .iter()
                .map(|a| (a.id.clone(), a.label.clone()))
                .collect()
        } else {
            let lock = accounts::compose_lock()?;
            let store = accounts::OsStore::open()?;
            let choices = accounts::list(&store)?
                .into_iter()
                .filter(|a| !a.incomplete)
                .map(|a| (a.id, a.label))
                .collect();
            let saved = read(&store)?;
            self.lock = Some(lock);
            if let Some(saved) = saved {
                self.draft = saved;
                self.choices = choices;
                self.dirty = false;
                self.open = true;
                self.status =
                    "Recovered saved draft or delivery status. No automatic resend.".into();
                return Ok(());
            }
            choices
        };
        if sample && !self.draft.account.is_empty() && seed.is_none() {
            self.open = true;
            self.status = "Recovered fictional draft from this session.".into();
            return Ok(());
        }
        if seed.is_some_and(|(_, info, mode)| info.overflow && matches!(mode, Mode::ReplyAll)) {
            self.lock = None;
            return Err(
                "Original recipient list exceeds the supported reply-all limit. Compose manually to review recipients.",
            );
        }
        if let Some((message, _, _)) = seed
            && !self
                .choices
                .iter()
                .any(|(id, _)| id == &message.key.account)
        {
            self.lock = None;
            return Err(
                "The original account is no longer saved; open a new message to choose another identity.",
            );
        }
        self.draft = Draft::default();
        if let Some((id, label)) = self
            .choices
            .iter()
            .find(|(id, _)| seed.is_some_and(|(m, _, _)| m.key.account == *id))
            .or(self.choices.first())
        {
            self.draft.account.clone_from(id);
            self.draft.from.clone_from(label);
        }
        if let Some((m, info, mode)) = seed {
            reply(&mut self.draft, mode, info, &m.subject, &m.body);
        }
        self.dirty = true;
        self.open = true;
        self.save();
        Ok(())
    }
    fn save(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        if self.sample {
            self.dirty = false;
            return true;
        }
        match accounts::OsStore::open().and_then(|store| write(&store, &self.draft)) {
            Ok(()) => {
                self.dirty = false;
                self.status = "Draft saved securely.".into();
                true
            }
            Err(e) => {
                self.status = e.into();
                false
            }
        }
    }
    fn close(&mut self) {
        self.open = false;
        self.lock = None;
        self.confirm = false;
        self.discard = false;
    }
    fn clear(&mut self) {
        let result = if self.sample {
            Ok(())
        } else {
            accounts::OsStore::open().and_then(|store| remove(&store))
        };
        match result {
            Ok(()) => {
                self.draft = Draft::default();
                self.dirty = false;
                self.close();
            }
            Err(e) => self.status = e.into(),
        }
    }
    fn send(&mut self, ctx: &egui::Context) {
        if self.sample || self.worker.is_some() {
            return;
        }
        let submission = match self.draft.submission() {
            Ok(s) => s,
            Err(e) => {
                self.status = e.into();
                return;
            }
        };
        // Persist the claim before starting any network work; a crash leaves an uncertain record.
        self.draft.phase = Phase::Submitted;
        self.dirty = true;
        if !self.save() {
            self.draft.phase = Phase::Editing;
            self.dirty = true;
            return;
        }
        let account = self.draft.account.clone();
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        self.status = "Submitting once over authenticated TLS…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = match accounts::OsStore::open()
                .and_then(|store| accounts::load(&store, &account))
            {
                Ok(settings) if settings.email == submission.from => {
                    crate::verify::submit(&settings, &submission)
                }
                Ok(_) => Outcome::NotSent("Saved From address changed. Select the account again."),
                Err(e) => Outcome::NotSent(e),
            };
            let _ = tx.send(outcome);
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        if let Some(worker) = &self.worker {
            let outcome = match worker.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(mpsc::TryRecvError::Disconnected) => Some(Outcome::Uncertain),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(outcome) = outcome {
                self.worker = None;
                self.draft.phase = match outcome {
                    Outcome::Accepted => Phase::Accepted,
                    Outcome::NotSent(_) => Phase::Editing,
                    Outcome::Uncertain => Phase::Submitted,
                };
                self.dirty = true;
                if self.save() {
                    self.status = match outcome {
                        Outcome::Accepted => "SMTP accepted the message. Delivery is not guaranteed; provider Sent-folder copy is not verified.",
                        Outcome::NotSent(e) => e,
                        Outcome::Uncertain => "Submission uncertain. Check your provider before discarding; sending again is blocked.",
                    }.into();
                } else {
                    self.draft.phase = Phase::Submitted;
                    self.dirty = false;
                    self.status = "Could not persist the delivery result. Sending is blocked; check your provider.".into();
                }
            }
        }
        let editing = self.draft.phase == Phase::Editing && self.worker.is_none();
        let mut changed = false;
        let mut save_close = false;
        let mut clear = false;
        let mut send = false;
        egui::Modal::new(egui::Id::unique("native-compose")).show(ctx, |ui| {
            ui.set_min_width(540.0);
            ui.heading("Compose message");
            if self.sample { ui.label("Fictional sample — sending and persistent storage disabled."); }
            ui.add_enabled_ui(editing && !self.confirm && !self.discard, |ui| {
                egui::Grid::new("compose-fields").num_columns(2).show(ui, |ui| {
                    ui.label("From");
                    egui::ComboBox::from_id_salt("compose-from").selected_text(if self.draft.from.is_empty() { "Choose account" } else { &self.draft.from }).show_ui(ui, |ui| {
                        for (id, label) in &self.choices {
                            if ui.selectable_label(self.draft.account == *id, label).clicked() {
                                self.draft.account.clone_from(id);
                                self.draft.from.clone_from(label);
                                changed = true;
                            }
                        }
                    });
                    ui.end_row();
                    for (label, value) in [("To", &mut self.draft.to), ("Cc", &mut self.draft.cc), ("Bcc", &mut self.draft.bcc), ("Subject", &mut self.draft.subject)] {
                        ui.label(label);
                        changed |= ui.add(egui::TextEdit::singleline(value).desired_width(430.0)).changed();
                        ui.end_row();
                    }
                });
                ui.label("Message");
                changed |= ui.add(egui::TextEdit::multiline(&mut self.draft.body).desired_width(520.0).desired_rows(10)).changed();
            });
            ui.label("Plain-text email · up to 17,600 bytes of draft data · no attachments yet");
            if self.draft.phase == Phase::Submitted && self.worker.is_none() {
                ui.label("Uncertain submission: confirm with your provider before clearing this record.");
            }
            if self.draft.phase == Phase::Accepted { ui.label("SMTP accepted. Do not resend."); }
            ui.label(&self.status);
            if self.confirm {
                ui.label(format!("Submit from {} to: {} / Cc: {} / Bcc: {}?", self.draft.from, self.draft.to, self.draft.cc, self.draft.bcc));
                ui.horizontal(|ui| {
                    send = ui.button("Submit once").clicked();
                    if ui.button("Cancel").clicked() { self.confirm = false; }
                });
            } else if self.discard {
                ui.label("Permanently clear this local draft or delivery record? This does not recall mail.");
                ui.horizontal(|ui| {
                    clear = ui.button("Clear record").clicked();
                    if ui.button("Cancel").clicked() { self.discard = false; }
                });
            } else {
                ui.horizontal(|ui| {
                    let valid = self.draft.submission().is_ok() && self.choices.iter().any(|(id, email)| id == &self.draft.account && email == &self.draft.from);
                    if ui.add_enabled(editing && !self.sample && valid, egui::Button::new("Send…")).clicked() { self.confirm = true; }
                    if editing && !valid { ui.label(self.draft.submission().err().unwrap_or("Select a current saved account.")); }
                    save_close = ui.add_enabled(self.worker.is_none(), egui::Button::new("Save & close")).clicked();
                    if ui.add_enabled(self.worker.is_none(), egui::Button::new("Discard…")).clicked() { self.discard = true; }
                });
            }
        });
        if changed {
            self.dirty = true;
            self.last_edit = Some(std::time::Instant::now());
            self.status = "Saving draft…".into();
        }
        if self.dirty
            && self
                .last_edit
                .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(600))
        {
            self.last_edit = None;
            self.save();
        } else if self.dirty && self.last_edit.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(600));
        }
        if send {
            self.confirm = false;
            self.send(ctx);
        }
        if clear {
            self.clear();
        }
        if save_close && self.save() {
            self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};
    use zeroize::Zeroizing;
    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, Vec<u8>>>, std::cell::Cell<bool>);
    impl SecretStore for Memory {
        fn read(&self, key: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
            Ok(self.0.borrow().get(key).cloned().map(Zeroizing::new))
        }
        fn write(&self, key: &str, value: &[u8]) -> Result<()> {
            if key == KEY && self.1.replace(false) {
                return Err("fixture index interruption");
            }
            self.0.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn remove(&self, key: &str) -> Result<()> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
    }
    fn fixture() -> Draft {
        Draft {
            account: "fixture".into(),
            from: "me@example.invalid".into(),
            to: "a@example.invalid".into(),
            cc: "A@example.invalid; b@example.invalid".into(),
            bcc: "hidden@example.invalid".into(),
            subject: "Café".into(),
            body: "Hello\n.\n世界".into(),
            ..Default::default()
        }
    }
    #[test]
    fn fictional_composer_renders_and_cannot_start_submission() {
        let mut composer = Composer::default();
        let mailbox = made_mail_core::Mailbox::sample();
        assert!(composer.open(true, &mailbox, None).is_ok());
        composer.draft.to = "test@example.invalid".into();
        composer.draft.subject = "Fictional test".into();
        let ctx = egui::Context::default();
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| composer.show(ctx));
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
        composer.send(&ctx);
        assert!(composer.worker.is_none());
        assert!(composer.draft.phase == Phase::Editing);
        composer.close();
        assert!(composer.open(true, &mailbox, None).is_ok());
        assert_eq!(composer.draft.subject, "Fictional test");
    }
    #[test]
    fn mime_round_trip_and_blind_recipients() {
        let submission = fixture().submission().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            submission.recipients,
            [
                "a@example.invalid",
                "b@example.invalid",
                "hidden@example.invalid"
            ]
        );
        assert!(!submission.data.contains("hidden@example.invalid"));
        assert!(!submission.data.contains("\r\n.\r\n"));
        let message = mail_parser::MessageParser::default()
            .parse(submission.data.as_bytes())
            .unwrap_or_else(|| panic!("MIME parse"));
        assert_eq!(message.subject(), Some("Café"));
        assert!(
            message
                .body_text(0)
                .is_some_and(|text| text.contains("世界"))
        );
    }
    #[test]
    fn invalid_fields_and_limits_fail_before_submission() {
        let mut draft = fixture();
        draft.to = "a@example.invalid\r\nRCPT TO:<other@example.invalid>".into();
        assert!(draft.submission().is_err());
        draft = fixture();
        draft.subject = "x\r\nBcc: hidden@example.invalid".into();
        assert!(draft.submission().is_err());
        draft = fixture();
        draft.body = "x".repeat(LIMIT);
        assert!(draft.submission().is_err());
    }
    #[test]
    fn durable_claim_prevents_automatic_resubmit_after_restart() {
        let store = Memory::default();
        let mut draft = fixture();
        assert!(write(&store, &draft).is_ok());
        let recovered = read(&store)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("draft missing"));
        assert_eq!(recovered.body, draft.body);
        draft.phase = Phase::Submitted;
        assert!(write(&store, &draft).is_ok());
        let recovered = read(&store)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("draft missing"));
        assert!(recovered.submission().is_err());
        draft.phase = Phase::Accepted;
        assert!(write(&store, &draft).is_ok());
        assert!(
            read(&store)
                .ok()
                .flatten()
                .is_some_and(|d| d.submission().is_err())
        );
    }
    #[test]
    fn interrupted_multichunk_draft_replacement_preserves_prior_generation() {
        let store = Memory::default();
        let mut draft = fixture();
        draft.body = "a".repeat(10000);
        assert!(write(&store, &draft).is_ok());
        store.1.set(true);
        draft.body = "b".repeat(12000);
        assert!(write(&store, &draft).is_err());
        assert!(
            read(&store)
                .ok()
                .flatten()
                .is_some_and(|d| d.body == "a".repeat(10000))
        );
        assert!(write(&store, &draft).is_ok());
        assert!(
            read(&store)
                .ok()
                .flatten()
                .is_some_and(|d| d.body == draft.body)
        );
        assert!(remove(&store).is_ok());
        assert!(store.0.borrow().is_empty());
    }
    #[test]
    fn reply_all_uses_reply_to_and_excludes_self_and_duplicate_recipients() {
        let mut draft = fixture();
        draft.to.clear();
        draft.cc.clear();
        draft.bcc.clear();
        let info = ReplyInfo {
            from: vec!["sender@example.invalid".into()],
            reply_to: vec!["reply@example.invalid".into()],
            to: vec!["me@example.invalid".into(), "other@example.invalid".into()],
            cc: vec!["OTHER@example.invalid".into(), "cc@example.invalid".into()],
            id: "msg@example.invalid".into(),
            overflow: false,
        };
        reply(&mut draft, Mode::ReplyAll, &info, "Update", "Original");
        assert_eq!(draft.to, "reply@example.invalid, other@example.invalid");
        assert_eq!(draft.cc, "cc@example.invalid");
        assert!(draft.bcc.is_empty());
        assert!(
            draft
                .submission()
                .unwrap_or_else(|e| panic!("{e}"))
                .data
                .contains("In-Reply-To: <msg@example.invalid>")
        );
        let mut forward = Draft::default();
        reply(&mut forward, Mode::Forward, &info, "Update", "Original");
        assert!(forward.to.is_empty() && forward.cc.is_empty() && forward.reply_id.is_empty());
    }
}
