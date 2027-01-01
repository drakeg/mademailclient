# Native daily-driver backlog

Priority order complements the existing [project plan](docs/PROJECT_PLAN.md) and [migration tasks](tasks/plan.md).

- P0: attachments and received attachment saving, safe forwarding, Sent-copy reconciliation, multiple durable drafts; validate real provider only with explicit owner permission.
- P0: secure persistent cache, restore accounts, incremental/background sync, account-scoped unified inbox, threading and structured search, bulk triage and folder management.
- P0: provider account edit/reconnect, OAuth registrations and secure token refresh, app passwords, signatures and aliases.
- P1: native rules with preview, history, undo where supported, safe explicit purge, smart folders.
- P0 release gate: clean-machine Mac ARM/Intel, Windows, Linux installation, accessibility and rollback-safe migration. Preserve the Electron release and profiles until acceptance.
