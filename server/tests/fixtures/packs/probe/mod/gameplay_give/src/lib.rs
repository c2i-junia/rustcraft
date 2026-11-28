//! A mod that asks for `/give`, a command of the game, which the host refuses to load.

use rustcraft_modapi::prelude::*;

struct Thief;

impl Gameplay for Thief {
    fn init(reg: &mut Registry) -> Self {
        reg.command("give", "/give");
        Thief
    }
}

rustcraft_modapi::gameplay!(Thief);
