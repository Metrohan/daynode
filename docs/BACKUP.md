# Backup, Restoration & Data Portability

## 1. Online SQLite Backup (WAL-Safe)

Never copy an active WAL-mode `.db` file directly with `cp` while Daynode is running. Daynode uses SQLite's built-in `VACUUM INTO` to produce a consistent, compacted, single-file snapshot without stopping the service.

- **Web UI:** Settings → **Download SQLite Backup (.db)** (`GET /settings/backup/sqlite`).
- **CLI / Cron on EVNODE (optional):**
  ```bash
  sqlite3 /var/lib/daynode/daynode.db "VACUUM INTO '/backups/daynode-$(date +%F).db';"
  ```

## 2. Restoring a SQLite Backup

1. Stop Daynode:
   ```bash
   sudo systemctl stop daynode   # or: docker compose down
   ```
2. Verify backup integrity before replacing:
   ```bash
   sqlite3 daynode-backup.db "PRAGMA integrity_check;"
   ```
3. Move existing DB + WAL/SHM files aside and put the backup in place:
   ```bash
   mv /var/lib/daynode/daynode.db /var/lib/daynode/daynode.db.bak
   rm -f /var/lib/daynode/daynode.db-wal /var/lib/daynode/daynode.db-shm
   cp daynode-backup.db /var/lib/daynode/daynode.db
   chown daynode:daynode /var/lib/daynode/daynode.db
   ```
4. Start Daynode and verify `GET /healthz`.

## 3. Portable Exports & Workspace Import

Available from **Settings → Backup & Data Export**:

- **Full Workspace JSON (`daynode-workspace.json`):** Versioned export (`version: 1`) containing projects, tasks, subtasks, notes, tags, and task-note links. Can be restored live via **Settings → Import Workspace JSON** without restarting Daynode.
- **Tasks JSON (`daynode-tasks.json`) & CSV (`daynode-tasks.csv`):** Standard tabular/JSON exports.
- **Notes Markdown:** Individual note export (`GET /notes/{id}/export`) with YAML frontmatter, or combined archive (`daynode-notes.md`).

## 4. Vikunja Importer (Planned Post-MVP)

Per requirements, a Vikunja importer will be implemented after inspecting an actual export archive from the user's Vikunja instance to avoid format assumptions.
