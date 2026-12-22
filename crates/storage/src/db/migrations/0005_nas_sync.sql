-- Schema v5: NAS state of each game's saves.

CREATE TABLE nas_sync (
    game_id      TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    state        TEXT NOT NULL,             -- synced, pending, failed, conflict
    synced_at    INTEGER,                   -- last time every version was on the NAS, Unix ms
    acknowledged TEXT NOT NULL DEFAULT '',  -- newest NAS archive the user chose to ignore
    detail       TEXT NOT NULL DEFAULT ''   -- error detail or newest foreign archive
) STRICT;
