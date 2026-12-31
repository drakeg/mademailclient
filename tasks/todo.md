# Active migration tasks

- [x] Record owner direction, scope, migration order and acceptance gates.
- [x] N01: implement and test Rust mailbox model and offline desktop shell.
- [x] N01: validate Mac window, sample selection/read marking, per-account Inbox and native View → All Inboxes.
- [ ] N01: build Mac/Windows/Linux in CI; native Windows/Linux runtime acceptance still pending.
- [ ] N02: accept/reject toolkit after keyboard, accessibility, text editing and OS behavior checks.
- [ ] N03–N07: implement in ordered, reviewed PRs; do not retire Electron prematurely.

PR health: #13 and #16 were conflict-free at inspection; CI passed and installer jobs queued. Verify final runs before reporting them complete.

N02 keyboard/text slice: implement scoped arrow/Home/End message navigation, F6 pane cycling, explicit row focus on click, account-labelled Inbox controls and read-only selectable reader. Route native Copy/Select All to focused egui controls. Tests cover duplicate numeric IDs across accounts, scope removal, empty lists and navigation boundaries. Full accessibility/IME and Windows/Linux manual acceptance are not marked complete.

N03a: implement a separate unverified Accounts settings form and explicit OS credential storage. Preserve Electron profiles; use only synthetic acceptance fixtures. Account connection/discovery/OAuth and native-store restart acceptance remain later slices. See docs/RUST_ACCOUNT_STORAGE.md for limits, recovery and dependency review.

N03b: add explicit trusted-TLS IMAP/SMTP authentication checks for saved Rust settings, with independent results and exact-server consent. Validate with synthetic loopback TLS/STARTTLS servers; do not connect the owner's accounts. Read-only receiving is the next implemented slice; sending and public-provider acceptance remain pending.

N03c: restore provider presets from merged PR #25, which targeted the previous feature branch and was absent from the active base. Preserve Gmail/Yahoo/iCloud defaults and custom-field safeguards.

N04a: implement explicit read-only folder/header/body loading, empty startup, scope isolation, stable server references, stale response guards and bounded plain-text decoding. See docs/RUST_RECEIVING.md. Synthetic tests and Mac sample/temporary-settings GUI checks passed; cross-platform CI and real-provider acceptance must be reported separately. Sending, mutations, synchronization and installer cutover remain backlog.


N04b (partial): loaded-header search and unread filter, counts, clear action and scoped keyboard navigation implemented. Server search, incremental synchronization and mailbox mutation remain open.

N04b refresh slice: unified refresh visits explicitly loaded accounts sequentially; selection cancels remaining refresh work. Stable UIDVALIDITY/UID retains UI identity and unchanged cached text; refreshing Inbox preserves the other cached folder. Still newest 50, read-only; no incremental server sync or pagination.

N04b pagination: individual folders load older UID pages, deduplicate and preserve existing messages, reject changed UIDVALIDITY, cap loaded headers at 1,000. Refresh resets pagination. Background sync and mutations remain open.

N04b background refresh: opt-in session-only five-minute inbox polling, deferred during reading, account settings and queued requests. Incremental sync and mutations remain open.

Competitive benchmark: MailCraft (UCSLabs/mailcraft), feature inspiration only, no code copied. Prioritize offline cache, incremental sync, structured search, conversation threading, undo and shared command registry. Keep functional Electron installation until native parity. Structured loaded-mail search implemented in Electron; server search and cross-folder scope remain open.

Structured search packaging repair: allowlist shared module and regression-check renderer imports. Add Ctrl/Cmd+F focus and Escape to clear search.
Unread navigation counts: All Inboxes, account Inboxes and cached folders show “N loaded unread” when positive. Counts include only cached headers, ignore search/unread filters, and update as cached pages are replaced or accounts removed. No badge is shown for zero or unloaded folders; this does not assert that the server folder is empty. Live message opening still leaves server read flags unchanged.
Validation: Mac fictional sample showed two unified unread headers and one per account; opening Morgan reduced only that account/unified count. Searching for no match left counts unchanged. Empty startup showed no count. Rust formatting/clippy, workspace tests (44 passed, one opt-in native-store test ignored), JavaScript tests (109 passed) and syntax checks passed locally. Windows/Linux runtime validation remains pending.

Pagination availability: older-message loading is disabled while mail work is queued/running, before a folder has loaded headers, at the 1,000-header cap, after UID 1 is reached or after a confirmed empty older page. A visible explanation accompanies the disabled command. Repeated requests cannot replace pending pagination. Exhaustion is scoped to account/folder and clears when that cached page is refreshed/evicted or the account removed; transient errors do not mark a folder exhausted.
Validation: 46 Rust tests and all 109 JavaScript tests passed; one opt-in native-store test ignored. Formatting, clippy and JavaScript syntax checks passed. Synthetic state tests cover exhaustion/reset, account isolation, duplicate pending requests, UID 1 and the cache cap. Mac sample navigation remained functional and pagination remained hidden in fictional mode. Live disabled-state UI and provider acceptance remain unverified; no real accounts were opened.

N04c: explicit read/unread and star/unstar, confirmed UID STORE + FETCH, account isolation, uncertainty gate and loaded starred filter. Implemented for review; provider and native runtime acceptance remain pending. Next: safe MOVE and role mapping, then sending and drafts.

N04d: same-account native folder movement, role labels, strict UID MOVE + COPYUID and source/destination verification, uncertain-outcome gate. Implemented for review. Provider acceptance and native runtime checks remain outstanding. Next: draft composition and SMTP submission.

## N05a — native outgoing workflow (review)

Implemented: saved-account From selection, To/Cc/Bcc, new mail/reply/reply-all/text forward, bounded secure single-draft autosave and recovery, authenticated TLS SMTP submission and a durable accepted/uncertain send guard. Synthetic MIME, journal interruption, recipient isolation, native render and TLS submission tests are required. See [native compose contract](../docs/RUST_COMPOSE.md). Attachments, multi-draft management, Sent-folder confirmation, offline cache and actual provider acceptance remain open.
