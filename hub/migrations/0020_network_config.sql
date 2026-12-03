-- The configuration of the official network, versioned (`network::versions`): its games, seasons
-- and forced whims, in TOML as `network.toml` writes them. The hub uses the last version; the
-- first one is made from `--network-config` (or the built-in example) when there is none. A
-- version is never changed: going back publishes a copy of an old one.
CREATE TABLE network_config_versions (
    version    integer PRIMARY KEY CHECK (version >= 1),
    content    text NOT NULL,
    -- `admin:<username>`, `admin-cli` or `hub` for the first version
    author     text NOT NULL,
    note       text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);

-- The one draft of the next version, which the web admin edits before it publishes it: always a
-- valid configuration, made from the version `base_version`.
CREATE TABLE network_config_draft (
    id           boolean PRIMARY KEY DEFAULT true CHECK (id),
    content      text NOT NULL,
    base_version integer NOT NULL,
    author       text NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now()
);

-- Settings of the hub that its admins change while it runs, by key: `network.idle_seconds` (how
-- long a lobby or a game of the network runs without a player) and
-- `network.ending_grace_seconds` (how long a game whose round ended waits for its last players).
-- A key that is not there has its default.
CREATE TABLE hub_settings (
    key        text PRIMARY KEY,
    value      jsonb NOT NULL,
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- How long a realm of the network had been without a player when the monitor stopped it, in
-- seconds: the web admin tells why the lobby sleeps. A new start clears it.
ALTER TABLE realms ADD COLUMN idle_stopped_after integer;
