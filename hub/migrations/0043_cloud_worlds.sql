-- The worlds an account keeps on the hub (`hub/src/cloud`): one row per world, its archive in
-- `--cloud-dir`, with the archive it replaced last kept as a backup. `revision` counts the
-- uploads of the world: a game sends the one it last synced, and the hub refuses an upload made
-- over another one (a conflict) instead of replacing it.
CREATE TABLE cloud_worlds (
    account_id      uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    world_id        uuid NOT NULL,
    name            text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    size            bigint NOT NULL CHECK (size > 0),
    fingerprint     text NOT NULL CHECK (fingerprint ~ '^[0-9a-f]{64}$'),
    revision        bigint NOT NULL CHECK (revision > 0),
    game_version    text,
    device          text,
    uploaded_at     timestamptz NOT NULL DEFAULT now(),
    -- the archive before the last upload, when there was one
    backup_size     bigint CHECK (backup_size > 0),
    backup_revision bigint,
    backup_at       timestamptz,
    PRIMARY KEY (account_id, world_id)
);

-- `account_web`: the cookie of the account pages of the site (`hub/src/cloud/web.rs`).
ALTER TABLE sessions DROP CONSTRAINT sessions_kind_check;
ALTER TABLE sessions ADD CONSTRAINT sessions_kind_check
    CHECK (kind IN ('game', 'admin_web', 'account_web'));
