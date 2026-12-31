# Sprints

The current native migration is tracked in [tasks/plan.md](tasks/plan.md), [tasks/todo.md](tasks/todo.md) and [project plan](docs/PROJECT_PLAN.md). The legacy Electron release stays available until native acceptance.

| Sprint | Deliverables | Status |
|---|---|---|
| N04d | Folder movement, Archive/Junk/Trash/Not Junk | Merged (#99) |
| N05a | Native compose, saved identity, To/Cc/Bcc, reply modes, secure draft recovery, SMTP and durable delivery guard | Review |
| N05b | Safe attachment selection/snapshots, MIME receive/save, Sent folder verification, multi-draft management | Ready |
| N06 | Persistent cache, account restoration, incremental sync, structured search and rules | Backlog |
| N07 | Native migration, signed installers and clean-machine acceptance | Backlog |

Acceptance for N05a: locked workspace tests, Clippy/format, JS checks, synthetic SMTP and UI fixture, no real-provider claims. See [compose contract](docs/RUST_COMPOSE.md).
