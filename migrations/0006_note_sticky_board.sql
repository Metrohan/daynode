-- Add persistent ordering (position) and pastel Post-it color to notes.

ALTER TABLE notes
ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

ALTER TABLE notes
ADD COLUMN color TEXT NOT NULL DEFAULT 'yellow';

CREATE INDEX idx_notes_position
ON notes(user_id, is_archived, is_pinned DESC, position ASC, updated_at DESC);
