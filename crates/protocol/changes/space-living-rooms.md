The engine blocks `AirGenerator`, `LitAirGenerator`, `AirPump` and `RespawnBeacon`, and the
engine items `AirGenerator`, `AirPump` and `RespawnBeacon`, are added at the end of their
lists (`docs/rfcs/space-living.md`): the sealed rooms of the module `rustcraft:space_living`.
An air generator holds a `Furnace` whose fuel slot takes ice and whose `cook` carries the air of
its room, which the client reads to show the room's pressure.
