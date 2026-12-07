-- Friends: two accounts that both agreed, one sending a request and the other accepting it
-- (`src/friends/`). Every row goes with the accounts it names; a deleted account's rows are
-- removed as it is deleted, and the reads keep the active accounts only.

-- A pair of friends, once: the lower id first.
CREATE TABLE friendships (
    account_a  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    account_b  uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (account_a, account_b),
    CHECK (account_a < account_b)
);
CREATE INDEX friendships_b_idx ON friendships (account_b);

-- A request to be friends waiting for its answer.
CREATE TABLE friend_requests (
    from_id    uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    to_id      uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (from_id, to_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX friend_requests_to_idx ON friend_requests (to_id);

-- A player one does not want to hear of: no request of theirs arrives, and they are no friend.
CREATE TABLE friend_blocks (
    blocker_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    blocked_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (blocker_id, blocked_id),
    CHECK (blocker_id <> blocked_id)
);
CREATE INDEX friend_blocks_blocked_idx ON friend_blocks (blocked_id);

-- An invite to play: `from_id` asks its friend `to_id` to join it, until it expires. A new one
-- replaces the one before. Sent from a hosted world, it names it: only there does the invite of
-- its owner make the friend a member.
CREATE TABLE friend_invites (
    from_id    uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    to_id      uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    realm_id   uuid REFERENCES realms (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (from_id, to_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX friend_invites_to_idx ON friend_invites (to_id);
-- for the hourly purge of the expired ones
CREATE INDEX friend_invites_expires_idx ON friend_invites (expires_at);

-- What an account lets the others do; an account without a row has the defaults.
CREATE TABLE friend_settings (
    account_id      uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    accept_requests boolean NOT NULL DEFAULT true,
    appear_offline  boolean NOT NULL DEFAULT false
);

-- Where the game last said its player was (`POST /v1/friends/sync`), for the places the hub
-- cannot see itself: the menus, a solo world, a server of its own.
CREATE TABLE friend_activity (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    activity   text NOT NULL CHECK (activity IN ('menus', 'solo', 'elsewhere')),
    seen_at    timestamptz NOT NULL DEFAULT now()
);
