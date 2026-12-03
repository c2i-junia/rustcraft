-- The seasons of the official network (`network::seasons`): the experience each account earned in
-- each season, which climbs the season's free track. Its tiers, their shards and their cosmetics
-- follow from it; nothing else is stored.
CREATE TABLE network_seasons (
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    season     integer NOT NULL CHECK (season >= 1),
    xp         bigint NOT NULL DEFAULT 0 CHECK (xp >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, season)
);
