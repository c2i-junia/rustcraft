`SceneryChange` gains a variant `Frozen { player: PlayerId, ms: Option<u32> }`, sent in
`ServerToClientMessage::Scenery`: a player a mod has the clients draw shut in ice for `ms`, or
whose ice shatters with `None`.
