-- The moderation of the official network: the accounts whose chat its servers refuse, and what
-- players report of each other from a server of the network.
CREATE TABLE network_mutes (
    account_id uuid PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    reason     text CHECK (char_length(reason) <= 200),
    -- The actor of the audit log who muted it: `admin:<username>`.
    muted_by   text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE network_reports (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    reporter_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    reported_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- The realm of the network whose server sent it.
    realm_id    uuid REFERENCES realms (id) ON DELETE SET NULL,
    reason      text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 200),
    created_at  timestamptz NOT NULL DEFAULT now(),
    -- Set when an admin dealt with it, by that admin (`admin:<username>`).
    resolved_at timestamptz,
    resolved_by text
);
CREATE INDEX network_reports_open_idx ON network_reports (created_at) WHERE resolved_at IS NULL;
CREATE INDEX network_reports_reporter_idx ON network_reports (reporter_id, created_at);
