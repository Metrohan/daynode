#!/usr/bin/env bash
# Safe SQLite restore for Daynode with integrity_check, checksum check, and pre-restore backup.
set -euo pipefail

usage() {
    cat <<EOF
Usage: $(basename "$0") <BACKUP_FILE> [TARGET_DB_PATH]

Verifies a Daynode SQLite backup (SHA-256 if present + PRAGMA integrity_check),
moves any existing database aside as *.bak-<timestamp>, removes stale WAL/SHM
files, and installs the verified backup atomically.

IMPORTANT: Stop the Daynode service (systemctl stop daynode / docker compose down)
before running this script, then restart it and check GET /healthz.
EOF
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" || $# -lt 1 ]]; then
    usage
    [[ $# -lt 1 ]] && exit 1 || exit 0
fi

BACKUP_FILE="$1"
TARGET_DB="${2:-${DAYNODE_DB_PATH:-/var/lib/daynode/daynode.db}}"

command -v sqlite3 >/dev/null 2>&1 || { echo "error: sqlite3 is required" >&2; exit 1; }
[[ -f "$BACKUP_FILE" ]] || { echo "error: backup file not found: $BACKUP_FILE" >&2; exit 1; }

if [[ -f "${BACKUP_FILE}.sha256" ]] && command -v sha256sum >/dev/null 2>&1; then
    echo "Verifying SHA-256 checksum..."
    (cd "$(dirname "$BACKUP_FILE")" && sha256sum -c "$(basename "$BACKUP_FILE").sha256")
fi

INTEGRITY="$(sqlite3 "$BACKUP_FILE" "PRAGMA integrity_check;")"
if [[ "$INTEGRITY" != "ok" ]]; then
    echo "error: backup failed PRAGMA integrity_check: $INTEGRITY" >&2
    exit 1
fi

TARGET_DIR="$(dirname "$TARGET_DB")"
mkdir -p "$TARGET_DIR"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
if [[ -f "$TARGET_DB" ]]; then
    PRE_BAK="${TARGET_DB}.bak-${STAMP}"
    mv "$TARGET_DB" "$PRE_BAK"
    echo "Existing DB moved aside to: $PRE_BAK"
fi

rm -f "${TARGET_DB}-wal" "${TARGET_DB}-shm"

TMP_TARGET="${TARGET_DB}.restoring-${STAMP}"
cp "$BACKUP_FILE" "$TMP_TARGET"
chmod 600 "$TMP_TARGET"
mv "$TMP_TARGET" "$TARGET_DB"

echo "ok: restored $BACKUP_FILE -> $TARGET_DB"
echo "Next: adjust ownership if needed (e.g. chown daynode:daynode '$TARGET_DB'), restart Daynode, and verify /healthz."
