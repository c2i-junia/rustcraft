The depth tiers are no longer announced: `ServerToClientMessage::DepthReached` becomes `RetiredDepthReached`, which carries nothing and is never sent, and `Player::depths_reached` is gone.
