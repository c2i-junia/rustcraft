-- The Game Night of a group: five games drawn for its size, voted one after the other, and a
-- finale between the first two. Its state is the hub's (`network::nights::Night`), as JSON; the
-- instance it plays in, and when its stage began, are columns, which the hub looks up and the
-- tests move back in time.
CREATE TABLE network_nights (
    party_id   uuid PRIMARY KEY REFERENCES network_parties (id) ON DELETE CASCADE,
    state      jsonb NOT NULL,
    realm_id   uuid REFERENCES realms (id) ON DELETE SET NULL,
    stage_at   timestamptz NOT NULL DEFAULT now(),
    started_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_nights_realm_idx ON network_nights (realm_id);

-- The crown of the winner of a Game Night, worn for a week: a glyph before its name.
CREATE TABLE network_crowns (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    won_at     timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);
