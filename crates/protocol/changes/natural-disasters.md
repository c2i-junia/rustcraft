A feature message `rustcraft:disasters` (`shared::world::disasters::net::DisasterMsg`, version 1):
`Begin(DisasterSpec)` when a disaster starts or a player comes within its reach, `Debris` (the
launches of the blocks it throws, `DebrisLaunch`), `TsunamiBed` and `TsunamiKeyframe` (a
tsunami's ground and water, packed), and `End { id, settled }`. The chat command `/disaster`
(`Arg::Amount` in `shared::commands`) and the official module `rustcraft:disasters`.
