-- The announcements of the network's admins (`network::announcements`): a short text the servers
-- of the network tell their players in the chat from `starts_at` until `ends_at` (none: until an
-- admin stops it). Stopping one ends it now. They are kept, for the web admin's list.
CREATE TABLE network_announcements (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    text       text NOT NULL CHECK (char_length(text) BETWEEN 1 AND 200),
    starts_at  timestamptz NOT NULL DEFAULT now(),
    ends_at    timestamptz CHECK (ends_at IS NULL OR ends_at >= starts_at),
    -- The actors of the audit log who made it and who stopped it: `admin:<username>`.
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    stopped_by text
);
CREATE INDEX network_announcements_starts_idx ON network_announcements (starts_at);
