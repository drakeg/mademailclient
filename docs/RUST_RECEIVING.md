# Rust receiving and message triage (N04a–N04d)

This is the receive, explicit flag and folder-movement path for the Rust evaluation, not full mail-client parity. Existing Release installers remain the Electron application. No existing profile is opened or migrated. No Mailcraft code or assets are used.

## User flow

Startup is empty and does not read credentials or connect. File → Add Account… (Mac: also Made Mail → Accounts…) opens settings. Save settings, choose **Read mail…** for a saved account, review the servers, then **Load folders and Inbox**. Only incoming credentials are used for receiving. Each explicit load signs in using the saved IMAP configuration. SMTP verification remains a separate operation.

The sidebar contains All Inboxes, account Inboxes and the server's other folders. Nonselectable hierarchy parents are disabled. Opening a folder loads its newest 50 messages; All Inboxes combines the loaded Inbox pages. Select a message to retrieve its text. Mailbox → Refresh Current Folder refreshes the selected folder or all explicitly loaded inboxes. Load older messages in an individual folder retrieves up to 50 additional headers by UID, with a 1,000-message session cap per folder. Refresh resets pagination to the newest page. Search covers loaded headers only. Large UID search responses may exceed protocol safety limits; optional session-only auto-refresh polls loaded inboxes every five minutes when idle. It is off by default, defers while reading or configuring accounts, and resets inbox pagination. Incremental synchronization is not implemented.

Reading uses `EXAMINE`, header `BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)]`, and `UID FETCH … BODY.PEEK[]`. Opening mail still does not write read flags. Explicit Mark Read/Unread and Star/Unstar commands can change those two flags; badges update only after confirmation. Move to Folder includes server-advertised Archive, Junk, Trash and Not Junk paths. Reply, Reply All and Forward are available after loading the selected body; see the [separate compose workflow](RUST_COMPOSE.md). Rules and permanent purge remain disabled.

`--sample` opens invented mail without reading credentials. `--account-fixture` additionally enables temporary synthetic account settings, and blocks both verification and receiving at runtime. Never enter real credentials in either test workflow. Synthetic tests do not open existing profiles or accounts.

## Boundaries

- Reuses verification's TLS 1.2 minimum, OS trust/hostname checks, STARTTLS refusal of downgrade, public-only pinned DNS answers and 25-second endpoint deadline. Certificate checks are never bypassed. The deadline covers socket work; platform trust evaluation has the limitation described in RUST_CONNECTION_VERIFICATION.md.
- At most one receive worker and one replaceable pending request. Latest selection supersedes an older response. There is no automatic retry or account-operation popup. Credential-store access is released before network work; credentials are zeroized when settings drop.
- Server UID, folder and UIDVALIDITY are kept separately from monotonically allocated UI IDs. Opening a body re-examines its mailbox and refuses changed UIDVALIDITY. Stale worker results and removed accounts cannot populate the UI. Credential removal disconnects the account from the session; an already running read may finish but its result is discarded.
- IMAP framing caps each line at 8 KiB, frame at 1,100,000 bytes and grammar nesting at 32 before invoking the parser. Literal lengths are checked before allocating/reading; literal contents are opaque. Each command caps aggregate bytes at 2,200,000 and responses at 1,024.
- Up to 512 listed folders, 1,024-byte server paths, 50 headers per page, 64 KiB per header block. Modified UTF-7 folder display is decoded separately from the exact path used in commands. Quotes/backslashes are escaped; control characters are rejected. Unsolicited incomplete header updates are ignored, never assigned invented UIDs.
- Full raw message cap is 1 MiB, including attachments: larger messages show a limit error. MIME parsing is capped at 16 levels, 256 parts and one encoded-message nesting level; parser-limit flags cause a visible refusal. Text display is capped at 262,144 characters. Sender/subject are capped at 512/1,024 characters. HTML is converted to text, never executed or displayed in a browser; no images, links or attachment files are fetched/opened.
- Memory-only cache retains each account's Inbox plus at most one other folder, and only one opened body. Switching back can reload mail; exit discards mail. There is no offline storage, real-time synchronization or resume of connected sessions.
- Errors are fixed application messages, not raw server text. Mail and credential contents are not logged.

## Dependencies and review

`imap-proto` 0.17.0 (MIT OR Apache-2.0) supplies the IMAP response grammar; local bounded framing runs before parsing or cloning. `mail-parser` 1.0.1 (Apache-2.0 OR MIT) supplies MIME, encoded headers, character decoding and HTML-to-text. It was selected after reviewing its current upstream changelog, parser limits, lazy decoding and source. New transitive `encodify` and `hashify` use Apache-2.0 OR MIT; `nom` uses MIT, and existing charset/SIMD dependencies retain their upstream licenses. Version 1.0 includes upstream SIMD/UTF-8 unsafe internals; using Rust does not itself establish parser safety. Keep limits and hostile-input tests when updating.

