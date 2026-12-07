#!/usr/bin/env python3
"""Lightweight zero-dependency CLI for Daynode REST API v1.
Works identically from Claude Code, Codex, Antigravity, and MetoOS scripts.

Reads DAYNODE_URL (default http://127.0.0.1:8080) and DAYNODE_TOKEN from
environment or ~/.config/daynode/env.
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


def load_config():
    env_file = Path.home() / ".config" / "daynode" / "env"
    if env_file.is_file():
        for raw in env_file.read_text(encoding="utf-8").splitlines():
            line = raw.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            k = k.strip()
            v = v.strip().strip('"').strip("'")
            if k and k not in os.environ:
                os.environ[k] = v

    url = os.environ.get("DAYNODE_URL", "http://127.0.0.1:8080").rstrip("/")
    token = os.environ.get("DAYNODE_TOKEN", "").strip()
    if not token:
        print(
            "Error: DAYNODE_TOKEN is not set. Create a token in Daynode Settings and "
            "store DAYNODE_URL / DAYNODE_TOKEN in ~/.config/daynode/env (chmod 600).",
            file=sys.stderr,
        )
        sys.exit(2)
    return url, token


def api_call(method, path, payload=None, params=None):
    base_url, token = load_config()
    full_url = f"{base_url}{path}"
    if params:
        qs = urllib.parse.urlencode({k: v for k, v in params.items() if v is not None})
        if qs:
            full_url = f"{full_url}?{qs}"

    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    headers = {
        "Authorization": f"Bearer {token}",
        "Accept": "application/json",
    }
    if data is not None:
        headers["Content-Type"] = "application/json"

    req = urllib.request.Request(full_url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")
        print(f"HTTP {e.code}: {body}", file=sys.stderr)
        sys.exit(1)
    except urllib.error.URLError as e:
        print(f"Connection error: {e}", file=sys.stderr)
        sys.exit(1)


def main():
    p = argparse.ArgumentParser(prog="daynode_cli.py", description="Daynode API v1 CLI")
    sub = p.add_subparsers(dest="cmd", required=True)

    sub.add_parser("me")
    sub.add_parser("projects")

    ap = sub.add_parser("add-project")
    ap.add_argument("name")
    ap.add_argument("--description", default="")
    ap.add_argument("--color", default="#2563eb")
    ap.add_argument("--priority", type=int, default=1, choices=[0, 1, 2, 3])

    tk = sub.add_parser("tasks")
    tk.add_argument("--view", default="all")
    tk.add_argument("--project-id", type=int)
    tk.add_argument("--q")

    at = sub.add_parser("add-task")
    at.add_argument("title")
    at.add_argument("--description", default="")
    at.add_argument("--project-id", type=int)
    at.add_argument("--priority", type=int, default=0, choices=[0, 1, 2, 3])
    at.add_argument("--due-date")
    at.add_argument("--due-time")

    tt = sub.add_parser("toggle-task")
    tt.add_argument("task_id", type=int)

    nt = sub.add_parser("notes")
    nt.add_argument("--project-id", type=int)
    nt.add_argument("--unassigned", action="store_true")
    nt.add_argument("--q")

    an = sub.add_parser("add-note")
    an.add_argument("title")
    an.add_argument("--content", default="")
    an.add_argument("--project-id", type=int)
    an.add_argument("--tags", default="")

    asn = sub.add_parser("assign-note")
    asn.add_argument("note_id", type=int)
    asn.add_argument("--project-id", type=int)
    asn.add_argument("--unassign", action="store_true")

    tl = sub.add_parser("timeline")
    tl.add_argument("--week")

    ab = sub.add_parser("add-block")
    ab.add_argument("project_id", type=int)
    ab.add_argument("block_date")
    ab.add_argument("--start-time")
    ab.add_argument("--end-time")
    ab.add_argument("--title", default="")

    sr = sub.add_parser("search")
    sr.add_argument("query")

    args = p.parse_args()

    if args.cmd == "me":
        res = api_call("GET", "/api/v1/me")
    elif args.cmd == "projects":
        res = api_call("GET", "/api/v1/projects")
    elif args.cmd == "add-project":
        res = api_call(
            "POST",
            "/api/v1/projects",
            {
                "name": args.name,
                "description": args.description,
                "color": args.color,
                "priority": args.priority,
            },
        )
    elif args.cmd == "tasks":
        res = api_call(
            "GET",
            "/api/v1/tasks",
            params={"view": args.view, "project_id": args.project_id, "q": args.q},
        )
    elif args.cmd == "add-task":
        res = api_call(
            "POST",
            "/api/v1/tasks",
            {
                "title": args.title,
                "description_md": args.description,
                "project_id": args.project_id,
                "priority": args.priority,
                "due_date": args.due_date,
                "due_time": args.due_time,
            },
        )
    elif args.cmd == "toggle-task":
        res = api_call("POST", f"/api/v1/tasks/{args.task_id}/toggle")
    elif args.cmd == "notes":
        res = api_call(
            "GET",
            "/api/v1/notes",
            params={
                "project_id": args.project_id,
                "unassigned": "true" if args.unassigned else None,
                "q": args.q,
            },
        )
    elif args.cmd == "add-note":
        tags = [t.strip() for t in args.tags.split(",") if t.strip()]
        res = api_call(
            "POST",
            "/api/v1/notes",
            {
                "title": args.title,
                "content_md": args.content,
                "project_id": args.project_id,
                "tags": tags,
            },
        )
    elif args.cmd == "assign-note":
        res = api_call(
            "PATCH",
            f"/api/v1/notes/{args.note_id}",
            {"project_id": args.project_id, "unassign_project": args.unassign},
        )
    elif args.cmd == "timeline":
        res = api_call("GET", "/api/v1/timeline", params={"week": args.week})
    elif args.cmd == "add-block":
        res = api_call(
            "POST",
            "/api/v1/timeline/blocks",
            {
                "project_id": args.project_id,
                "block_date": args.block_date,
                "start_time": args.start_time,
                "end_time": args.end_time,
                "title": args.title,
            },
        )
    elif args.cmd == "search":
        res = api_call("GET", "/api/v1/search", params={"q": args.query})
    else:
        sys.exit(2)

    print(json.dumps(res, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
