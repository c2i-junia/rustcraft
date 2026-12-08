-- The most players the round of a game instance takes now, as its server last told with its
-- phase (`PUT /v1/network/phase`): an option of its waiting room may lower it below the
-- catalogue's `max_players` (one player per team in Bed Wars: 4 instead of 8). The queue, the
-- moves of a game night and the joins of a friend send no more there than the lower of the two.
-- NULL until the server tells it, and for a server that does not: the catalogue's alone.
ALTER TABLE realms ADD COLUMN max_players integer CHECK (max_players > 0);
