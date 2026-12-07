-- Add priority ordering to projects (3 = Focus, 2 = High, 1 = Normal, 0 = Low).

ALTER TABLE projects
ADD COLUMN priority INTEGER NOT NULL DEFAULT 1 CHECK (priority BETWEEN 0 AND 3);

CREATE INDEX idx_projects_priority
ON projects(user_id, is_archived, priority DESC, position ASC);
