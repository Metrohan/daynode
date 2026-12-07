-- Weekly project timeline blocks, local/synced calendar events, and Google Calendar connections.

CREATE TABLE timeline_blocks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    block_date TEXT NOT NULL,
    start_time TEXT,
    end_time TEXT,
    title TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_timeline_user_date
ON timeline_blocks(user_id, block_date, start_time);

CREATE TABLE calendar_connections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN ('google_oauth', 'ics')),
    label TEXT NOT NULL DEFAULT 'Google Calendar',
    calendar_id TEXT NOT NULL DEFAULT 'primary',
    ics_url TEXT,
    access_token TEXT,
    refresh_token TEXT,
    token_expires_at TEXT,
    last_synced_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_cal_conn_user ON calendar_connections(user_id);

CREATE TABLE calendar_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    connection_id INTEGER REFERENCES calendar_connections(id) ON DELETE CASCADE,
    external_id TEXT,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    event_date TEXT NOT NULL,
    start_time TEXT,
    end_time TEXT,
    is_all_day INTEGER NOT NULL DEFAULT 0 CHECK (is_all_day IN (0, 1)),
    source TEXT NOT NULL DEFAULT 'local' CHECK (source IN ('local', 'google', 'ics')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_cal_events_user_date
ON calendar_events(user_id, event_date, start_time);

CREATE UNIQUE INDEX idx_cal_events_ext
ON calendar_events(user_id, connection_id, external_id)
WHERE external_id IS NOT NULL;
