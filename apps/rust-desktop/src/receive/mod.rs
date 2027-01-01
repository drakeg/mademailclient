//! Explicit IMAP receiving and reversible single-message flag updates. Explicit UID MOVE; no permanent deletion or submission.
mod frame;
use crate::accounts::Settings;
use imap_proto::{
    AttributeValue as A, MailboxDatum as M, NameAttribute, Response as R, ResponseCode, Status,
};
use std::io::{BufReader, Read, Write};
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: String,
    pub label: String,
    pub selectable: bool,
    pub role: FolderRole,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRole {
    Inbox,
    Archive,
    Junk,
    Trash,
    Custom,
    Restricted,
}
impl Folder {
    pub fn movable(&self) -> bool {
        self.selectable && self.role != FolderRole::Restricted
    }
}
pub fn same_folder(a: &str, b: &str) -> bool {
    a == b || (a.eq_ignore_ascii_case("INBOX") && b.eq_ignore_ascii_case("INBOX"))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub folder: String,
    pub validity: u32,
    pub uid: u32,
    pub size: u32,
}
#[derive(Clone, Debug)]
pub struct Header {
    pub reference: Reference,
    pub sender: String,
    pub subject: String,
    pub unread: bool,
    pub flagged: bool,
}
pub struct Page {
    pub folders: Option<Vec<Folder>>,
    pub headers: Vec<Header>,
}
pub fn page(settings: &Settings, folder: &str, list: bool) -> Result<Page> {
    let mut reader = crate::verify::imap_reader(settings)?;
    page_from(&mut reader, folder, list)
}
pub(crate) fn page_from<S: Read + Write>(
    reader: &mut BufReader<S>,
    folder: &str,
    list: bool,
) -> Result<Page> {
    let folders = if list { Some(folders(reader)?) } else { None };
    let headers = headers(reader, folder)?;
    Ok(Page { folders, headers })
}
pub fn older(settings: &Settings, cursor: &Reference) -> Result<Page> {
    let mut reader = crate::verify::imap_reader(settings)?;
    Ok(Page {
        folders: None,
        headers: headers_before(&mut reader, &cursor.folder, Some(cursor))?,
    })
}
pub fn body(settings: &Settings, reference: &Reference) -> Result<Opened> {
    let mut reader = crate::verify::imap_reader(settings)?;
    body_from(&mut reader, reference)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    pub unread: bool,
    pub flagged: bool,
}
impl Flags {
    fn from(flags: &[std::borrow::Cow<'_, str>]) -> Self {
        Self {
            unread: !flags.iter().any(|f| f.eq_ignore_ascii_case(r"\Seen")),
            flagged: flags.iter().any(|f| f.eq_ignore_ascii_case(r"\Flagged")),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum FlagChange {
    Read(bool),
    Star(bool),
}
impl FlagChange {
    fn target(self) -> (&'static str, bool) {
        match self {
            Self::Read(value) => (r"\Seen", value),
            Self::Star(value) => (r"\Flagged", value),
        }
    }
    pub fn apply(self, message: &mut made_mail_core::Message) {
        match self {
            Self::Read(value) => message.unread = !value,
            Self::Star(value) => message.flagged = value,
        }
    }
    fn matches(self, flags: Flags) -> bool {
        match self {
            Self::Read(value) => flags.unread != value,
            Self::Star(value) => flags.flagged == value,
        }
    }
}
pub fn change_flag(
    settings: &Settings,
    reference: &Reference,
    change: FlagChange,
) -> Result<Flags> {
    let mut reader = crate::verify::imap_reader(settings)?;
    change_flag_from(&mut reader, reference, change)
}
fn change_flag_from<S: Read + Write>(
    reader: &mut BufReader<S>,
    reference: &Reference,
    change: FlagChange,
) -> Result<Flags> {
    if reference.uid == 0 || reference.validity == 0 {
        return Err("Invalid message identity. Refresh the folder.");
    }
    let (flag, enable) = change.target();
    let mut validity = None;
    let mut writable = false;
    let mut permanent = false;
    for response in command(reader, &format!("SELECT {}", quote(&reference.folder)?))? {
        match response {
            R::Data { outcome, .. } | R::Done { outcome, .. } => match outcome.code {
                Some(ResponseCode::UidValidity(n)) => {
                    if validity.is_some_and(|old| old != n) {
                        return Err("Server reported conflicting mailbox identities.");
                    }
                    validity = Some(n);
                }
                Some(ResponseCode::ReadWrite) => writable = true,
                Some(ResponseCode::ReadOnly) => return Err("This folder is read-only."),
                Some(ResponseCode::PermanentFlags(flags)) => {
                    permanent = flags.iter().any(|f| f.eq_ignore_ascii_case(flag))
                }
                _ => {}
            },
            _ => {}
        }
    }
    if validity != Some(reference.validity) {
        return Err("Mailbox identity changed. Refresh before changing flags.");
    }
    if !writable || !permanent {
        return Err("Server did not confirm this flag can be changed permanently.");
    }
    // Absolute +/− operations preserve every unrelated flag. Never retry a lost response.
    let uncertain = "Flag change not confirmed. Refresh this folder before trying again.";
    let op = if enable {
        "+FLAGS.SILENT"
    } else {
        "-FLAGS.SILENT"
    };
    command(
        reader,
        &format!("UID STORE {} {op} ({flag})", reference.uid),
    )
    .map_err(|_| uncertain)?;
    let mut confirmed = None;
    for response in command(reader, &format!("UID FETCH {} (UID FLAGS)", reference.uid))
        .map_err(|_| uncertain)?
    {
        if let R::Fetch(_, attributes) = response {
            let uid = attributes.iter().find_map(|a| {
                if let A::Uid(uid) = a {
                    Some(*uid)
                } else {
                    None
                }
            });
            if uid == Some(reference.uid) {
                for attr in attributes {
                    if let A::Flags(flags) = attr {
                        confirmed = Some(Flags::from(&flags));
                    }
                }
            }
        }
    }
    confirmed
        .filter(|flags| change.matches(*flags))
        .ok_or(uncertain)
}

pub fn move_message(settings: &Settings, reference: &Reference, target: &Folder) -> Result<()> {
    let mut reader = crate::verify::imap_reader(settings)?;
    move_from(&mut reader, reference, target)
}
fn move_from<S: Read + Write>(
    reader: &mut BufReader<S>,
    reference: &Reference,
    target: &Folder,
) -> Result<()> {
    use imap_proto::{Capability, rfc4315::UidSetMember};
    if reference.uid == 0 || reference.validity == 0 || same_folder(&reference.folder, &target.path)
    {
        return Err("Invalid move identity or destination.");
    }
    let mut supports_move = false;
    let mut supports_uidplus = false;
    for response in command(reader, "CAPABILITY")? {
        if let R::Capabilities(caps) = response {
            for cap in caps {
                if let Capability::Atom(name) = cap {
                    supports_move |= name.eq_ignore_ascii_case("MOVE");
                    supports_uidplus |= name.eq_ignore_ascii_case("UIDPLUS");
                }
            }
        }
    }
    if !supports_move || !supports_uidplus {
        return Err("Server must support MOVE and UIDPLUS. No copy/delete fallback is used.");
    }
    let list = listed_folders(reader)?;
    if !list
        .iter()
        .any(|f| same_folder(&f.path, &reference.folder) && f.movable())
        || !list.iter().any(|f| f == target && f.movable())
    {
        return Err(
            "Source or destination is no longer available for moving mail. Refresh folders.",
        );
    }
    let mut validity = None;
    let mut writable = false;
    for response in command(reader, &format!("SELECT {}", quote(&reference.folder)?))? {
        if let R::Data { outcome, .. } | R::Done { outcome, .. } = response {
            match outcome.code {
                Some(ResponseCode::UidValidity(n)) => {
                    if validity.is_some_and(|old| old != n) {
                        return Err("Conflicting mailbox identities.");
                    }
                    validity = Some(n);
                }
                Some(ResponseCode::ReadWrite) => writable = true,
                Some(ResponseCode::ReadOnly) => return Err("Source folder is read-only."),
                _ => {}
            }
        }
    }
    if !writable || validity != Some(reference.validity) {
        return Err("Source mailbox identity or write access changed. Refresh first.");
    }
    if search_uid(reader, reference.uid)? != vec![reference.uid] {
        return Err("Message is no longer present. Refresh the folder.");
    }
    // Only this UID is moved. Never issue STORE Deleted, COPY or EXPUNGE as a fallback.
    let uncertain = "Move not confirmed. Refresh the source and destination before trying again.";
    let singleton = |members: &[UidSetMember]| match members {
        [UidSetMember::Uid(n)] if *n != 0 => Some(*n),
        [UidSetMember::UidRange(range)] if range.start() == range.end() && *range.start() != 0 => {
            Some(*range.start())
        }
        _ => None,
    };
    let mut copied = None;
    for response in command(
        reader,
        &format!("UID MOVE {} {}", reference.uid, quote(&target.path)?),
    )
    .map_err(|_| uncertain)?
    {
        if let R::Data { outcome, .. } | R::Done { outcome, .. } = response
            && let Some(ResponseCode::CopyUid(v, src, dst)) = outcome.code
        {
            let dest_uid = singleton(&dst).ok_or(uncertain)?;
            if v == 0
                || singleton(&src) != Some(reference.uid)
                || copied.is_some_and(|old| old != (v, dest_uid))
            {
                return Err(uncertain);
            }
            copied = Some((v, dest_uid));
        }
    }
    let (dest_validity, dest_uid) = copied.ok_or(uncertain)?;
    if !search_uid(reader, reference.uid)
        .map_err(|_| uncertain)?
        .is_empty()
    {
        return Err(uncertain);
    }
    let (validity, _) = examine(reader, &target.path).map_err(|_| uncertain)?;
    if validity != dest_validity
        || search_uid(reader, dest_uid).map_err(|_| uncertain)? != vec![dest_uid]
    {
        return Err(uncertain);
    }
    Ok(())
}
fn search_uid<S: Read + Write>(reader: &mut BufReader<S>, uid: u32) -> Result<Vec<u32>> {
    let mut found = None;
    for response in command(reader, &format!("UID SEARCH UID {uid}"))? {
        if let R::MailboxData(M::Search(ids)) = response {
            if found.is_some() {
                return Err("Server returned ambiguous message search results.");
            }
            found = Some(ids);
        }
    }
    found.ok_or("Server did not confirm message search results.")
}

fn command<S: Read + Write>(reader: &mut BufReader<S>, command: &str) -> Result<Vec<R<'static>>> {
    reader
        .get_mut()
        .write_all(format!("R001 {command}\r\n").as_bytes())
        .and_then(|()| reader.get_mut().flush())
        .map_err(|_| "Could not request mail.")?;
    let mut result = Vec::new();
    let mut bytes = 0;
    for _ in 0..1024 {
        let data = frame::frame(reader)?;
        bytes += data.len();
        if bytes > 2_200_000 {
            return Err("Mail operation exceeded the byte limit.");
        }
        let (remaining, response) =
            R::parse(&data).map_err(|_| "Server sent an unsupported mail response.")?;
        if !remaining.is_empty() {
            return Err("Unexpected trailing mail response data.");
        }
        match &response {
            R::Done { tag, status, .. } => {
                if tag.0 != "R001" || *status != Status::Ok {
                    return Err("Server refused the mail request.");
                }
                result.push(response.into_owned());
                return Ok(result);
            }
            R::Data {
                status: Status::Bye,
                ..
            }
            | R::Continue(_) => return Err("Server interrupted the mail request."),
            _ => result.push(response.into_owned()),
        }
    }
    Err("Mail operation exceeded the response limit.")
}
fn quote(folder: &str) -> Result<String> {
    if folder.is_empty() || folder.len() > 1024 || folder.chars().any(char::is_control) {
        return Err("Invalid folder name.");
    }
    Ok(format!(
        "\"{}\"",
        folder.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}
fn listed_folders<S: Read + Write>(reader: &mut BufReader<S>) -> Result<Vec<Folder>> {
    let mut folders = Vec::new();
    for response in command(reader, "LIST \"\" \"*\"")? {
        if let R::MailboxData(M::List(data)) = response {
            if folders.len() >= 512 {
                return Err("This account exceeds the 512-folder evaluation limit.");
            }
            quote(&data.name)?;
            if folders
                .iter()
                .any(|f: &Folder| same_folder(&f.path, &data.name))
            {
                return Err("Server returned duplicate mailbox paths.");
            }
            let attrs = &data.name_attributes;
            let mut roles = Vec::new();
            for (attr, role) in [
                (NameAttribute::Archive, FolderRole::Archive),
                (NameAttribute::Junk, FolderRole::Junk),
                (NameAttribute::Trash, FolderRole::Trash),
            ] {
                if attrs.contains(&attr) {
                    roles.push(role);
                }
            }
            let role = if roles.len() > 1
                || [
                    NameAttribute::All,
                    NameAttribute::Flagged,
                    NameAttribute::Drafts,
                    NameAttribute::Sent,
                ]
                .iter()
                .any(|a| attrs.contains(a))
            {
                FolderRole::Restricted
            } else if data.name.eq_ignore_ascii_case("INBOX") {
                if roles.is_empty() {
                    FolderRole::Inbox
                } else {
                    FolderRole::Restricted
                }
            } else {
                roles.first().copied().unwrap_or(FolderRole::Custom)
            };
            folders.push(Folder {
                label: folder_label(&data.name)?,
                path: data.name.into_owned(),
                selectable: !data.name_attributes.contains(&NameAttribute::NoSelect),
                role,
            });
        }
    }
    Ok(folders)
}
fn folders<S: Read + Write>(reader: &mut BufReader<S>) -> Result<Vec<Folder>> {
    let mut folders = listed_folders(reader)?;
    if !folders.iter().any(|f| f.path.eq_ignore_ascii_case("INBOX")) {
        if folders.len() == 512 {
            return Err("This account exceeds the 512-folder evaluation limit.");
        }
        folders.insert(
            0,
            Folder {
                path: "INBOX".into(),
                label: "Inbox".into(),
                selectable: true,
                role: FolderRole::Restricted,
            },
        );
    }
    Ok(folders)
}
fn examine<S: Read + Write>(reader: &mut BufReader<S>, folder: &str) -> Result<(u32, u32)> {
    let mut validity = None;
    let mut count = None;
    for response in command(reader, &format!("EXAMINE {}", quote(folder)?))? {
        match response {
            R::MailboxData(M::Exists(n)) => count = Some(n),
            R::Data { outcome, .. } | R::Done { outcome, .. } => {
                if let Some(ResponseCode::UidValidity(n)) = outcome.code {
                    validity = Some(n)
                }
            }
            _ => {}
        }
    }
    Ok((
        validity
            .filter(|n| *n != 0)
            .ok_or("Server did not provide a stable mailbox identity.")?,
        count.ok_or("Server did not provide a mailbox count.")?,
    ))
}
fn headers<S: Read + Write>(reader: &mut BufReader<S>, folder: &str) -> Result<Vec<Header>> {
    headers_before(reader, folder, None)
}
fn headers_before<S: Read + Write>(
    reader: &mut BufReader<S>,
    folder: &str,
    cursor: Option<&Reference>,
) -> Result<Vec<Header>> {
    let (validity, count) = examine(reader, folder)?;
    if cursor.is_some_and(|r| r.validity != validity || r.folder != folder) {
        return Err("Mailbox identity changed. Refresh before loading older mail.");
    }
    if count == 0 || cursor.is_some_and(|r| r.uid <= 1) {
        return Ok(vec![]);
    }
    let start = count.saturating_sub(49).max(1);
    let request = if let Some(cursor) = cursor {
        let mut uids = Vec::new();
        for response in command(reader, &format!("UID SEARCH UID 1:{}", cursor.uid - 1))? {
            if let R::MailboxData(M::Search(ids)) = response {
                uids.extend(ids);
            }
        }
        uids.retain(|uid| *uid > 0 && *uid < cursor.uid);
        uids.sort_unstable();
        uids.dedup();
        if uids.is_empty() {
            return Ok(vec![]);
        }
        let ids = uids
            .iter()
            .rev()
            .take(50)
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!("UID FETCH {ids} (UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)])")
    } else {
        format!(
            "FETCH {start}:{count} (UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)])"
        )
    };
    let mut headers = Vec::new();
    for response in command(reader, &request)? {
        if let R::Fetch(seq, attributes) = response {
            if cursor.is_none() && (seq < start || seq > count) {
                continue;
            }
            let mut uid = None;
            let mut size = None;
            let mut raw = None;
            let mut flag_state = None;
            for attr in attributes {
                match attr {
                    A::Uid(n) => uid = Some(n),
                    A::Rfc822Size(n) => size = Some(n),
                    A::Flags(flags) => flag_state = Some(Flags::from(&flags)),
                    A::BodySection {
                        data: Some(data), ..
                    } => raw = Some(data),
                    _ => {}
                }
            }
            // Ignore unsolicited flag-only updates; never fabricate a message identity.
            let (Some(uid), Some(size), Some(raw), Some(flags)) = (uid, size, raw, flag_state)
            else {
                continue;
            };
            if cursor.is_some_and(|r| uid >= r.uid) {
                continue;
            }
            if uid == 0
                || headers.iter().any(|h: &Header| h.reference.uid == uid)
                || headers.len() >= 50
                || raw.len() > 65536
            {
                return Err("Invalid or oversized message headers.");
            }
            let parsed = parser()
                .parse_headers(&*raw)
                .ok_or("Could not decode message headers.")?;
            let sender = parsed
                .from()
                .and_then(|a| a.first())
                .and_then(|a| a.name().or(a.address()))
                .unwrap_or("Unknown sender");
            headers.push(Header {
                reference: Reference {
                    folder: folder.into(),
                    validity,
                    uid,
                    size,
                },
                sender: display(sender, 512),
                subject: display(parsed.subject().unwrap_or("(No subject)"), 1024),
                unread: flags.unread,
                flagged: flags.flagged,
            });
        }
    }
    headers.sort_by_key(|h| std::cmp::Reverse(h.reference.uid));
    Ok(headers)
}
pub struct Opened {
    pub text: String,
    pub reply: crate::compose::ReplyInfo,
}
fn body_from<S: Read + Write>(reader: &mut BufReader<S>, reference: &Reference) -> Result<Opened> {
    if reference.uid == 0 || reference.size > 1_048_576 {
        return Err("This message exceeds the 1 MiB reading limit.");
    }
    let (validity, _) = examine(reader, &reference.folder)?;
    if validity != reference.validity {
        return Err("Mailbox identity changed. Refresh the folder before opening messages.");
    }
    let mut body = None;
    for response in command(
        reader,
        &format!("UID FETCH {} (UID BODY.PEEK[])", reference.uid),
    )? {
        if let R::Fetch(_, attributes) = response {
            let uid = attributes.iter().find_map(|a| {
                if let A::Uid(uid) = a {
                    Some(*uid)
                } else {
                    None
                }
            });
            if uid != Some(reference.uid) {
                continue;
            }
            for attr in attributes {
                if let A::BodySection {
                    section: None,
                    index: None,
                    data: Some(data),
                } = attr
                {
                    if body.is_some() || data.len() > 1_048_576 {
                        return Err("Invalid or oversized message body.");
                    }
                    let message = parser()
                        .parse(&*data)
                        .ok_or("Could not decode this message.")?;
                    if message.parts().any(|part| {
                        part.flags().contains(mail_parser::PartFlags::LIMIT_REACHED)
                            || part.flags().contains(mail_parser::PartFlags::NESTING_LIMIT)
                    }) {
                        return Err("Message structure exceeds the reading limits.");
                    }
                    let text = message
                        .body_text(0)
                        .unwrap_or_else(|| "No readable text body.".into());
                    let mut preview = display(&text, 262_144);
                    if text.chars().count() > 262_144 {
                        preview.push_str("\n\n[Text preview truncated at 262,144 characters.]");
                    }
                    let collect = |list: Option<mail_parser::AddressList<'_>>| {
                        list.into_iter()
                            .flat_map(|a| a.mailboxes())
                            .filter_map(|a| a.address())
                            .take(32)
                            .map(str::to_owned)
                            .collect()
                    };
                    body = Some(Opened {
                        text: preview,
                        reply: crate::compose::ReplyInfo {
                            from: collect(message.from()),
                            reply_to: collect(message.reply_to()),
                            to: collect(message.to()),
                            cc: collect(message.cc()),
                            id: message
                                .message_id()
                                .filter(|id| id.len() <= 240)
                                .unwrap_or_default()
                                .to_owned(),
                            overflow: [
                                message.from(),
                                message.reply_to(),
                                message.to(),
                                message.cc(),
                            ]
                            .into_iter()
                            .flatten()
                            .any(|list| list.mailboxes().count() > 32),
                        },
                    });
                }
            }
        }
    }
    body.ok_or("Message is no longer available. Refresh the folder.")
}
fn parser() -> mail_parser::MessageParser {
    mail_parser::MessageParser::default()
        .max_depth(16)
        .max_parts(256)
        .max_encoded_nesting(1)
}
fn display(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(limit)
        .collect()
}
fn folder_label(raw: &str) -> Result<String> {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    let mut label = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        label.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let end = rest.find('-').ok_or("Invalid encoded folder name.")?;
        if end == 0 {
            label.push('&');
        } else {
            let bytes = STANDARD_NO_PAD
                .decode(rest[..end].replace(',', "/"))
                .map_err(|_| "Invalid encoded folder name.")?;
            if bytes.len() % 2 != 0 {
                return Err("Invalid encoded folder name.");
            }
            let units = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .collect::<Vec<_>>();
            label
                .push_str(&String::from_utf16(&units).map_err(|_| "Invalid encoded folder name.")?);
        }
        rest = &rest[end + 1..];
    }
    label.push_str(rest);
    Ok(display(&label, 1024))
}
#[cfg(test)]
mod tests;

pub mod state;
