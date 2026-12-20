-- Schema v1. Times are Unix milliseconds. Child rows are removed with their game.

CREATE TABLE sources (
    id           TEXT PRIMARY KEY,          -- source id: steam, heroic, emulator...
    last_scan_at INTEGER                    -- end of the last successful scan
) STRICT;

CREATE TABLE games (
    id          TEXT PRIMARY KEY,           -- GameId: <source>:<external_id>
    source_id   TEXT NOT NULL REFERENCES sources(id),
    external_id TEXT NOT NULL,
    title       TEXT NOT NULL,
    sort_title  TEXT NOT NULL,              -- lowercased title, for sorting
    installed   INTEGER NOT NULL,
    install_dir TEXT,
    added_at    INTEGER NOT NULL DEFAULT (unixepoch('subsec') * 1000),
    UNIQUE (source_id, external_id)
) STRICT;
CREATE INDEX games_sort_title ON games (sort_title);
CREATE INDEX games_source ON games (source_id, sort_title);
CREATE INDEX games_added ON games (added_at);

CREATE TABLE game_attributes (
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    key     TEXT NOT NULL,
    value   TEXT NOT NULL,
    PRIMARY KEY (game_id, key)
) STRICT, WITHOUT ROWID;

CREATE TABLE labels (
    id   INTEGER PRIMARY KEY,
    key  TEXT NOT NULL UNIQUE,              -- normalized name (lowercase, single spaces)
    name TEXT NOT NULL                      -- display name
) STRICT;

CREATE TABLE game_labels (
    game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    -- 'suppressed' = automatic label removed by the user, never re-added by rescans
    kind     TEXT NOT NULL CHECK (kind IN ('auto', 'manual', 'suppressed')),
    PRIMARY KEY (game_id, label_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_labels_label ON game_labels (label_id, game_id);

CREATE TABLE artworks (
    game_id       TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,            -- cover, hero, logo, icon
    user_override INTEGER NOT NULL,         -- 1 = chosen by the user, 0 = from a metadata source
    location      TEXT NOT NULL,            -- local path or URL
    PRIMARY KEY (game_id, kind, user_override)
) STRICT, WITHOUT ROWID;

CREATE TABLE play_sessions (
    id         INTEGER PRIMARY KEY,
    game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    ended_at   INTEGER,                     -- NULL while the game runs
    UNIQUE (game_id, started_at)
) STRICT;
CREATE INDEX play_sessions_started ON play_sessions (started_at);

CREATE TABLE save_locations (
    game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    path     TEXT NOT NULL,
    origin   TEXT NOT NULL,                 -- manual (others may be cached later)
    PRIMARY KEY (game_id, origin, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
