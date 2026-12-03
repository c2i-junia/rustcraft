-- Performance telemetry (hub/README.md, "Performance telemetry"): what the games with "Send
-- performance data" on, and the servers of the hub, send each minute. The seconds are kept 30
-- days in daily partitions, which `telemetry::retention` makes ahead and drops; the minutes and
-- events 90 days; the snapshots 14 days (their files in HUB_TELEMETRY_DIR); `telemetry_daily`
-- forever. The nightly backup leaves the data of these tables out.

-- An installation of the game, anonymous: the hub keeps the SHA-256 of its key, and the account
-- last logged in when it sent.
CREATE TABLE telemetry_installations (
    id         uuid PRIMARY KEY,
    key_hash   bytea NOT NULL CHECK (length(key_hash) = 32),
    account_id uuid REFERENCES accounts (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen  timestamptz NOT NULL DEFAULT now()
);

-- A stay in a world. Its header comes with its first batch: until then, `unknown`.
CREATE TABLE telemetry_sessions (
    id              uuid PRIMARY KEY,
    installation_id uuid NOT NULL REFERENCES telemetry_installations (id) ON DELETE CASCADE,
    account_id      uuid REFERENCES accounts (id) ON DELETE SET NULL,
    kind            text NOT NULL DEFAULT 'unknown',
    realm_id        uuid,
    game            text,
    build_version   text NOT NULL DEFAULT 'unknown',
    build_commit    text NOT NULL DEFAULT 'unknown',
    build_dirty     boolean NOT NULL DEFAULT false,
    build_profile   text NOT NULL DEFAULT 'unknown',
    os              text NOT NULL DEFAULT 'unknown',
    cpu             text NOT NULL DEFAULT 'unknown',
    cores           integer NOT NULL DEFAULT 0,
    ram_mib         integer NOT NULL DEFAULT 0,
    gpu             text NOT NULL DEFAULT 'unknown',
    driver          text NOT NULL DEFAULT 'unknown',
    backend         text NOT NULL DEFAULT 'unknown',
    display         jsonb,
    settings        jsonb NOT NULL DEFAULT '{}',
    started_at      timestamptz NOT NULL,
    last_at         timestamptz NOT NULL,
    ended           boolean NOT NULL DEFAULT false,
    seconds         integer NOT NULL DEFAULT 0,
    hitches         integer NOT NULL DEFAULT 0,
    marks           integer NOT NULL DEFAULT 0
);
CREATE INDEX telemetry_sessions_installation_idx ON telemetry_sessions (installation_id);
CREATE INDEX telemetry_sessions_account_idx ON telemetry_sessions (account_id);
CREATE INDEX telemetry_sessions_started_idx ON telemetry_sessions (started_at);

-- The batches stored, so that one sent again is stored once.
CREATE TABLE telemetry_batches (
    session_id  uuid NOT NULL REFERENCES telemetry_sessions (id) ON DELETE CASCADE,
    seq         integer NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, seq)
);

