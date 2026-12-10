A feature message `rustcraft:disasters` (`shared::world::disasters::net::DisasterMsg`, version 1):
`Begin(DisasterSpec)` when a disaster starts or a player comes within its reach, `Debris` (the
launches of the blocks it throws, `DebrisLaunch`), `TsunamiBed` and `TsunamiKeyframe` (a
tsunami's ground and water, packed), and `End { id, settled }`; a `DisasterSpec` starts at a
signed tick, before the server's first one for a disaster started some seconds in. The chat
command `/disaster <kind> [power] [distance] [seconds]` (`Arg::Amount` in `shared::commands`) and
the official module `rustcraft:disasters`.
