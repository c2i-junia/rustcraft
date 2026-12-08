-- A friend request to a habitant of the official network (`src/habitants.rs`): kept and shown
-- as one to a player that never answers, so that nothing tells a habitant from a player. It
-- names the persona, never an account; no friendship ever comes of it.
CREATE TABLE habitant_friend_requests (
    from_id    uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    persona    integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (from_id, persona)
);
