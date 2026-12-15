# Daynode Benchmarks & Performance Profiling

> **Important:** Development-machine results and EVNODE target-server results are strictly separated below. Never extrapolate SSD/modern-CPU numbers directly to a Core 2 Duo + HDD host without measuring on EVNODE.

## 1. Development Machine Benchmarks (Measured)

- **Host CPU:** 12th Gen Intel(R) Core(TM) i5-12450H
- **Build profile:** `cargo build --release` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `RUSTFLAGS="-C target-cpu=x86-64"`)
- **Command:** `cargo run --release --example bench`
- **Release binary size:** **9.0 MB** (single executable with embedded SQLite/FTS5, Askama templates, CSS, HTMX, minimal highlighter, PWA assets)

| Metric | Target | Measured (Dev Machine) |
| --- | --- | --- |
| Startup + migration time | — | **2.37 ms** |
| Idle RSS (after startup) | 10–25 MB | **7.20 MB** |
| Active RSS (after 10k tasks + 500 large notes) | < 50 MB | **14.59 MB** |
| Task creation latency (avg, 50 sequential WAL inserts) | — | **0.10 ms** |
| 1,000 tasks — Today view query | — | **1.61 ms** |
| 1,000 tasks — FTS5 search | — | **1.15 ms** |
| 10,000 tasks — Today view query | — | **2.86 ms** |
| 10,000 tasks — FTS5 search | — | **2.35 ms** |
| 500 large Markdown notes (~2 MB total) — FTS5 search | — | **2.37 ms** |
| Large Markdown note (~4 KB) render + `ammonia` sanitize | — | **0.34 ms** |

## 2. EVNODE Benchmarks (Measured Live — 2026-12-15)

Target host: **EVNODE** (`Intel(R) Core(TM)2 Duo CPU T7700 @ 2.40GHz`, 2 cores, 2 GB DDR2 RAM, 1 TB HDD, Debian GNU/Linux 13 trixie, kernel `6.12.113+deb13-amd64`).

Measured on the live native binary (`/home/metonode/.local/bin/daynode`, 12 MB) after **4.17 days (`360,650 s`) continuous uptime**:

| Metric | Target | Measured (EVNODE) |
| --- | --- | --- |
| Live RSS (`VmRSS`, 4.17 d uptime) | 10–25 MB | **11.90 MB** (`12,184 kB`) |
| Peak RSS (`VmHWM`, 4.17 d uptime) | < 50 MB | **13.14 MB** (`13,460 kB`) |
| Idle CPU | < 1% | **0.0%** (3 OS threads) |
| `GET /healthz` response time (10x curl) | — | **2.26 ms** median (`2.15–2.42 ms` warm; `6.23 ms` first) |
| `GET /login` SSR page render (10x curl) | — | **2.30 ms** median (`2.25–2.48 ms` warm; `36.51 ms` first) |
| Synthetic `bench` binary (10k tasks FTS5 on HDD) | — | _not yet run on EVNODE_ |

Reproduce live host metrics on EVNODE:

```bash
ps -o pid,rss,vsz,%cpu,etimes,comm -p $(pgrep -x daynode)
grep -E "VmRSS|VmHWM|Threads" /proc/$(pgrep -x daynode)/status
for i in $(seq 1 10); do curl -o /dev/null -s -w "%{http_code} %{time_total}s\n" http://127.0.0.1:8080/healthz; done
```
