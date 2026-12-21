-- Schema v3: save rules matched from the Ludusavi manifest, per game.

CREATE TABLE manifest_saves (
    game_id  TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    version  TEXT NOT NULL,                 -- manifest version (ETag or date) used for the match
    rules    TEXT NOT NULL                  -- one SaveRule line each, empty = game not in manifest
) STRICT;
