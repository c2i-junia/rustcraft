//! A mod that asks for the right clicks on stone, which is not `Scripted`: the host refuses to
//! load it.

use rustcraft_modapi::prelude::*;

struct Clicker;

impl Gameplay for Clicker {
    fn init(reg: &mut Registry) -> Self {
        reg.on_use(block("stone"));
        Clicker
    }
}

rustcraft_modapi::gameplay!(Clicker);
