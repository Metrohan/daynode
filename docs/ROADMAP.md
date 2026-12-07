# Daynode Development Roadmap

## Completed MVP Phases

- **Phase 1 — Foundation:** Rust/Axum/Tokio/SQLx/Askama modular monolith, baseline `x86-64` build config, normalized SQLite schema + WAL pragmas + FTS5 triggers, Argon2id auth, sessions, CSRF, login rate limiting, security headers, responsive layout with light/dark/system themes.
- **Phase 2 — Core Task Management:** Projects CRUD/archive, quick task capture, Inbox/Today/Upcoming/Overdue/All/Completed/Project views, timezone-aware due dates/times, priorities, sanitized Markdown descriptions, subtasks, filtering/sorting, bulk operations.
- **Phase 3 — Note Management & Search:** Note CRUD, split Markdown editor + live preview with 600ms debounced HTMX autosave, checklists, embedded client-side syntax highlighting, shared tags, pinning, archiving, task-note linking, convert note to task, `.md` export, FTS5 global search.
- **Phase 4 — Productivity & Portability:** Lazy recurring tasks (daily/weekly/monthly/custom + end date), keyboard shortcuts, user settings (timezone/theme), WAL-safe `VACUUM INTO` SQLite backups, JSON/CSV/Markdown exports, and full workspace JSON import.
- **Phase 5 — PWA, Deployment & Profiling:** PWA manifest & static asset service worker, multi-stage `x86-64` Dockerfile, Docker Compose with resource limits, hardened systemd unit, automated benchmark harness, and full documentation.

## Post-MVP Backlog (Only When Needed)

- Vikunja backup/export importer (after inspecting real export format)
- Drag-and-drop manual task ordering
- Optional TOTP 2FA if exposed beyond private NetBird mesh
- EVNODE live benchmark run & Beszel telemetry comparison
