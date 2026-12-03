-- The Players page of the web admin: moderators, mutes for a time, warnings, and the chat a
-- server of the network joins to a report.

-- A moderator logs in to the web admin, reads the Pulse and the players, and sanctions them.
ALTER TABLE account_roles DROP CONSTRAINT account_roles_role_check;
ALTER TABLE account_roles ADD CONSTRAINT account_roles_role_check
    CHECK (role IN ('admin', 'host', 'moderator'));

-- None: muted until unmuted. Past it, the mute counts no more, and a new one replaces it.
ALTER TABLE network_mutes ADD COLUMN expires_at timestamptz;

-- The last lines of the chat of the server that sent the report, as it sent them:
-- `[{"author", "text", "at_ms"}]`, 20 at most.
ALTER TABLE network_reports ADD COLUMN chat jsonb;
CREATE INDEX network_reports_reported_idx ON network_reports (reported_id, created_at);

-- A warning an admin or a moderator gave a player. `delivered_at`: when a server of the network
-- showed it to the player (none until then).
CREATE TABLE network_warnings (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id   uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    reason       text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 200),
    -- The actor of the audit log who gave it: `admin:<username>` or `moderator:<username>`.
    warned_by    text NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    delivered_at timestamptz
);
CREATE INDEX network_warnings_account_idx ON network_warnings (account_id, id);
CREATE INDEX network_warnings_undelivered_idx ON network_warnings (account_id)
    WHERE delivered_at IS NULL;
