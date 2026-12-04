-- The web admin's Releases page (`deployments`, `admin_web::releases`).

-- The game of each game session, as the game tells it on each of its requests (`X-Rustcraft-Game`,
-- `sessions::GameVersion`): its PROTOCOL_ID, and the commit it was built from when it knows it.
-- None for a session of a game older than the header. An account's game is that of its game
-- session used last.
ALTER TABLE sessions
    ADD COLUMN game_protocol bigint CHECK (game_protocol > 0),
    ADD COLUMN game_commit   text CHECK (game_commit ~ '^[0-9a-f]{7,40}$');
CREATE INDEX sessions_game_used_idx ON sessions (account_id, last_used_at DESC) WHERE kind = 'game';

-- Each version of the hub that started here, written at its start: the protocol of a commit the
-- hub ran, for the deployments the updater did not tell it of (a rollback).
CREATE TABLE hub_versions (
    sha              text PRIMARY KEY CHECK (sha ~ '^[0-9a-f]{7,40}$'),
    protocol         bigint NOT NULL,
    first_started_at timestamptz NOT NULL DEFAULT now(),
    last_started_at  timestamptz NOT NULL DEFAULT now()
);

-- The updates and rollbacks of the hub, as the machine's updater told them in its status.json
-- (`update::UpdaterRecord`), by the id of the request. Who asked is the row of `audit_log`
-- (`hub_update_requested` or `hub_rollback_requested`) whose `details.id` is that id.
CREATE TABLE deployments (
    id            text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{16}$'),
    kind          text NOT NULL CHECK (kind IN ('update', 'rollback')),
    -- `reverted`: an update that failed once the new images ran, and went back by itself
    outcome       text NOT NULL CHECK (outcome IN ('in_progress', 'done', 'failed', 'reverted')),
    -- short commits, as the updater writes them
    from_sha      text,
    to_sha        text,
    from_protocol bigint,
    to_protocol   bigint,
    started_at    timestamptz,
    finished_at   timestamptz,
    -- the step that failed, and why
    failed_step   text,
    error         text,
    -- [{"step": "building", "started_at": 1764870000, "finished_at": 1764870580}, …]
    steps         jsonb NOT NULL DEFAULT '[]',
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX deployments_started_idx ON deployments (started_at DESC NULLS LAST);
CREATE INDEX audit_log_hub_request_idx ON audit_log ((details ->> 'id'))
    WHERE action IN ('hub_update_requested', 'hub_rollback_requested');
