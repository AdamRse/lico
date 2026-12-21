-- Schema v4: save versions (the archives are files in the versions folder).

CREATE TABLE save_versions (
    id          INTEGER PRIMARY KEY,
    game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL,           -- Unix milliseconds
    reason      TEXT NOT NULL,              -- before-game, after-game, before-restore, manual
    file        TEXT NOT NULL,              -- archive name in the game's versions folder
    size        INTEGER NOT NULL,           -- archive bytes
    fingerprint TEXT NOT NULL,              -- summary of the saved files (equal = unchanged)
    locations   TEXT NOT NULL               -- saved paths, one per line, in archive order
) STRICT;
CREATE INDEX save_versions_game ON save_versions (game_id, created_at);
