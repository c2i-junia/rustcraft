-- The ghosts of the races: the best run of each account on each course of a game, with the way
-- it ran (`data`, as the game server encoded it), which a game instance plays again to the
-- players of a later race. The record of a course is its run of the shortest time.
CREATE TABLE network_ghosts (
    game        text NOT NULL CHECK (game ~ '^[a-z][a-z0-9_-]{0,31}$'),
    course      text NOT NULL CHECK (course ~ '^[a-z0-9][a-z0-9._-]{0,63}$'),
    account_id  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    time_ms     bigint NOT NULL CHECK (time_ms >= 0),
    data        bytea NOT NULL CHECK (length(data) <= 131072),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (game, course, account_id)
);
CREATE INDEX network_ghosts_record_idx ON network_ghosts (game, course, time_ms);
