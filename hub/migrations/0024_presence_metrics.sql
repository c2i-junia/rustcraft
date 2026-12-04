-- Where the players were (`crate::presence`): one row per stretch of an account in a mode, opened
-- and closed by the presence task, which compares what it sees every 30 s with the rows still
-- open. `ended_at` is NULL while it lasts; the hub closes those left open when it starts. Kept
-- 90 days after their end. Nothing says where in a mode: the time of a player with friend
-- invites is not who they were with.
CREATE TABLE presence_spans (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    mode       text NOT NULL CHECK (mode IN ('official', 'realm', 'invite_host', 'invite_guest')),
    started_at timestamptz NOT NULL,
    ended_at   timestamptz,
    CHECK (ended_at IS NULL OR ended_at >= started_at)
);
-- one open stretch per account and mode
CREATE UNIQUE INDEX presence_spans_open_idx ON presence_spans (account_id, mode)
    WHERE ended_at IS NULL;
CREATE INDEX presence_spans_account_idx ON presence_spans (account_id, started_at);
CREATE INDEX presence_spans_ended_idx ON presence_spans (ended_at);

-- The friend invites that ended (`crate::hosting`), for the totals of the Friend invites page:
-- no account, no code, so that the history never says who joined whom. Kept 90 days.
CREATE TABLE relay_sessions (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    opened_at timestamptz NOT NULL,
    closed_at timestamptz NOT NULL,
    -- the guests that came, each once
    friends   integer NOT NULL CHECK (friends >= 0),
    -- forwarded both ways
    bytes     bigint NOT NULL CHECK (bytes >= 0),
    CHECK (closed_at >= opened_at)
);
CREATE INDEX relay_sessions_closed_idx ON relay_sessions (closed_at);

-- One row a minute (`crate::metrics`): the players by mode, the worlds that run, the bytes the
-- relay forwarded and the machine (NULL when its probe did not answer). Kept 30 days.
CREATE TABLE metrics_minute (
    at                timestamptz PRIMARY KEY,
    official          integer NOT NULL,
    realm             integer NOT NULL,
    invite_host       integer NOT NULL,
    invite_guest      integer NOT NULL,
    realms_running    integer NOT NULL,
    network_running   integer NOT NULL,
    -- forwarded by the relay during the minute
    relay_bytes       bigint NOT NULL,
    -- the machine's memory in use (total less available), and the bytes it sent during the
    -- minute, all interfaces but loopback
    memory_used       bigint,
    net_sent          bigint,
    -- the sessions of accounts not expired, game and web admin
    sessions          integer NOT NULL
);
