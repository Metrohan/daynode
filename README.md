# Daynode

Lightweight, self-hosted personal task and note workspace inspired by Jotty, TickTick, and Google Keep.

Built as a single Rust executable backed by a single SQLite database, engineered specifically for low-resource hardware such as **EVNODE** (Intel Core 2 Duo T7700, 2 GB DDR2, 1 TB HDD, Debian 13, baseline `x86-64` without AVX/SSE4.x).

## Features

- **Tasks:** Quick capture, Inbox default, Today / Upcoming / Overdue / All / Completed / Project views, Markdown descriptions (sanitized with `ammonia`), due dates & optional times (`Europe/Istanbul` default, configurable), priorities, subtasks, bulk actions, filtering & sorting, and lazy recurring tasks (no background scheduler).
- **Notes:** Markdown editor with debounced HTMX autosave (600ms) and live sanitized preview, checklists, zero-CDN embedded client-side code syntax highlighting, tags shared with tasks, pinning, archive/restore, task-note links, convert note to task, and `.md` export.
- **Projects:** Customizable projects with color, description, archive status, and open task counts.
- **Full-Text Search:** SQLite FTS5 (`tasks_fts` + `notes_fts`) synchronized via database triggers with BM25 ranking.
- **Security:** First-run `/setup` account lock, Argon2id tuned for low-RAM hardware (`19 MiB`, `p=1`, serialized via semaphore), HttpOnly + SameSite=Lax session cookies (`Secure` over HTTPS), constant-time CSRF verification, login rate limiting, and strict security headers.
- **Data Ownership:** Online WAL-safe SQLite backup (`VACUUM INTO`), JSON/CSV task export, Markdown note export, and full workspace JSON export/import.
- **Mobile & PWA:** Responsive layout with mobile bottom navigation, collapsible drawer, light/dark/system themes, `manifest.json`, and static asset service worker.

## Quick Start (Development)

```bash
cp .env.example .env
cargo run
```

Open `http://127.0.0.1:8080` to complete initial account setup at `/setup`.

## Documentation

- [Architecture & Design Decisions](docs/ARCHITECTURE.md)
- [Installation & Deployment (Docker, systemd, EVNODE)](docs/DEPLOYMENT.md)
- [Backup, Restoration & Data Portability](docs/BACKUP.md)
- [Benchmarks & Performance Profiling](docs/BENCHMARKS.md)
- [Development Roadmap](docs/ROADMAP.md)
