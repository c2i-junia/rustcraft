-- The feed of the network on the web admin's Pulse (`crate::feed`): what happened worth telling,
-- written where it happens (a new record in the Hall, the end of a Game Night, a new peak of
-- players of the day). Kept 30 days.
CREATE TABLE admin_feed (
    id   bigserial PRIMARY KEY,
    at   timestamptz NOT NULL DEFAULT now(),
    -- `record`, `night` or `peak`
    kind text NOT NULL,
    -- an English sentence, as the admin shows it
    text text NOT NULL,
    data jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX admin_feed_at_idx ON admin_feed (at);

-- The most players online on the official network each day of UTC (lobbies and games), with the
-- line of the feed that tells it, which a higher peak the same day rewrites.
CREATE TABLE network_peaks (
    day     date PRIMARY KEY,
    players integer NOT NULL,
    at      timestamptz NOT NULL DEFAULT now(),
    feed_id bigint REFERENCES admin_feed (id) ON DELETE SET NULL
);
