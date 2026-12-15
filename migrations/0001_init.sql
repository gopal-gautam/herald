CREATE TABLE users (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL UNIQUE,
    pass_hash   TEXT    NOT NULL,
    admin       BOOLEAN NOT NULL DEFAULT 0,
    created_at  TEXT    NOT NULL
);

CREATE TABLE applications (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id           INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash        TEXT    NOT NULL UNIQUE,
    name              TEXT    NOT NULL,
    description       TEXT    NOT NULL DEFAULT '',
    default_priority  INTEGER NOT NULL DEFAULT 5,
    created_at        TEXT    NOT NULL,
    last_used         TEXT
);
CREATE INDEX idx_applications_user ON applications(user_id);

CREATE TABLE clients (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash  TEXT    NOT NULL UNIQUE,
    name        TEXT    NOT NULL,
    created_at  TEXT    NOT NULL,
    last_used   TEXT
);
CREATE INDEX idx_clients_user ON clients(user_id);

CREATE TABLE messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    app_id      INTEGER NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    title       TEXT    NOT NULL,
    message     TEXT    NOT NULL,
    priority    INTEGER NOT NULL,
    extras      TEXT,
    created_at  TEXT    NOT NULL
);
CREATE INDEX idx_messages_app ON messages(app_id, id);
CREATE INDEX idx_messages_created ON messages(created_at);
