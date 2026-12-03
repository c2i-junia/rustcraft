//! What the clients draw for the mods (`scenery` of the mod API): floating labels, portal films
//! and the marks on what a right click uses. The calls are accepted and do nothing yet.

use super::runtime::rustcraft::modapi::scenery;
use super::runtime::rustcraft::modapi::types::{BlockPos, LangText, MobId};
use super::runtime::HostState;

impl scenery::Host for HostState {
    fn set_label(&mut self, _id: String, _label: Option<scenery::Label>) {}

    fn set_portal_film(&mut self, _id: String, _film: Option<scenery::PortalFilm>) {}

    fn set_mob_interactable(&mut self, _mob: MobId, _prompt: Option<LangText>, _color: u32) {}

    fn set_block_interactable(&mut self, _pos: BlockPos, _prompt: Option<LangText>, _color: u32) {}
}
