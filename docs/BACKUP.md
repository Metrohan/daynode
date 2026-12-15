# Backup, Restoration & Data Portability

## 1. Online SQLite Backup (WAL-Safe)

Never copy an active WAL-mode `.db` file directly with `cp` while Daynode is running. Daynode uses SQLite's built-in `VACUUM INTO` to produce a consistent, compacted, single-file snapshot without stopping the service.

- **Web UI:** Settings → **Download SQLite Backup (.db)** (`GET /settings/backup/sqlite`).
- **Automated script (`scripts/backup.sh`):** runs `VACUUM INTO`, verifies `PRAGMA integrity_check`, writes a `.sha256` checksum, enforces `0600` permissions, and prunes backups older than 14 days (configurable):
  ```bash
  bash scripts/backup.sh /var/lib/daynode/daynode.db /var/backups/daynode 14
  ```
  Example daily cron entry (`03:15` UTC):
  ```cron
  15 3 * * * /path/to/daynode/scripts/backup.sh /var/lib/daynode/daynode.db /var/backups/daynode 14 >> /var/log/daynode-backup.log 2>&1
  ```

## 2. Restoring a SQLite Backup

1. Stop Daynode:
   ```bash
   sudo systemctl stop daynode   # or: docker compose down
   ```
2. Run the automated restore script (verifies `.sha256` if present + `PRAGMA integrity_check`, moves the existing DB aside as `*.bak-<timestamp>`, clears `-wal`/`-shm`, and swaps the file in place):
   ```bash
   bash scripts/restore.sh /var/backups/daynode/daynode-20261215T031500Z.db /var/lib/daynode/daynode.db
   sudo chown daynode:daynode /var/lib/daynode/daynode.db
   ```
3. Start Daynode and verify `GET /healthz`.

## 3. Portable Exports & Workspace Import

Available from **Settings → Backup & Data Export**:

- **Full Workspace JSON (`daynode-workspace.json`):** Versioned export (`version: 1`) containing projects, tasks, subtasks, notes, tags, and task-note links. Can be restored live via **Settings → Import Workspace JSON** without restarting Daynode.
- **Tasks JSON (`daynode-tasks.json`) & CSV (`daynode-tasks.csv`):** Standard tabular/JSON exports.
- **Notes Markdown:** Individual note export (`GET /notes/{id}/export`) with YAML frontmatter, or combined archive (`daynode-notes.md`).

## 4. Vikunja Importer (Planned Post-MVP)

Per requirements, a Vikunja importer will be implemented after inspecting an actual export archive from the user's Vikunja instance to avoid format assumptions.
