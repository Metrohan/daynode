# Daynode — Self-hosted task manager and Markdown notes

Daynode is a lightweight workspace for personal tasks, Markdown notes, and weekly planning. Run it on your own computer, home server, or homelab with Docker Compose or a single Rust binary. Your workspace lives in one SQLite database.

Daynode brings a task inbox, a sticky-note board, and a project timeline into one mobile-friendly web app. It uses server-rendered pages with HTMX and runs comfortably on legacy hardware — measured live on a **2007 Intel Core 2 Duo T7700 (2 GB DDR2)** at **11.9 MB RSS** (`13.1 MB` peak over 4+ days), **0.0% idle CPU**, and **~2.3 ms** median SSR response time (see [benchmarks](docs/BENCHMARKS.md)).

![Daynode dashboard showing project priorities, sticky notes, and today's tasks](docs/screenshots/dashboard.png)

## Try Daynode

Pull and run the multi-arch container image from **GitHub Container Registry** (`linux/amd64` baseline x86-64 + `linux/arm64`):

```sh
docker run -d \
  --name daynode \
  --restart unless-stopped \
  -p 127.0.0.1:8080:8080 \
  -v daynode_data:/data \
  ghcr.io/metrohan/daynode:latest
```

Open [the setup page](http://127.0.0.1:8080/setup), create an account, then add a Post-it on **Home** and a task in **Inbox**. For offline installation, prebuilt release tarballs and SHA-256 checksums are also attached to [GitHub Releases](https://github.com/Metrohan/daynode/releases).

## What you can do

- **Manage tasks.** Capture ideas in an inbox, then organize them into projects with due dates, priorities, subtasks, and recurring tasks. Use Today, Upcoming, Overdue, and Completed views to plan the day.
- **Take Markdown notes.** Use live preview and autosave, pin notes, tag them, link them to tasks, or turn a sticky note into a task.
- **Plan by week.** Follow projects on a weekly timeline and see dates in a monthly calendar. Google Calendar and ICS integrations are available.
- **Find and export your work.** Search tasks and notes with SQLite FTS5. Export tasks as JSON or CSV, notes as Markdown, or the full workspace as JSON. Create a live SQLite backup.
- **Use it on a phone or automate it.** Install the progressive web app where supported, or connect scripts and assistants through a token-authenticated REST API and Python CLI.

## Screenshots and demo

### Capture an idea with Quick Post-it

Choose a color, add the note, and see it appear on the board.

![A mint Quick Post-it is created and appears on the Daynode board](docs/screenshots/quick-post-it.gif)

| Weekly timeline | Markdown note editor |
| --- | --- |
| [![Weekly project timeline with scheduled focus blocks](docs/screenshots/weekly-timeline.png)](docs/screenshots/weekly-timeline.png) | [![Markdown checklist editor and live preview](docs/screenshots/markdown-editor.png)](docs/screenshots/markdown-editor.png) |

<details>
<summary>Mobile notes in dark mode</summary>

<img src="docs/screenshots/mobile-notes.png" width="300" alt="Daynode on a phone showing dark-mode sticky notes and bottom navigation">

</details>

## Quick start

### Build with Docker Compose

```sh
git clone https://github.com/Metrohan/daynode.git
cd daynode
docker compose up --build -d
```

Open [http://127.0.0.1:8080/setup](http://127.0.0.1:8080/setup) to create your account. Compose binds to localhost by default and keeps your database in a named Docker volume. For a reverse proxy or remote access, see the [deployment guide](docs/DEPLOYMENT.md).

### Build and run with Rust

```sh
git clone https://github.com/Metrohan/daynode.git
cd daynode
cp .env.example .env
cargo run --locked
```

Open [http://127.0.0.1:8080/setup](http://127.0.0.1:8080/setup). With the example configuration, the database lives at `data/daynode.db`.

## Documentation

- [Installation with Docker or systemd](docs/DEPLOYMENT.md)
- [Backups, restore, and data export](docs/BACKUP.md)
- [REST API, Python CLI, and second-brain integration](docs/AGENTS_AND_SECOND_BRAIN.md)
- [OpenAPI 3.1 specification](docs/openapi.yaml)
- [Architecture and design decisions](docs/ARCHITECTURE.md)
- [Benchmarks and performance](docs/BENCHMARKS.md)
- [Roadmap](docs/ROADMAP.md)

Daynode is available under the [MIT License](LICENSE). It uses [htmx 2.0.4](https://github.com/bigskysoftware/htmx/tree/v2.0.4), distributed under the [Zero-Clause BSD license](https://github.com/bigskysoftware/htmx/blob/v2.0.4/LICENSE).
