use super::*;
use std::io::{self, BufReader, Cursor, Read};
struct Script {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}
impl Read for Script {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.input.read(b)
    }
}
impl Write for Script {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.output.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn script(text: &str) -> BufReader<Script> {
    BufReader::new(Script {
        input: Cursor::new(text.as_bytes().to_vec()),
        output: vec![],
    })
}
#[test]
fn folder_names_and_headers_keep_server_identity() {
    let mut stream = script(
        "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Noselect) \"/\" \"Parent\"\r\n* LIST () \"/\" \"&U,BTFw-\"\r\nR001 OK listed\r\n",
    );
    let list = folders(&mut stream).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(list[2].label, "台北");
    assert!(!list[1].selectable);
    let raw = "From: =?utf-8?Q?Ren=C3=A9?= <fixture@example.invalid>\r\nSubject: Hello\r\n\r\n";
    let mut stream = script(&format!(
        "* 1 EXISTS\r\n* OK [UIDVALIDITY 42] stable\r\nR001 OK [READ-ONLY] ready\r\n* 1 FETCH (UID 7 FLAGS () RFC822.SIZE 200 BODY[HEADER.FIELDS (FROM SUBJECT)] {{{}}}\r\n{})\r\nR001 OK done\r\n",
        raw.len(),
        raw
    ));
    let page = headers(&mut stream, "INBOX").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        page[0].reference,
        Reference {
            folder: "INBOX".into(),
            validity: 42,
            uid: 7,
            size: 200
        }
    );
    assert_eq!(page[0].sender, "René");
    assert!(page[0].unread);
    let commands = String::from_utf8_lossy(&stream.get_ref().output);
    assert!(commands.contains("EXAMINE \"INBOX\""));
    assert!(commands.contains("BODY.PEEK[HEADER.FIELDS"));
    assert!(!commands.contains("SELECT "));
}
#[test]
fn body_is_read_only_and_rejects_replaced_mailbox() {
    let reference = Reference {
        folder: "INBOX".into(),
        validity: 42,
        uid: 7,
        size: 200,
    };
    let raw = "Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hello</p><script>evil()</script><img src=\"https://example.invalid/pixel\">";
    let mut stream = script(&format!(
        "* 1 EXISTS\r\n* OK [UIDVALIDITY 42] stable\r\nR001 OK ready\r\n* 1 FETCH (UID 7 BODY[] {{{}}}\r\n{})\r\nR001 OK done\r\n",
        raw.len(),
        raw
    ));
    let text = body_from(&mut stream, &reference).unwrap_or_else(|e| panic!("{e}"));
    assert!(text.text.contains("Hello"));
    assert!(!text.text.contains("<img"));
    assert!(
        String::from_utf8_lossy(&stream.get_ref().output).contains("UID FETCH 7 (UID BODY.PEEK[])")
    );
    let mut changed = script("* 1 EXISTS\r\n* OK [UIDVALIDITY 43] replaced\r\nR001 OK ready\r\n");
    assert!(body_from(&mut changed, &reference).is_err());
    assert!(!String::from_utf8_lossy(&changed.get_ref().output).contains("FETCH"));
    let mut oversized = script("");
    let mut reference = reference;
    reference.size = 1_048_577;
    assert!(body_from(&mut oversized, &reference).is_err());
    assert!(oversized.get_ref().output.is_empty());
}
#[test]
fn command_injection_and_wrong_tags_fail_closed() {
    for name in ["bad\r\nSTORE 1 +FLAGS \\Deleted", "", "\0"] {
        assert!(quote(name).is_err());
    }
    assert_eq!(
        quote("a\"b\\c").unwrap_or_else(|e| panic!("{e}")),
        "\"a\\\"b\\\\c\""
    );
    assert!(command(&mut script("X OK wrong\r\n"), "LIST \"\" \"*\"").is_err());
    assert!(
        command(
            &mut script("R001 NO secret raw response\r\n"),
            "LIST \"\" \"*\""
        )
        .err()
        .unwrap_or_else(|| panic!("expected rejection"))
        .contains("refused")
    );
}

#[test]
fn text_preview_is_explicitly_truncated_and_message_complexity_is_bounded() {
    let text = "x".repeat(262_145);
    let mut raw = format!("Content-Type: text/plain\r\n\r\n{text}");
    let reference = Reference {
        folder: "INBOX".into(),
        validity: 1,
        uid: 1,
        size: raw.len() as u32,
    };
    let input = |raw: &str| {
        format!(
            "* 1 EXISTS\r\n* OK [UIDVALIDITY 1] ready\r\nR001 OK ready\r\n* 1 FETCH (UID 1 BODY[] {{{}}}\r\n{})\r\nR001 OK done\r\n",
            raw.len(),
            raw
        )
    };
    let body = body_from(&mut script(&input(&raw)), &reference).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        body.text
            .ends_with("[Text preview truncated at 262,144 characters.]")
    );
    raw = "Content-Type: multipart/mixed; boundary=x\r\n\r\n".into();
    for _ in 0..260 {
        raw.push_str("--x\r\nContent-Type: text/plain\r\n\r\npart\r\n");
    }
    raw.push_str("--x--\r\n");
    assert!(body_from(&mut script(&input(&raw)), &reference).is_err());
}

