-- What the players of the official network win: coins and wins by account, their record in
-- each game, and the rounds and their results, which the hub takes once per start of an instance.
CREATE TABLE network_profiles (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    coins      bigint NOT NULL DEFAULT 0 CHECK (coins >= 0),
    played     integer NOT NULL DEFAULT 0 CHECK (played >= 0),
    wins       integer NOT NULL DEFAULT 0 CHECK (wins >= 0),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE network_stats (
    account_id   uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    game         text NOT NULL CHECK (game ~ '^[a-z][a-z0-9_-]{0,31}$'),
    played       integer NOT NULL DEFAULT 0 CHECK (played >= 0),
    wins         integer NOT NULL DEFAULT 0 CHECK (wins >= 0),
    best_score   bigint,
    -- The shortest time of a finished round (the course).
    best_time_ms bigint CHECK (best_time_ms >= 0),
    PRIMARY KEY (account_id, game)
);

-- The rounds reported, one per start of a game instance: `run` is the SHA-256 of the realm
-- token of the start, which each start renews, so that a start reports its results once.
CREATE TABLE network_rounds (
    run         bytea PRIMARY KEY CHECK (length(run) = 32),
    realm_id    uuid NOT NULL REFERENCES realms (id),
    game        text NOT NULL,
    reported_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE network_results (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    run         bytea NOT NULL REFERENCES network_rounds (run),
    account_id  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    placement   integer NOT NULL CHECK (placement >= 1),
    won         boolean NOT NULL,
    score       bigint NOT NULL,
    time_ms     bigint CHECK (time_ms >= 0),
    coins       integer NOT NULL CHECK (coins >= 0),
    reported_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run, account_id)
);
CREATE INDEX network_results_account_idx ON network_results (account_id);

-- The routes of the network find the calling server by its token.
CREATE INDEX realms_token_idx ON realms (token_hash) WHERE token_hash IS NOT NULL;
