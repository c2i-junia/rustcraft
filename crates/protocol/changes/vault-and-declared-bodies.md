`AuthRegisterResponse` gains `vault`, an `Option<Vault>` (`fade_bottom` and `void_bottom`, heights
where the world's weight fades from whole to nothing), and `bodies`, a `Vec<DeclaredBody>` (a
`Body`, its `centre`, `half` and `strength`, with a `look`, a `BlockId`): what the worldgen mods
of the server declare, which the client weighs and pulls its player by.
