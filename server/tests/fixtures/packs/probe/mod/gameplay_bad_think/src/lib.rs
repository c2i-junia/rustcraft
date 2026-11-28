//! A mod that asks for the mobs of the fox, a kind of the game, to be sent to its `think`: the
//! host refuses to load it.

use rustcraft_modapi::prelude::*;

struct Thinker;

impl Gameplay for Thinker {
    fn init(reg: &mut Registry) -> Self {
        reg.think(mob("fox"));
        Thinker
    }
}

rustcraft_modapi::gameplay!(Thinker);
