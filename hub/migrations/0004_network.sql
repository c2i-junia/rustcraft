-- The official network: its lobbies and the instances of its games are realms of their own
-- kinds, without an owner, open to every active account and saving nothing.
ALTER TABLE realms ALTER COLUMN owner_id DROP NOT NULL;
ALTER TABLE realms
    ADD COLUMN kind text NOT NULL DEFAULT 'hosted' CHECK (kind IN ('hosted', 'lobby', 'game')),
    -- The game of a realm of kind `game`: its id in the catalogue, and its network pack.
    ADD COLUMN game text CHECK (game ~ '^[a-z][a-z0-9_-]{0,31}$'),
    -- Where a game instance is in its round, as its server tells.
    ADD COLUMN phase text CHECK (phase IN ('waiting', 'playing', 'ending')),
    ADD CONSTRAINT realms_owner_of_hosted CHECK ((kind = 'hosted') = (owner_id IS NOT NULL)),
    ADD CONSTRAINT realms_game_of_game CHECK ((kind = 'game') = (game IS NOT NULL));
CREATE INDEX realms_network_idx ON realms (kind, game) WHERE kind <> 'hosted';