-- A second of a game, at its end (`at` = the session's start + `t`).
CREATE TABLE telemetry_seconds (
    session_id        uuid NOT NULL REFERENCES telemetry_sessions (id) ON DELETE CASCADE,
    at                timestamptz NOT NULL,
    t                 real NOT NULL,
    frames            integer NOT NULL,
    frame_p50         real NOT NULL,
    frame_p95         real NOT NULL,
    frame_p99         real NOT NULL,
    frame_max         real NOT NULL,
    main_p50          real NOT NULL,
    main_p95          real NOT NULL,
    phases            real[] NOT NULL,
    outside           real[] NOT NULL,
    render            real,
    gpu               real,
    hitches           integer NOT NULL,
    chunks            integer NOT NULL,
    backlog           integer NOT NULL,
    entities          integer NOT NULL,
    visible_meshes    integer NOT NULL,
    visible_triangles bigint NOT NULL,
    rss_mib           real NOT NULL,
    cpu_busy          real NOT NULL,
    cpu_game          real NOT NULL,
    render_distance   integer NOT NULL,
    state             text NOT NULL,
    ui                text NOT NULL,
    position          real[],
    speed             real NOT NULL,
    flying            boolean NOT NULL,
    rtt_ms            real,
    loss              real,
    server            jsonb
) PARTITION BY RANGE (at);
CREATE INDEX telemetry_seconds_session_idx ON telemetry_seconds (session_id, at);

-- A minute of a game: the times of its systems, zones, passes, and the messages received.
CREATE TABLE telemetry_minutes (
    session_id uuid NOT NULL REFERENCES telemetry_sessions (id) ON DELETE CASCADE,
    at         timestamptz NOT NULL,
    systems    jsonb NOT NULL,
    zones      jsonb NOT NULL,
    passes     jsonb NOT NULL,
    messages   jsonb NOT NULL
);
CREATE INDEX telemetry_minutes_session_idx ON telemetry_minutes (session_id, at);
CREATE INDEX telemetry_minutes_at_idx ON telemetry_minutes (at);

-- The events of a game: `ms` is a hitch's frame, `culprit` its cause as `render`, `unknown`,
-- `zone:<name>` or `system:<name>`, and `detail` the event as sent.
CREATE TABLE telemetry_events (
    session_id uuid NOT NULL REFERENCES telemetry_sessions (id) ON DELETE CASCADE,
    at         timestamptz NOT NULL,
    kind       text NOT NULL,
    ms         real,
    culprit    text,
    detail     jsonb NOT NULL
);
CREATE INDEX telemetry_events_session_idx ON telemetry_events (session_id, at);
CREATE INDEX telemetry_events_at_idx ON telemetry_events (at, kind);

-- A full report of the game (gzip JSON), in the file `path` of HUB_TELEMETRY_DIR.
CREATE TABLE telemetry_snapshots (
    id          uuid PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES telemetry_sessions (id) ON DELETE CASCADE,
    at          timestamptz NOT NULL,
    reason      text NOT NULL,
    bytes       bigint NOT NULL,
    path        text NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX telemetry_snapshots_session_idx ON telemetry_snapshots (session_id);
CREATE INDEX telemetry_snapshots_received_idx ON telemetry_snapshots (received_at);

-- A run of a server of the hub (a lobby, a game, a hosted world), named by its realm's token.
CREATE TABLE server_telemetry_sessions (
    id            uuid PRIMARY KEY,
    realm_id      uuid NOT NULL REFERENCES realms (id) ON DELETE CASCADE,
    game          text,
    build_version text NOT NULL DEFAULT 'unknown',
    build_commit  text NOT NULL DEFAULT 'unknown',
    build_dirty   boolean NOT NULL DEFAULT false,
    build_profile text NOT NULL DEFAULT 'unknown',
    os            text NOT NULL DEFAULT 'unknown',
    cpu           text NOT NULL DEFAULT 'unknown',
    cores         integer NOT NULL DEFAULT 0,
    ram_mib       integer NOT NULL DEFAULT 0,
    started_at    timestamptz NOT NULL,
    last_at       timestamptz NOT NULL,
    ended         boolean NOT NULL DEFAULT false
);
CREATE INDEX server_telemetry_sessions_realm_idx ON server_telemetry_sessions (realm_id, started_at);

CREATE TABLE server_telemetry_batches (
    session_id  uuid NOT NULL REFERENCES server_telemetry_sessions (id) ON DELETE CASCADE,
    seq         integer NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, seq)
);

CREATE TABLE server_telemetry_seconds (
    session_id       uuid NOT NULL REFERENCES server_telemetry_sessions (id) ON DELETE CASCADE,
    at               timestamptz NOT NULL,
    t                real NOT NULL,
    ticks            integer NOT NULL,
    tick_p50         real NOT NULL,
    tick_p95         real NOT NULL,
    tick_max         real NOT NULL,
    busy             real NOT NULL,
    slow_ticks       integer NOT NULL,
    players          integer NOT NULL,
    mobs             integer NOT NULL,
    chunks_loaded    integer NOT NULL,
    generation_queue integer NOT NULL,
    generated_s      real NOT NULL,
    read_s           real NOT NULL,
    sent_kib_s       real NOT NULL
) PARTITION BY RANGE (at);
CREATE INDEX server_telemetry_seconds_session_idx ON server_telemetry_seconds (session_id, at);

CREATE TABLE server_telemetry_minutes (
    session_id uuid NOT NULL REFERENCES server_telemetry_sessions (id) ON DELETE CASCADE,
    at         timestamptz NOT NULL,
    work       jsonb NOT NULL,
    mods       jsonb NOT NULL,
    slow_ticks jsonb NOT NULL
);
CREATE INDEX server_telemetry_minutes_session_idx ON server_telemetry_minutes (session_id, at);
CREATE INDEX server_telemetry_minutes_at_idx ON server_telemetry_minutes (at);

-- A day of play per build, GPU and kind of session, rolled up from the seconds once the day is
-- over, and kept forever. `frame_p50` is the median of the seconds' median frames, `frame_p95`
-- the 95th percentile of their 95th percentiles, `under30_share` the share of seconds of fewer
-- than 30 frames.
CREATE TABLE telemetry_daily (
    day             date NOT NULL,
    build_commit    text NOT NULL,
    gpu             text NOT NULL,
    kind            text NOT NULL,
    hours           real NOT NULL,
    sessions        integer NOT NULL,
    players         integer NOT NULL,
    frame_p50       real NOT NULL,
    frame_p95       real NOT NULL,
    under30_share   real NOT NULL,
    hitches_per_min real NOT NULL,
    PRIMARY KEY (day, build_commit, gpu, kind)
);

-- A read-only token of the telemetry's API, made by an admin for an agent (`rct_...`): the hub
-- keeps the SHA-256 of it. Revoking it deletes the row.
CREATE TABLE telemetry_api_tokens (
    id         uuid PRIMARY KEY,
    name       text NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    token_hash bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    created_by uuid REFERENCES accounts (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used  timestamptz
);
