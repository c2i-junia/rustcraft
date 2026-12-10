`ZoneGravity` gains a variant `Weightless` (a zone where a body weighs nothing and a player
drifts), sent in the `zones` of the `SkyWell`s of `AuthRegisterResponse`; a pack that declares
zones without lowering any column now sends them in a `SkyWell` of no cell (`size` zero, no
`surfaces`, no `veil`).
