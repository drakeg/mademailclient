# Desktop testing guide

## Current safe scope
Use fictional fixtures only. The app cannot connect accounts or send mail. Test builds are unsigned. Do not disable OS security protections; if the OS blocks a build, record the message and stop that installation test. Signing/notarization is a separate release gate. Use a spare Mac/user profile or disposable Windows VM rather than a daily work environment. Snapshot the VM first; keep shared folders, clipboard and personal credentials out of the VM.

## Automated checks
With Node 22+ and the pinned pnpm version from package.json installed (CI uses Node 22 and 24):

```sh
pnpm install --frozen-lockfile
pnpm audit --prod --audit-level=high
pnpm run check
pnpm test
pnpm desktop:pack
```

Run `pnpm desktop:smoke "<path-to-packaged-executable>"` on the same platform/architecture as the bundle. The runner creates and removes a temporary app profile, enforces a timeout and requires an explicit success marker. It verifies renderer isolation, native menu presence, bundled UI load, account filtering, search/empty state and rule preview. It is not an installer test. Keep stdout/stderr and record failures as failures.

## HTML parser dependency safety

The temporary pnpm overrides upgrade both mailparser HTML parsing paths from htmlparser2 10.1.0 to 12.0.0 and pin domutils 4.1.2 to address GHSA-42h4-gpjh-8xhf and GHSA-67qx-9g9r-35qr. Updating the parser as a unit keeps its DOM handler dependencies compatible. The changed parser stack uses MIT and BSD-2-Clause licenses. Remove the overrides once upstream mailparser and html-to-text resolve to patched versions; rerun the production audit, the HTML-only MIME conversion regression, and the packaged-app smoke checks before removing them.

## Manual installation acceptance
For each Mac architecture and Windows x64, record OS version, app version, commit, installer SHA-256, tester and date in docs/releases/alpha-acceptance.md.

1. Download only from the repository's matching workflow or release. Compare SHA-256 with the manifest (`shasum -a 256 <file>` on Mac; `Get-FileHash <file> -Algorithm SHA256` in PowerShell). A checksum detects differences; code signing establishes publisher identity.
2. Install without admin rights where supported. Stop and record unexpected permissions or OS trust blocks.
3. Launch from Applications/Start Menu with no development server running. Verify icon, title and all three panes.
4. Test native menus, Copy/Paste, zoom, window close/reopen and Quit/Exit. On Mac closing the last window should leave the app running; Dock activation reopens it. Windows should exit after the last window closes.
5. Test All inboxes, each account Inbox and Sent, Projects, Unread/Flagged, matching and empty search, compact spacing, sample archive/junk/trash and read/flag actions. No operation may touch real mail.
6. Open Rules, preview an invoice move, test missing folder validation and Escape/close. Tab through controls and verify visible focus. Check screen-reader labels and enlarged text.
7. Quit/relaunch; confirm sample state resets as documented. Test offline launch. Verify no real account or mail-sending action is offered as working.
8. Uninstall and inspect remaining app data. Record leftovers; do not remove unrelated folders. Upgrade testing requires a second version and stays pending until that exists.

## Later account integration testing
Use dedicated disposable accounts populated with synthetic messages. Start with read-only sync, then reversible moves, then replies to controlled recipients. Enable permanent deletion and auto responses only after idempotency, loop suppression, cooldown, retry and capability tests pass. Never use personal/work mailboxes as the first integration test.

## Release decision
Build and smoke success permit a draft only. A maintainer reviews native installation results, known issues and signing status before publication. Public normal-use distribution requires signed Windows binaries and signed/notarized Mac packages. No automatic promotion is configured.


## CI queue maintenance

All pull requests retain Node 22/24 validation, native Rust builds and the four-platform Electron installer matrix. Push-triggered CI runs on the integration branches (feat/project-foundation and main) and alpha tags; topic branches are validated through pull requests, or workflow dispatch when needed. This avoids duplicate push + PR runs competing for macOS runners. Previously observed macOS failures were job cancellations with no executed steps or logs, not reproduced application failures. Renovate groups minor/patch updates by ecosystem, limits concurrent PRs to three and retains the existing npm release-age gate; major upgrades remain separately reviewable.

The December 25 consolidation retains native triage and updates Mailparser, ImapFlow, Nodemailer (11.1.0 supersedes 10.6.11), domutils and keyring-core. Existing synthetic checks exercise the Nodemailer composer, outgoing attachments and STARTTLS refusal; local passes do not establish real provider acceptance.

Local validation: frozen installation and production audit passed; 113 JS tests, 51 Rust tests (one opt-in native-store test ignored), formatting and Clippy passed. On Apple Silicon, an ad-hoc signed packaged app passed strict codesign and 54 synthetic smoke checks. DMG installation, other platforms on the consolidated commit and real mail remain unverified.
