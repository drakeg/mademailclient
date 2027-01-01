# Contributor and agent instructions

Read README.md, CONTRIBUTING.md, docs/ARCHITECTURE.md, and docs/PROJECT_PLAN.md before changes. Keep implemented behavior separate from planned features. Work on a topic branch; do not merge or deploy without maintainer direction.

Keep domain logic in packages/core independent of UI and provider SDKs. Use synthetic fixtures only. Never commit messages, passwords, OAuth tokens, or account identifiers from real users. Render mail content as untrusted data; plain text is the default.

Rule planning is pure and cannot mutate mail. Execution belongs behind an authorized provider adapter and durable worker. Permanent deletion must never be a fallback for unsupported Trash or Junk. Automatic replies need durable cooldown and loop prevention before execution is introduced.

Run `npm test` and `npm run check`; exercise changed UI manually. Add behavioral tests for rule changes and adapter security boundaries. Update documentation and backlog statuses with evidence. Do not claim provider integration, desktop support, or production readiness from mocks.

No dependency additions without a documented need and license/security review. Prefer small cohesive PRs. Do not create parallel agents unless explicitly requested by the user.

Keep application commands in native OS menus (and the browser top menu). The sidebar is mailbox/folder navigation only: do not reintroduce Rules, Add Account, settings, or utility commands there. Selected-message actions belong in Message/the reading pane and must reflect capabilities and Junk/Not Junk context. Read docs/MENU_LAYOUT.md before workspace changes.

Rust desktop migration: read docs/RUST_DESKTOP.md, tasks/plan.md and ADR 0004. No Mailcraft code, assets or implementation excerpts may be incorporated. The future desktop runtime must not depend on Electron or a webview. The Rust evaluation supports read-only browsing, explicit confirmed flag/move operations, and bounded plain-text SMTP submission with a durable send claim, not provider parity (see docs/RUST_RECEIVING.md): never open existing profiles or real accounts during tests. Preserve the existing app until explicit migration/cutover acceptance. Before Rust PRs run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked`; retain the existing JS checks while both implementations coexist. Validate Windows and Linux builds in CI and distinguish compilation from native runtime/accessibility acceptance.

Keep README badges aligned with actual manifests, license and workflows; use dynamic GitHub status and release badges, never hardcoded passing statuses.

For native compose changes, read docs/RUST_COMPOSE.md. Never reset a submitted/uncertain record into an editable draft automatically; a provider acceptance response is not delivery proof. Keep fixture paths network- and OS-credential-free.

## Paperclip GitHub-first development (organization standard)

Follow [central Paperclip GitHub-first standard](https://github.com/drakeg/madmallard-repository-standards/blob/main/PAPERCLIP_GITHUB_FIRST.md). Paperclip agents must use independently hosted, isolated development runners: fetch this repository's **actual default branch**, implement and test in a `paperclip/<agent>/<task>` branch, push the exact revision, and dispatch the GitHub-hosted `paperclip-pr-publish.yml` workflow with branch/full SHA/open issue number. A real PR URL and passing CI are delivery requirements. Do not depend on the owner's MacBook Pro, share GitHub tokens in containers or GitHub issues, use generated setup credentials, or bypass branch protections. Keep this repository's app/deployment behavior and data unchanged unless separately authorized; GitHub hosts CI/PR and eligible static Pages, while existing dynamic hosting stays in place.