Sources: [IMAP grammar API](https://docs.rs/imap-proto/0.17.0/imap_proto/), [MIME upstream changelog](https://github.com/stalwartlabs/mail-parser/blob/main/CHANGELOG.md), [MIME parser limits](https://docs.rs/mail-parser/1.0.1/mail_parser/struct.MessageParser.html). This implementation uses public independent libraries, not code from another mail client.

## Verification and limits of evidence

Synthetic protocol tests cover folder/encoded-header decoding, stable UID references, read-only requests, changed mailbox identity, command injection, response tags, hostile literal lengths/nesting/truncation, and HTML-to-text. A synthetic localhost TLS fixture exercises authentication followed by folder listing and an empty Inbox. State tests cover UID collisions across folders, obsolete worker replies, removal and latest pending selection. Core tests isolate folder/account scopes. Existing TLS and JavaScript tests remain required.

Mac GUI acceptance uses only fictional sample mail and the temporary account fixture. CI builds/test checks cover Mac, Windows and Linux; compilation is not proof of real-provider, accessibility or clean-machine runtime acceptance. No real account was connected for development validation. OAuth-only providers still require browser sign-in work and publisher registrations. Sending, mutation safety, richer receive/sync and installer cutover remain subsequent work.

### Unified refresh
Refresh All Inboxes queues each explicitly loaded account in deterministic order, using one worker. Selecting a folder or message cancels remaining batch work. Refresh preserves stable message identities and the other cached folder; changed UIDVALIDITY invalidates old identities. The newest-50 refresh limit and read-only browsing remain.

Unread navigation counts: All Inboxes, account Inboxes and cached folders show “N loaded unread” when positive. Counts include only cached headers, ignore search/unread filters, and update as cached pages are replaced or accounts removed. No badge is shown for zero or unloaded folders; this does not assert that the server folder is empty. Live message opening still leaves server read flags unchanged.

Pagination availability: older-message loading is disabled while mail work is queued/running, before a folder has loaded headers, at the 1,000-header cap, after UID 1 is reached or after a confirmed empty older page. A visible explanation accompanies the disabled command. Repeated requests cannot replace pending pagination. Exhaustion is scoped to account/folder and clears when that cached page is refreshed/evicted or the account removed; transient errors do not mark a folder exhausted.


## N04c — explicit reversible triage

Message menu and reader actions mark a selected message read/unread or starred/unstarred. Starred-only filtering combines with unread and loaded-header search. Unified list rows and the reader identify the owning account; actions target that account only. Sample mode changes fictional state locally; live mode sends only an explicit selected-message request.

The worker requires the exact folder and UIDVALIDITY, an explicit READ-WRITE SELECT response and PERMANENTFLAGS support for the requested system flag. It uses UID STORE +FLAGS.SILENT or -FLAGS.SILENT for only Seen or Flagged, then UID FETCH (UID FLAGS) to confirm the requested state. No other flags, message bodies, or deletion commands are written. If a write cannot be confirmed (including a disconnect), it is not retried, the UI shows the failure, and further flag actions for that message require a folder refresh. The operation is serialized with receive work and its result is not discarded merely because selection changes. Account removal invalidates the cached identity. Opening mail remains a read-only PEEK operation.

Evidence: scripted IMAP responses test exact write commands, preservation of unrelated flags, wrong UID, read-only and replaced folders, unsupported flags, failure after submission, and no automatic retry. State tests cover account-scoped updates, selection changes, duplicate dispatch and refresh after uncertainty. The N04c flag slice does not implement a persistent mutation journal, SMTP sending, offline sync or provider acceptance; the existing desktop app remains available.

## N04d — native folder movement

The Message menu and reader's Move to… dialog offer the selected message's same-account selectable folders. Server-advertised unique Archive, Junk and Trash roles have explicit action labels; restoring Junk to a listed Inbox is labeled Not Junk. No localized names are guessed; if a role is missing, use an explicitly listed custom folder. All/Flagged/Drafts/Sent and nonselectable destinations and sources are excluded, as are synthetic Inbox entries. Trash is a folder move, never an empty-folder or permanent deletion operation.

Each explicit operation requires MOVE and UIDPLUS, re-lists both paths, verifies source READ-WRITE and UIDVALIDITY, checks the exact UID exists, and submits a single UID MOVE. A matching single-message COPYUID, confirmed source absence and destination UIDVALIDITY/UID presence are required before removing the cached source row. The destination is reloaded when opened. No COPY/STORE Deleted/EXPUNGE fallback, retry, or cross-account transfer exists. Incomplete confirmation leaves the cached message unchanged and blocks subsequent writes until refresh; refresh both folders before deciding whether another action is appropriate. Queued mutations cannot be replaced by navigation; completion is account and reference scoped.

Scripted IMAP and state tests cover successful moves, unsupported capabilities, stale or read-only source, virtual/absent destinations, missing/wrong COPYUID, incomplete confirmation, navigation and account isolation. Real provider support and native UI acceptance remain unverified. Sending and drafts are covered by the separate [native compose slice](RUST_COMPOSE.md).
