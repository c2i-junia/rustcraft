-- Each start of a realm (`crate::realms::runs`), hosted or of the official network: one row from
-- the slot taken to the container gone, written by the start and the monitor. `ended_at` is NULL
-- while it runs. `outcome` says how it ended: `stopped` (by a member, an admin or the server
-- itself), `idle` (no player for the idle timeout), `failed` (with `reason`), `archived`.
-- `played_secs` adds the time between two checks of the monitor that found players. Kept 90
-- days after their end.
CREATE TABLE realm_runs (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    realm_id     uuid NOT NULL REFERENCES realms (id) ON DELETE CASCADE,
    started_at   timestamptz NOT NULL,
    -- who asked for it: a member, or an admin; none for the hub (the official network)
    started_by   uuid REFERENCES accounts (id) ON DELETE SET NULL,
    -- when it first answered on its status port
    running_at   timestamptz,
    ended_at     timestamptz,
    outcome      text CHECK (outcome IN ('stopped', 'idle', 'failed', 'archived')),
    reason       text,
    peak_players integer NOT NULL DEFAULT 0 CHECK (peak_players >= 0),
    played_secs  integer NOT NULL DEFAULT 0 CHECK (played_secs >= 0),
    -- the last check of the monitor, from which the next adds its time
    checked_at   timestamptz,
    CHECK (ended_at IS NULL OR ended_at >= started_at),
    CHECK ((ended_at IS NULL) = (outcome IS NULL))
);
-- one open run per realm
CREATE UNIQUE INDEX realm_runs_open_idx ON realm_runs (realm_id) WHERE ended_at IS NULL;
CREATE INDEX realm_runs_realm_idx ON realm_runs (realm_id, started_at);
CREATE INDEX realm_runs_ended_idx ON realm_runs (ended_at);

-- Who is connected to a hosted world, as its server tells every 30 s and when it changes
-- (`PUT /v1/realms/<id>/players`), and when it last told: a list older than 90 s is not
-- believed. The `PROTOCOL_ID` its server answered on its status port, at its last check.
ALTER TABLE realms
    ADD COLUMN connected    uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN connected_at timestamptz,
    ADD COLUMN protocol     bigint;
