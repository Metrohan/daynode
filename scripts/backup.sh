#!/usr/bin/env bash
# WAL-safe online SQLite backup for Daynode using VACUUM INTO + integrity_check + retention.
set -euo pipefail

DB_PATH="${DAYNODE_DB_PATH:-/var/lib/daynode/daynode.db}"
BACKUP_DIR="${DAYNODE_BACKUP_DIR:-/var/backups/daynode}"
KEEP_DAYS="${DAYNODE_BACKUP_KEEP_DAYS:-14}"

usage() {
    cat <<EOF
Usage: $(basename "$0") [DB_PATH] [BACKUP_DIR] [KEEP_DAYS]

Creates a consistent, WAL-safe online backup of Daynode's SQLite database
using VACUUM INTO, verifies it with PRAGMA integrity_check, writes a SHA-256
checksum, and prunes backups older than KEEP_DAYS.

Environment variables (overridden by positional arguments):
  DAYNODE_DB_PATH           Source SQLite file (default: /var/lib/daynode/daynode.db)
  DAYNODE_BACKUP_DIR        Output directory   (default: /var/backups/daynode)
  DAYNODE_BACKUP_KEEP_DAYS  Retention in days  (default: 14, 0 disables pruning)
EOF
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

DB_PATH="${1:-$DB_PATH}"
BACKUP_DIR="${2:-$BACKUP_DIR}"
KEEP_DAYS="${3:-$KEEP_DAYS}"

command -v sqlite3 >/dev/null 2>&1 || { echo "error: sqlite3 is required" >&2; exit 1; }
[[ -f "$DB_PATH" ]] || { echo "error: database not found: $DB_PATH" >&2; exit 1; }

mkdir -p "$BACKUP_DIR"
chmod 700 "$BACKUP_DIR"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_FILE="${BACKUP_DIR}/daynode-${STAMP}.db"
TMP_FILE="${OUT_FILE}.tmp"

cleanup() {
    rm -f "$TMP_FILE"
}
trap cleanup EXIT

sqlite3 "$DB_PATH" "VACUUM INTO '${TMP_FILE}';"

INTEGRITY="$(sqlite3 "$TMP_FILE" "PRAGMA integrity_check;")"
if [[ "$INTEGRITY" != "ok" ]]; then
    echo "error: backup failed integrity check: $INTEGRITY" >&2
    exit 1
fi

chmod 600 "$TMP_FILE"
mv "$TMP_FILE" "$OUT_FILE"

if command -v sha256sum >/dev/null 2>&1; then
    (cd "$BACKUP_DIR" && sha256sum "$(basename "$OUT_FILE")" > "$(basename "$OUT_FILE").sha256")
    chmod 600 "${OUT_FILE}.sha256"
fi

if [[ "$KEEP_DAYS" =~ ^[0-9]+$ ]] && (( KEEP_DAYS > 0 )); then
    find "$BACKUP_DIR" -maxdepth 1 -type f \( -name 'daynode-*.db' -o -name 'daynode-*.db.sha256' \) \
        -mtime +"$KEEP_DAYS" -delete
fi

echo "ok: backup created at $OUT_FILE ($(du -h "$OUT_FILE" | cut -f1))"
