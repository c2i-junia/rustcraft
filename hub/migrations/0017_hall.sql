-- The Hall of Records of the official network (`network::hall`): the skin each player wore in its
-- last round, which its statue wears when it holds a record or a crown. Only the skins shipped
-- with the game are kept, by name: an imported one is too large, and its statue wears the default.
ALTER TABLE network_profiles
    ADD COLUMN skin text CHECK (skin ~ '^[A-Za-z]{1,32}$');
