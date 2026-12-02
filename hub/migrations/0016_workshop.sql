-- The Workshop of the official network (`network::workshop`): the cosmetics an account bought
-- with its shards, and what it wears, one of each kind. Those earned by a level or a trophy are
-- not stored: they follow from the experience and the trophies.
CREATE TABLE network_cosmetics (
    account_id  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    cosmetic    text NOT NULL CHECK (cosmetic ~ '^[a-z][a-z0-9_]{0,31}$'),
    price       integer NOT NULL CHECK (price >= 0),
    acquired_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, cosmetic)
);

CREATE TABLE network_equipped (
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    kind       text NOT NULL CHECK (kind IN ('trail', 'aura', 'feather', 'title')),
    cosmetic   text NOT NULL CHECK (cosmetic ~ '^[a-z][a-z0-9_]{0,31}$'),
    PRIMARY KEY (account_id, kind)
);
