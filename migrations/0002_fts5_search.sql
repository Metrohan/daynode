-- External-content FTS5 virtual tables and sync triggers for tasks and notes.

CREATE VIRTUAL TABLE tasks_fts USING fts5(
    title,
    description_md,
    content='tasks',
    content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER tasks_ai AFTER INSERT ON tasks BEGIN
    INSERT INTO tasks_fts(rowid, title, description_md)
    VALUES (new.id, new.title, new.description_md);
END;

CREATE TRIGGER tasks_ad AFTER DELETE ON tasks BEGIN
    INSERT INTO tasks_fts(tasks_fts, rowid, title, description_md)
    VALUES ('delete', old.id, old.title, old.description_md);
END;

CREATE TRIGGER tasks_au AFTER UPDATE OF title, description_md ON tasks BEGIN
    INSERT INTO tasks_fts(tasks_fts, rowid, title, description_md)
    VALUES ('delete', old.id, old.title, old.description_md);
    INSERT INTO tasks_fts(rowid, title, description_md)
    VALUES (new.id, new.title, new.description_md);
END;

CREATE VIRTUAL TABLE notes_fts USING fts5(
    title,
    content_md,
    content='notes',
    content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER notes_ai AFTER INSERT ON notes BEGIN
    INSERT INTO notes_fts(rowid, title, content_md)
    VALUES (new.id, new.title, new.content_md);
END;

CREATE TRIGGER notes_ad AFTER DELETE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, content_md)
    VALUES ('delete', old.id, old.title, old.content_md);
END;

CREATE TRIGGER notes_au AFTER UPDATE OF title, content_md ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, content_md)
    VALUES ('delete', old.id, old.title, old.content_md);
    INSERT INTO notes_fts(rowid, title, content_md)
    VALUES (new.id, new.title, new.content_md);
END;
