-- The progression of the players of the official network (`network::progression`): the
-- experience that makes their Braise level, the Game Nights they finished and won, what each
-- round counted of them (`stats`, which the trophies and the challenges read), the trophies they
-- unlocked, and the challenges they completed: three a day each, one a week with each member of
-- their group.
ALTER TABLE network_profiles
    ADD COLUMN xp            bigint NOT NULL DEFAULT 0 CHECK (xp >= 0),
    ADD COLUMN nights_played integer NOT NULL DEFAULT 0 CHECK (nights_played >= 0),
    ADD COLUMN nights_won    integer NOT NULL DEFAULT 0 CHECK (nights_won >= 0);

ALTER TABLE network_results
    ADD COLUMN xp    integer NOT NULL DEFAULT 0 CHECK (xp >= 0),
    ADD COLUMN stats jsonb NOT NULL DEFAULT '{}';
-- the challenges read the rounds of an account of the day or of the week
CREATE INDEX network_results_account_time_idx ON network_results (account_id, reported_at);

CREATE TABLE network_trophies (
    account_id  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    trophy      text NOT NULL CHECK (trophy ~ '^[a-z][a-z0-9_]{0,63}$'),
    unlocked_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, trophy)
);

-- A challenge of the day completed, on the day (UTC) it was drawn for.
CREATE TABLE network_daily_done (
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    day        date NOT NULL,
    challenge  text NOT NULL,
    done_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, day, challenge)
);

-- The challenge of the week of two players completed, in the week (UTC, from its Monday) it was
-- drawn for: one row for each of them.
CREATE TABLE network_duo_done (
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    partner_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    week       date NOT NULL,
    challenge  text NOT NULL,
    done_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_id, partner_id, week)
);