#[test]
fn older_page_uses_uid_cursor_and_rejects_changed_validity() {
    let cursor = Reference {
        folder: "INBOX".into(),
        validity: 42,
        uid: 100,
        size: 200,
    };
    let raw = "From: fixture@example.invalid\r\nSubject: Older\r\n\r\n";
    let mut stream = script(&format!(
        "* 80 EXISTS\r\n* OK [UIDVALIDITY 42] stable\r\nR001 OK ready\r\n* SEARCH 3 77\r\nR001 OK searched\r\n* 2 FETCH (UID 77 FLAGS () RFC822.SIZE 200 BODY[HEADER.FIELDS (FROM SUBJECT)] {{{}}}\r\n{})\r\nR001 OK done\r\n",
        raw.len(),
        raw
    ));
    let result =
        headers_before(&mut stream, "INBOX", Some(&cursor)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(result[0].reference.uid, 77);
    let commands = String::from_utf8_lossy(&stream.get_ref().output);
    assert!(commands.contains("UID SEARCH UID 1:99"));
    assert!(commands.contains("UID FETCH 77,3"));
    let mut changed = script("* 80 EXISTS\r\n* OK [UIDVALIDITY 43] changed\r\nR001 OK ready\r\n");
    assert!(headers_before(&mut changed, "INBOX", Some(&cursor)).is_err());
    assert!(!String::from_utf8_lossy(&changed.get_ref().output).contains("SEARCH"));
}

fn flag_reference() -> Reference {
    Reference {
        folder: "INBOX".into(),
        validity: 42,
        uid: 7,
        size: 200,
    }
}
fn select_writable() -> &'static str {
    "* 2 EXISTS\r\n* OK [UIDVALIDITY 42] stable\r\n* OK [PERMANENTFLAGS (\\Seen \\Flagged)] allowed\r\nR001 OK [READ-WRITE] ready\r\n"
}
#[test]
fn flag_writes_are_uid_scoped_absolute_and_confirmed() {
    for (change, operation, flags, expected) in [
        (
            FlagChange::Read(true),
            r"+FLAGS.SILENT (\Seen)",
            r"\Seen \Flagged",
            Flags {
                unread: false,
                flagged: true,
            },
        ),
        (
            FlagChange::Read(false),
            r"-FLAGS.SILENT (\Seen)",
            r"\Flagged",
            Flags {
                unread: true,
                flagged: true,
            },
        ),
        (
            FlagChange::Star(true),
            r"+FLAGS.SILENT (\Flagged)",
            r"\Seen \Flagged",
            Flags {
                unread: false,
                flagged: true,
            },
        ),
        (
            FlagChange::Star(false),
            r"-FLAGS.SILENT (\Flagged)",
            r"\Seen",
            Flags {
                unread: false,
                flagged: false,
            },
        ),
    ] {
        let mut stream = script(&format!(
            "{}R001 OK stored\r\n* 1 FETCH (UID 3 FLAGS ())\r\n* 2 FETCH (UID 7 FLAGS ({flags}))\r\nR001 OK fetched\r\n",
            select_writable()
        ));
        assert_eq!(
            change_flag_from(&mut stream, &flag_reference(), change),
            Ok(expected)
        );
        let commands = String::from_utf8_lossy(&stream.get_ref().output);
        assert_eq!(
            commands,
            format!(
                "R001 SELECT \"INBOX\"\r\nR001 UID STORE 7 {operation}\r\nR001 UID FETCH 7 (UID FLAGS)\r\n"
            )
        );
    }
}
#[test]
fn flag_writes_refuse_read_only_and_replaced_or_unsupported_folders() {
    for input in [
        select_writable().replace("READ-WRITE", "READ-ONLY"),
        select_writable().replace("UIDVALIDITY 42", "UIDVALIDITY 43"),
        select_writable().replace(r"\Seen ", ""),
        select_writable().replace(" [READ-WRITE]", ""),
    ] {
        let mut stream = script(&input);
        assert!(change_flag_from(&mut stream, &flag_reference(), FlagChange::Read(true)).is_err());
        assert!(!String::from_utf8_lossy(&stream.get_ref().output).contains("STORE"));
    }
}
#[test]
fn flag_writes_never_retry_or_claim_success_for_unconfirmed_updates() {
    for suffix in [
        "",
        "R001 NO refused\r\n",
        "R001 OK stored\r\n* 1 FETCH (UID 3 FLAGS (\\Seen))\r\nR001 OK fetched\r\n",
        "R001 OK stored\r\n* 2 FETCH (UID 7 FLAGS ())\r\nR001 OK fetched\r\n",
    ] {
        let mut stream = script(&format!("{}{suffix}", select_writable()));
        assert_eq!(
            change_flag_from(&mut stream, &flag_reference(), FlagChange::Read(true)),
            Err("Flag change not confirmed. Refresh this folder before trying again.")
        );
        let commands = String::from_utf8_lossy(&stream.get_ref().output);
        assert_eq!(commands.matches("UID STORE").count(), 1);
        assert!(!commands.contains("EXPUNGE"));
    }
}

