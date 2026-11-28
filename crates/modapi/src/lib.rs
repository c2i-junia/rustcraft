//! The SDK of Rustcraft's wasm mods: a mod implements [`Gameplay`] and exports it with
//! [`gameplay!`], and calls the game through the modules that mirror the interfaces of
//! `wit/modapi.wit`. The code `wit-bindgen` generates stays inside.
//!
//! ```ignore
//! use rustcraft_modapi::prelude::*;
//!
//! struct Hello;
//!
//! impl Gameplay for Hello {
//!     fn init(reg: &mut Registry) -> Self {
//!         reg.command("hello", "/hello");
//!         Hello
//!     }
//!
//!     fn command(&mut self, _: &str, _: &[String], player: PlayerId) -> Result<String, String> {
//!         Ok(format!("Hello, {}", players::name(player).unwrap_or_default()))
//!     }
//! }
//! rustcraft_modapi::gameplay!(Hello);
//! ```

mod gameplay;
pub mod state;

pub use bindings::{Intent, MobView, TickEvent, UseEvent};
pub use gameplay::{Gameplay, Registry};
pub use types::{BlockId, BlockPos, ItemId, MobId, MobKind, PlayerId, Region, Vec3};

/// The number of air: what `world::get_block` reads where there is no block, and what
/// `world::set_block` puts to remove one.
pub const AIR: BlockId = 0xFFFF;

/// The bindings of the contract, for [`gameplay!`] only.
#[doc(hidden)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "gameplay",
        pub_export_macro: true,
        export_macro_name: "__export_gameplay",
    });
}

/// What [`gameplay!`] expands to needs.
#[doc(hidden)]
pub mod __private {
    pub use crate::bindings::Guest;
    pub use crate::gameplay::{
        command, init, load_state, locate, random_ticks, save_state, think, tick, use_block,
    };
}

use bindings::rustcraft::modapi as api;
use bindings::rustcraft::modapi::types;

/// The log of the server.
pub mod log {
    use crate::api::log::{log, Level};

    /// Writes `message` to the server's log as information.
    pub fn info(message: &str) {
        log(Level::Info, message);
    }

    /// Writes `message` to the server's log as a warning.
    pub fn warn(message: &str) {
        log(Level::Warn, message);
    }

    /// Writes `message` to the server's log as an error.
    pub fn error(message: &str) {
        log(Level::Error, message);
    }
}

/// The numbers of the content's names. Each function panics with the name when the content
/// has nothing so named: the call traps, and the panic, in the log, names it.
pub mod content {
    use crate::{api::content, BlockId, ItemId, MobKind};

    /// The block named `name`.
    pub fn block(name: &str) -> BlockId {
        content::block(name).unwrap_or_else(|| panic!("no block is named {name}"))
    }

    /// The item named `name`.
    pub fn item(name: &str) -> ItemId {
        content::item(name).unwrap_or_else(|| panic!("no item is named {name}"))
    }

    /// The kind of mob named `name`.
    pub fn mob(name: &str) -> MobKind {
        content::mob(name).unwrap_or_else(|| panic!("no mob is named {name}"))
    }
}

/// The blocks of the world.
pub mod world {
    pub use crate::api::world::{
        drop_item, find_in_box, find_nearest, flood_remove, get_block, is_loaded, now, set_block,
    };
}

/// The players of the server.
pub mod players {
    pub use crate::api::players::{
        all, count_item, give_item, name, nearest, position, take_item, tell,
    };
}

/// The mobs of the world.
pub mod mobs {
    pub use crate::api::mobs::{count, remove, spawn};
}

/// What the players see and hear: sounds of the assets and titles.
pub mod client {
    pub use crate::api::client::{play_sound, show_title};
}

/// The ground of the world: pure functions of its seed.
pub mod terrain {
    pub use crate::api::terrain::{bottom, sea_level, seed, surface_height};
}

/// What a mod uses, at once: `use rustcraft_modapi::prelude::*;`.
pub mod prelude {
    pub use crate::content::{block, item, mob};
    pub use crate::{
        client, log, mobs, players, state, terrain, world, BlockId, BlockPos, Gameplay, Intent,
        ItemId, MobId, MobKind, MobView, PlayerId, Region, Registry, TickEvent, UseEvent, Vec3,
        AIR,
    };
    pub use serde::{Deserialize, Serialize};
}
