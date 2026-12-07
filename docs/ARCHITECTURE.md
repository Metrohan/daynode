# Daynode Architecture

## Overview

Daynode is a **modular monolith** compiled into a single Rust binary (`daynode`) serving server-rendered HTML (Askama) enhanced with HTMX partial updates and minimal vanilla JavaScript. All static assets (CSS, HTMX, minimal client-side syntax highlighter, PWA manifest, service worker, SVG icon) are embedded directly into the binary — zero external CDN dependencies and zero runtime disk I/O for assets.

```text
src/
├── main.rs        # Small Tokio runtime (2 workers, 4 blocking), graceful shutdown
├── app.rs         # Axum router, security headers, compression, 2 MiB body limit
├── config.rs      # Environment variable configuration + timezone validation
├── db.rs          # SQLx SQLite pool (max 4 conns), WAL/low-RAM pragmas, migrations
├── error.rs       # Unified AppError -> safe HTML error responses
├── auth/          # Argon2id (19 MiB + Semaphore), sessions, CSRF, login rate limiter
├── domain/        # Pure business logic & DB queries (tasks, notes, projects, tags, recurrence, search, portability)
└── web/           # HTTP/HTMX handlers & Askama templates
```

## Key Architectural Decisions & Trade-offs

### 1. Baseline `x86-64` Compilation for EVNODE
EVNODE runs an Intel Core 2 Duo T7700 (Merom), which lacks SSE4.x, POPCNT, AVX, and AVX2. `.cargo/config.toml` and `Dockerfile` enforce `-C target-cpu=x86-64` and `CFLAGS="-march=x86-64"` so binaries built on modern workstations never crash with `SIGILL` on EVNODE.

### 2. SQLite Configuration for HDD + 2 GB RAM
- `journal_mode = WAL` + `synchronous = NORMAL`: reduces random HDD fsync stalls while preserving crash consistency.
- `cache_size = -2000` (~2 MiB) and `mmap_size = 0`: keeps RSS predictable and well under the 25 MB idle target.
- `foreign_keys = ON` and `busy_timeout = 5000ms`: guarantees referential integrity and smooth concurrency on a 4-connection pool.
- External-content FTS5 tables (`tasks_fts`, `notes_fts`) are maintained by SQLite triggers (`AFTER INSERT/UPDATE/DELETE`), avoiding application-level index drift.

### 3. Argon2id Memory Guard
Default OWASP Argon2id (64 MiB) would spike RAM on a 2 GB server. Daynode uses `m_cost = 19456` (19 MiB, OWASP minimum for Argon2id), `t_cost = 2`, `p_cost = 1`, executed in `spawn_blocking` behind a `Semaphore(1)` combined with an in-memory sliding-window IP/username rate limiter (5 failures / 15 minutes). Concurrent login floods cannot OOM the host.

### 4. Lazy Recurrence Without a Background Scheduler
Instead of running a cron loop or background worker, recurring tasks spawn their next open occurrence atomically when completed (`toggle_task_complete`). Completed occurrences remain intact in Completed history, and idle CPU usage stays near 0%.

### 5. Client-Side Minimal Syntax Highlighting
Server-side `syntect` loads large grammar sets (~15–30 MB RAM), conflicting with the 10–25 MB idle RAM goal. Instead, Daynode embeds a ~2 KB zero-dependency tokenizer (`static/highlight.js`) that uses DOM text nodes (never `innerHTML`) for XSS-safe highlighting with zero server RAM overhead.

### 6. Security Model
- Session tokens are 32 random bytes stored as SHA-256 hashes in `sessions.id`.
- Cookies are `HttpOnly; SameSite=Lax; Path=/` (+ `Secure` when `DAYNODE_COOKIE_SECURE=true`).
- Every state-changing request verifies a per-session CSRF token in constant time (`subtle::ConstantTimeEq`) via `X-CSRF-Token` (auto-attached by HTMX) or hidden form input.
- Rendered Markdown (`pulldown-cmark`) is sanitized by `ammonia` before insertion into HTML.