fn archive_target() -> Folder {
    Folder {
        path: "Saved".into(),
        label: "Saved".into(),
        selectable: true,
        role: FolderRole::Archive,
    }
}
const MOVE_CAPS: &str = "* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\nR001 OK caps\r\n";
const MOVE_LIST: &str =
    "* LIST () \"/\" \"INBOX\"\r\n* LIST (\\Archive) \"/\" \"Saved\"\r\nR001 OK listed\r\n";
const MOVE_SELECT: &str = "* OK [UIDVALIDITY 42] stable\r\nR001 OK [READ-WRITE] ready\r\n";
const MOVE_EXISTS: &str = "* SEARCH 7\r\nR001 OK search\r\n";

#[test]
fn move_confirms_both_mailboxes_and_uses_only_one_uid() {
    let mut stream = script(&format!(
        "{MOVE_CAPS}{MOVE_LIST}{MOVE_SELECT}{MOVE_EXISTS}* OK [COPYUID 51 7 9] copied\r\n* 1 EXPUNGE\r\nR001 OK moved\r\n* SEARCH\r\nR001 OK absent\r\n* 1 EXISTS\r\n* OK [UIDVALIDITY 51] stable\r\nR001 OK [READ-ONLY] selected\r\n* SEARCH 9\r\nR001 OK found\r\n"
    ));
    assert_eq!(
        move_from(&mut stream, &flag_reference(), &archive_target()),
        Ok(())
    );
    let commands = String::from_utf8_lossy(&stream.get_ref().output);
    assert_eq!(commands.matches("UID MOVE 7 \"Saved\"").count(), 1);
    assert!(!commands.contains("UID COPY"));
    assert!(!commands.contains("STORE"));
    assert!(!commands.contains("EXPUNGE"));
    assert!(commands.contains("UID SEARCH UID 9"));
}
#[test]
fn move_refuses_unsafe_or_stale_targets_before_mutation() {
    for responses in [
        "* CAPABILITY IMAP4rev1 UIDPLUS\r\nR001 OK caps\r\n".to_string(),
        format!(
            "{MOVE_CAPS}* LIST () \"/\" \"INBOX\"\r\n* LIST (\\All) \"/\" \"Saved\"\r\nR001 OK listed\r\n"
        ),
        format!("{MOVE_CAPS}* LIST () \"/\" \"INBOX\"\r\nR001 OK listed\r\n"),
        format!(
            "{MOVE_CAPS}{MOVE_LIST}* OK [UIDVALIDITY 43] changed\r\nR001 OK [READ-WRITE] ready\r\n"
        ),
        format!(
            "{MOVE_CAPS}{MOVE_LIST}* OK [UIDVALIDITY 42] stable\r\nR001 OK [READ-ONLY] ready\r\n"
        ),
        format!("{MOVE_CAPS}{MOVE_LIST}{MOVE_SELECT}* SEARCH\r\nR001 OK absent\r\n"),
    ] {
        let mut stream = script(&responses);
        assert!(move_from(&mut stream, &flag_reference(), &archive_target()).is_err());
        assert!(!String::from_utf8_lossy(&stream.get_ref().output).contains("UID MOVE"));
    }
}
#[test]
fn ambiguous_move_is_never_retried_or_falsely_confirmed() {
    for reply in [
        "",
        "R001 OK moved without copyuid\r\n",
        "R001 OK [COPYUID 51 8 9] wrong uid\r\n",
        "R001 OK [COPYUID 51 7 9] moved\r\n* SEARCH 7\r\nR001 OK still present\r\n",
        "R001 OK [COPYUID 51 7 9] moved\r\n* SEARCH\r\nR001 OK absent\r\n* 1 EXISTS\r\n* OK [UIDVALIDITY 52] changed\r\nR001 OK selected\r\n",
    ] {
        let mut stream = script(&format!(
            "{MOVE_CAPS}{MOVE_LIST}{MOVE_SELECT}{MOVE_EXISTS}{reply}"
        ));
        assert!(move_from(&mut stream, &flag_reference(), &archive_target()).is_err());
        let commands = String::from_utf8_lossy(&stream.get_ref().output);
        assert_eq!(commands.matches("UID MOVE").count(), 1);
        assert!(!commands.contains("STORE"));
        assert!(!commands.contains("COPY"));
        assert!(!commands.contains("EXPUNGE"));
    }
}
