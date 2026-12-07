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

## 2. EVNODE Benchmarks (Pending Live Measurement)

Target host: **EVNODE** (Intel Core 2 Duo T7700 @ 2.40 GHz, 2 GB DDR2, 1 TB HDD, Debian 13, x86_64).

After deploying the compiled `x86-64` binary or container to EVNODE, collect actual measurements with:

```bash
# 1. Verify binary runs without SIGILL on Core 2 Duo
/usr/local/bin/daynode --help || curl -fsS http://127.0.0.1:8080/healthz

# 2. Measure idle RSS and CPU usage (or inspect via Beszel)
ps -o pid,rss,vsz,%cpu,comm -p $(pgrep daynode)

# 3. Optional: copy target/release/examples/bench to EVNODE and run on the 1 TB HDD
./bench
```

Record observed EVNODE numbers in this section after live verification:

| Metric | Target | Measured (EVNODE) |
| --- | --- | --- |
| Idle RSS | 10–25 MB | _pending EVNODE run_ |
| Active RSS | < 50 MB | _pending EVNODE run_ |
| Idle CPU | < 1% | _pending EVNODE run_ |
| Startup time | — | _pending EVNODE run_ |
| 10,000 tasks FTS5 search | — | _pending EVNODE run_ |
