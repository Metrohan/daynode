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

    # Projects
    sub.add_parser("projects")

    ap = sub.add_parser("add-project")
    ap.add_argument("name")
    ap.add_argument("--description", default="")
    ap.add_argument("--color", default="#2563eb")
    ap.add_argument("--icon", default="folder")
    ap.add_argument("--priority", type=int, default=1, choices=[0, 1, 2, 3])

    up = sub.add_parser("update-project")
    up.add_argument("project_id", type=int)
    up.add_argument("--name")
    up.add_argument("--description")
    up.add_argument("--color")
    up.add_argument("--icon")
    up.add_argument("--priority", type=int, choices=[0, 1, 2, 3])
    up.add_argument("--archive", action="store_true")
    up.add_argument("--unarchive", action="store_true")

    dp = sub.add_parser("delete-project")
    dp.add_argument("project_id", type=int)

    # Tasks & Subtasks
    tk = sub.add_parser("tasks")
    tk.add_argument("--view", default="all")
    tk.add_argument("--project-id", type=int)
    tk.add_argument("--q")

    gt = sub.add_parser("get-task")
    gt.add_argument("task_id", type=int)

    at = sub.add_parser("add-task")
    at.add_argument("title")
    at.add_argument("--description", default="")
    at.add_argument("--project-id", type=int)
    at.add_argument("--priority", type=int, default=0, choices=[0, 1, 2, 3])
    at.add_argument("--due-date")
    at.add_argument("--due-time")

    ut = sub.add_parser("update-task")
    ut.add_argument("task_id", type=int)
    ut.add_argument("--title")
    ut.add_argument("--description")
    ut.add_argument("--project-id", type=int)
    ut.add_argument("--unassign-project", action="store_true")
    ut.add_argument("--priority", type=int, choices=[0, 1, 2, 3])
    ut.add_argument("--due-date")
    ut.add_argument("--clear-due-date", action="store_true")
    ut.add_argument("--due-time")
    ut.add_argument("--clear-due-time", action="store_true")
    ut.add_argument("--tags")

    dt = sub.add_parser("delete-task")
    dt.add_argument("task_id", type=int)

    tt = sub.add_parser("toggle-task")
    tt.add_argument("task_id", type=int)

    ast = sub.add_parser("add-subtask")
    ast.add_argument("task_id", type=int)
    ast.add_argument("title")

    tst = sub.add_parser("toggle-subtask")
    tst.add_argument("subtask_id", type=int)

    dst = sub.add_parser("delete-subtask")
    dst.add_argument("subtask_id", type=int)

    # Notes
    nt = sub.add_parser("notes")
    nt.add_argument("--project-id", type=int)
    nt.add_argument("--unassigned", action="store_true")
    nt.add_argument("--archived", action="store_true")
    nt.add_argument("--q")

    gn = sub.add_parser("get-note")
    gn.add_argument("note_id", type=int)

    an = sub.add_parser("add-note")
    an.add_argument("title")
    an.add_argument("--content", default="")
    an.add_argument("--project-id", type=int)
    an.add_argument("--tags", default="")

    un = sub.add_parser("update-note")
    un.add_argument("note_id", type=int)
    un.add_argument("--title")
    un.add_argument("--content")
    un.add_argument("--project-id", type=int)
    un.add_argument("--unassign-project", action="store_true")
    un.add_argument("--tags")
    un.add_argument("--pin", action="store_true")
    un.add_argument("--unpin", action="store_true")
    un.add_argument("--archive", action="store_true")
    un.add_argument("--unarchive", action="store_true")
    un.add_argument("--color")

    asn = sub.add_parser("assign-note")
    asn.add_argument("note_id", type=int)
    asn.add_argument("--project-id", type=int)
    asn.add_argument("--unassign", action="store_true")

    dn = sub.add_parser("delete-note")
    dn.add_argument("note_id", type=int)

    ln = sub.add_parser("link-note")
    ln.add_argument("note_id", type=int)
    ln.add_argument("task_id", type=int)

    uln = sub.add_parser("unlink-note")
    uln.add_argument("note_id", type=int)
    uln.add_argument("task_id", type=int)

    # Timeline
    tl = sub.add_parser("timeline")
    tl.add_argument("--week")

    ab = sub.add_parser("add-block")
    ab.add_argument("project_id", type=int)
    ab.add_argument("block_date")
    ab.add_argument("--start-time")
    ab.add_argument("--end-time")
    ab.add_argument("--title", default="")

    ub = sub.add_parser("update-block")
    ub.add_argument("block_id", type=int)
    ub.add_argument("--project-id", type=int)
    ub.add_argument("--date", dest="block_date")
    ub.add_argument("--start-time")
    ub.add_argument("--end-time")
    ub.add_argument("--clear-times", action="store_true")
    ub.add_argument("--title")

    db = sub.add_parser("delete-block")
    db.add_argument("block_id", type=int)

    # Calendar
    cal = sub.add_parser("calendar")
    cal.add_argument("--month")

    ae = sub.add_parser("add-event")
    ae.add_argument("title")
    ae.add_argument("event_date")
    ae.add_argument("--description", default="")
    ae.add_argument("--start-time")
    ae.add_argument("--end-time")

    ue = sub.add_parser("update-event")
    ue.add_argument("event_id", type=int)
    ue.add_argument("--title")
    ue.add_argument("--description")
    ue.add_argument("--date", dest="event_date")
    ue.add_argument("--start-time")
    ue.add_argument("--end-time")
    ue.add_argument("--clear-times", action="store_true")

    de = sub.add_parser("delete-event")
    de.add_argument("event_id", type=int)

    # Search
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
                "icon": args.icon,
                "priority": args.priority,
            },
        )
    elif args.cmd == "update-project":
        payload = {}
        if args.name is not None:
            payload["name"] = args.name
        if args.description is not None:
            payload["description"] = args.description
        if args.color is not None:
            payload["color"] = args.color
        if args.icon is not None:
            payload["icon"] = args.icon
        if args.priority is not None:
            payload["priority"] = args.priority
        if args.archive:
            payload["is_archived"] = True
        elif args.unarchive:
            payload["is_archived"] = False
        res = api_call("PATCH", f"/api/v1/projects/{args.project_id}", payload)
    elif args.cmd == "delete-project":
        res = api_call("DELETE", f"/api/v1/projects/{args.project_id}")
    elif args.cmd == "tasks":
        res = api_call(
            "GET",
            "/api/v1/tasks",
            params={"view": args.view, "project_id": args.project_id, "q": args.q},
        )
    elif args.cmd == "get-task":
        res = api_call("GET", f"/api/v1/tasks/{args.task_id}")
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
    elif args.cmd == "update-task":
        payload = {}
        if args.title is not None:
            payload["title"] = args.title
        if args.description is not None:
            payload["description_md"] = args.description
        if args.project_id is not None:
            payload["project_id"] = args.project_id
        if args.unassign_project:
            payload["unassign_project"] = True
        if args.priority is not None:
            payload["priority"] = args.priority
        if args.due_date is not None:
            payload["due_date"] = args.due_date
        if args.clear_due_date:
            payload["clear_due_date"] = True
        if args.due_time is not None:
            payload["due_time"] = args.due_time
        if args.clear_due_time:
            payload["clear_due_time"] = True
        if args.tags is not None:
            payload["tags"] = [t.strip() for t in args.tags.split(",") if t.strip()]
        res = api_call("PATCH", f"/api/v1/tasks/{args.task_id}", payload)
    elif args.cmd == "delete-task":
        res = api_call("DELETE", f"/api/v1/tasks/{args.task_id}")
    elif args.cmd == "toggle-task":
        res = api_call("POST", f"/api/v1/tasks/{args.task_id}/toggle")
    elif args.cmd == "add-subtask":
        res = api_call("POST", f"/api/v1/tasks/{args.task_id}/subtasks", {"title": args.title})
    elif args.cmd == "toggle-subtask":
        res = api_call("POST", f"/api/v1/subtasks/{args.subtask_id}/toggle")
    elif args.cmd == "delete-subtask":
        res = api_call("DELETE", f"/api/v1/subtasks/{args.subtask_id}")
    elif args.cmd == "notes":
        res = api_call(
            "GET",
            "/api/v1/notes",
            params={
                "project_id": args.project_id,
                "unassigned": "true" if args.unassigned else None,
                "archived": "true" if args.archived else None,
                "q": args.q,
            },
        )
    elif args.cmd == "get-note":
        res = api_call("GET", f"/api/v1/notes/{args.note_id}")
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
    elif args.cmd == "update-note":
        payload = {}
        if args.title is not None:
            payload["title"] = args.title
        if args.content is not None:
            payload["content_md"] = args.content
        if args.project_id is not None:
            payload["project_id"] = args.project_id
        if args.unassign_project:
            payload["unassign_project"] = True
        if args.tags is not None:
            payload["tags"] = [t.strip() for t in args.tags.split(",") if t.strip()]
        if args.pin:
            payload["is_pinned"] = True
        elif args.unpin:
            payload["is_pinned"] = False
        if args.archive:
            payload["is_archived"] = True
        elif args.unarchive:
            payload["is_archived"] = False
        if args.color is not None:
            payload["color"] = args.color
        res = api_call("PATCH", f"/api/v1/notes/{args.note_id}", payload)
    elif args.cmd == "assign-note":
        res = api_call(
            "PATCH",
            f"/api/v1/notes/{args.note_id}",
            {"project_id": args.project_id, "unassign_project": args.unassign},
        )
    elif args.cmd == "delete-note":
        res = api_call("DELETE", f"/api/v1/notes/{args.note_id}")
    elif args.cmd == "link-note":
        res = api_call("POST", f"/api/v1/notes/{args.note_id}/links", {"task_id": args.task_id})
    elif args.cmd == "unlink-note":
        res = api_call("DELETE", f"/api/v1/notes/{args.note_id}/links/{args.task_id}")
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
    elif args.cmd == "update-block":
        payload = {}
        if args.project_id is not None:
            payload["project_id"] = args.project_id
        if args.block_date is not None:
            payload["block_date"] = args.block_date
        if args.start_time is not None:
            payload["start_time"] = args.start_time
        if args.end_time is not None:
            payload["end_time"] = args.end_time
        if args.clear_times:
            payload["clear_times"] = True
        if args.title is not None:
            payload["title"] = args.title
        res = api_call("PATCH", f"/api/v1/timeline/blocks/{args.block_id}", payload)
    elif args.cmd == "delete-block":
        res = api_call("DELETE", f"/api/v1/timeline/blocks/{args.block_id}")
    elif args.cmd == "calendar":
        res = api_call("GET", "/api/v1/calendar", params={"month": args.month})
    elif args.cmd == "add-event":
        res = api_call(
            "POST",
            "/api/v1/calendar/events",
            {
                "title": args.title,
                "description": args.description,
                "event_date": args.event_date,
                "start_time": args.start_time,
                "end_time": args.end_time,
            },
        )
    elif args.cmd == "update-event":
        payload = {}
        if args.title is not None:
            payload["title"] = args.title
        if args.description is not None:
            payload["description"] = args.description
        if args.event_date is not None:
            payload["event_date"] = args.event_date
        if args.start_time is not None:
            payload["start_time"] = args.start_time
        if args.end_time is not None:
            payload["end_time"] = args.end_time
        if args.clear_times:
            payload["clear_times"] = True
        res = api_call("PATCH", f"/api/v1/calendar/events/{args.event_id}", payload)
    elif args.cmd == "delete-event":
        res = api_call("DELETE", f"/api/v1/calendar/events/{args.event_id}")
    elif args.cmd == "search":
        res = api_call("GET", "/api/v1/search", params={"q": args.query})
    else:
        sys.exit(2)

    print(json.dumps(res, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
