-- How long the players of the network waited for their round: when the queue places a player in
-- a game instance that waits for players, its time is added to `realms.queued_at`; when the
-- instance's server says its round plays, each time becomes a row of `network_waits` (its game,
-- the seconds waited, when the round began), without an account, and the instance's list is
-- emptied. Kept 30 days, for the average wait of each game on the Official server page.
ALTER TABLE realms ADD COLUMN queued_at timestamptz[] NOT NULL DEFAULT '{}';

CREATE TABLE network_waits (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    game      text NOT NULL,
    wait_secs integer NOT NULL CHECK (wait_secs >= 0),
    at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_waits_at_idx ON network_waits (at);
