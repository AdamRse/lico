-- Schema v2: smart filters of the console (user-defined, ordered).

CREATE TABLE smart_filters (
    position INTEGER PRIMARY KEY,           -- display order, from 0
    name     TEXT NOT NULL,
    include  TEXT NOT NULL,                 -- tags the game must have, one per line
    exclude  TEXT NOT NULL,                 -- tags the game must not have, one per line
    sort     TEXT                           -- sort order applied when picked, NULL = keep
) STRICT;
