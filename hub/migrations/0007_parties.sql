-- The groups of the official network: friends who play together. A group lives in the hub, so
-- that it outlives the moves of its members from a server of the network to another.
CREATE TABLE network_parties (
    id         uuid PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- An account is in one group at most. The leader is the one marked; the oldest member leads
-- after it.
CREATE TABLE network_party_members (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    party_id   uuid NOT NULL REFERENCES network_parties (id) ON DELETE CASCADE,
    leader     boolean NOT NULL DEFAULT false,
    joined_at  timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX network_party_members_party_idx ON network_party_members (party_id);
CREATE UNIQUE INDEX network_party_members_leader_idx ON network_party_members (party_id) WHERE leader;

-- An invite waits for its answer until it expires.
CREATE TABLE network_party_invites (
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    inviter_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (account_id, inviter_id)
);

-- Where each player of the network was last seen, as its servers tell every few seconds: the
-- realm it is connected to, none once it left it.
CREATE TABLE network_presence (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    realm_id   uuid REFERENCES realms (id) ON DELETE SET NULL,
    seen_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_presence_realm_idx ON network_presence (realm_id);

-- What the members of a group must be told, each once, by the server they are on.
CREATE TABLE network_party_notices (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    notice     jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_party_notices_account_idx ON network_party_notices (account_id, id);

-- The members a leader took into an instance, with the place the hub gave each: their server
-- sends them there once (`delivered`), and the place stays counted in the instance until they
-- arrive or it expires.
CREATE TABLE network_party_moves (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    realm_id   uuid NOT NULL REFERENCES realms (id) ON DELETE CASCADE,
    address    jsonb NOT NULL,
    delivered  boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_party_moves_realm_idx ON network_party_moves (realm_id);
