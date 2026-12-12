In a world with a solar system, the server tells its clients what time it is for the planets
(`ServerToClientMessage::PlanetClock`, a `world::solar::PlanetClock` added after `Replay`),
when they join and when it changes (the time set, the day stopped): both then find the planets at
the same places at the same real-time tick. The players afoot cross from a frame of the solar system
to another in the shared simulation at that tick, and `MovementState::sky_anchor` is taken from the
server without counting as a correction.
