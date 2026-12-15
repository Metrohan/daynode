# AI Agent & Second Brain (MetoOS) Integration

Daynode exposes a lightweight JSON REST API (`/api/v1/*`) secured by SHA-256 hashed personal Bearer tokens. Because it requires no extra server daemons, it works identically with **Claude Code**, **Codex**, **Antigravity**, and **MetoOS**.

## 1. One-Time Token Setup

1. Open Daynode → **Settings** → **API Tokens**.
2. Create a token (e.g., `MetoOS Agent`) and copy the `dn_...` value (shown once).
3. Store it outside any git repository:

```bash
mkdir -p ~/.config/daynode
cat > ~/.config/daynode/env <<'EOF'
DAYNODE_URL=http://127.0.0.1:8080
DAYNODE_TOKEN=dn_your_token_here
EOF
chmod 600 ~/.config/daynode/env
```

4. Verify connection:

```bash
python3 ~/Desktop/Projects/daynode/scripts/daynode_cli.py me
```

## 2. REST API v1 Endpoints

Full machine-readable specification: [`docs/openapi.yaml`](openapi.yaml).

All endpoints require `Authorization: Bearer dn_...`:

- `GET /api/v1/me`
- `GET /api/v1/projects`, `POST /api/v1/projects`, `PATCH /api/v1/projects/{id}`, `DELETE /api/v1/projects/{id}`
- `GET /api/v1/tasks?view=today|inbox|upcoming|overdue|all|completed&project_id=...`
- `POST /api/v1/tasks`, `GET /api/v1/tasks/{id}`, `PATCH /api/v1/tasks/{id}`, `DELETE /api/v1/tasks/{id}`, `POST /api/v1/tasks/{id}/toggle`
- `POST /api/v1/tasks/{id}/subtasks`, `POST /api/v1/subtasks/{id}/toggle`, `DELETE /api/v1/subtasks/{id}`
- `GET /api/v1/notes?project_id=...&unassigned=true&archived=true&q=...`
- `POST /api/v1/notes`, `GET /api/v1/notes/{id}`, `PATCH /api/v1/notes/{id}`, `DELETE /api/v1/notes/{id}`
- `POST /api/v1/notes/{id}/links`, `DELETE /api/v1/notes/{id}/links/{task_id}`
- `GET /api/v1/timeline?week=YYYY-MM-DD`, `POST /api/v1/timeline/blocks`, `PATCH /api/v1/timeline/blocks/{id}`, `DELETE /api/v1/timeline/blocks/{id}`
- `GET /api/v1/calendar?month=YYYY-MM`, `POST /api/v1/calendar/events`, `PATCH /api/v1/calendar/events/{id}`, `DELETE /api/v1/calendar/events/{id}`
- `GET /api/v1/search?q=...`

## 3. Dual-Write with MetoOS (Second Brain + Git)

MetoOS includes a shared skill at `.agents/skills/daynode/SKILL.md` discovered by Claude Code, Codex, and Antigravity. When you ask any agent to save a task, quick note, or weekly plan to both your second brain and Daynode, the agent:

1. Writes the Markdown note/task to MetoOS (and commits to vault git per vault rules).
2. Mirrors the note, task, or timeline block to Daynode via `daynode_cli.py`.
