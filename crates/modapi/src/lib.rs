//! The SDK of Rustcraft's wasm mods: a mod implements [`Gameplay`] and exports it with
//! [`gameplay!`], and calls the game through the modules that mirror the interfaces of
//! `wit/modapi.wit`. What a pack adds to the generated chunks implements [`Worldgen`], exported
//! with [`worldgen!`] from a crate of its own. The code `wit-bindgen` generates stays inside.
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
mod worldgen;

pub use bindings::{BlockEvent, Intent, ItemUseEvent, MobUseEvent, MobView, TickEvent, UseEvent};
pub use gameplay::{Gameplay, Registry};
pub use types::{
    BlockId, BlockPos, GameMode, ItemId, LangText, MobId, MobKind, PlayerId, Region, Vec3,
};
pub use worldgen::{cell_index, Cells, Worldgen, CHUNK_CELLS, FALLING_LEVEL};
pub use worldgen_bindings::{
    Belt, Body, Orbit, Planet, Solar, TerrainLook, Vault, Veil, Way, Zone, ZoneGravity, ZoneLook,
};

/// The number of air: what `world::get_block` reads where there is no block, and what
/// `world::set_block` puts to remove one.
pub const AIR: BlockId = 0xFFFF;

/// The bindings of the contract, for [`gameplay!`] only. A box and a cell, as `world::copy`
/// takes, are ten numbers to the generated import.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "gameplay",
        pub_export_macro: true,
        export_macro_name: "__export_gameplay",
        // the kit of the mini-games compares the waiting rooms, the bars and the results it sent
        additional_derives: [PartialEq],
    });
}

/// The bindings of the world `worldgen`, for [`worldgen!`] only. Its imports are those of
/// [`bindings`], so that the modules of the SDK serve both worlds.
#[doc(hidden)]
pub mod worldgen_bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "worldgen",
        pub_export_macro: true,
        export_macro_name: "__export_worldgen",
        with: {
            "rustcraft:modapi/types@0.3.0": crate::bindings::rustcraft::modapi::types,
            "rustcraft:modapi/log@0.3.0": crate::bindings::rustcraft::modapi::log,
            "rustcraft:modapi/content@0.3.0": crate::bindings::rustcraft::modapi::content,
            "rustcraft:modapi/terrain@0.3.0": crate::bindings::rustcraft::modapi::terrain,
        },
    });
}

/// What [`gameplay!`] and [`worldgen!`] expand to need.
#[doc(hidden)]
pub mod __private {
    pub use crate::bindings::Guest;
    pub use crate::gameplay::{
        block_broken, block_placed, chat, command, games_result, ghost_loaded, ghost_saved, init,
        load_state, locate, player_died, player_joined, player_left, player_respawned,
        profile_result, queue_result, random_ticks, report_result, save_state, think, tick,
        use_block, use_item, use_mob,
    };
    pub use crate::worldgen::{
        bodies as worldgen_bodies, generate as worldgen_generate, init as worldgen_init,
        solar as worldgen_solar, surface as worldgen_surface, vault as worldgen_vault,
        veil as worldgen_veil, zones as worldgen_zones,
    };
    pub use crate::worldgen_bindings::Guest as WorldgenGuest;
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

    /// The item that places `block`, if one does.
    pub fn item_of(block: BlockId) -> Option<ItemId> {
        content::item_of(block)
    }

    /// The light, 0 to 15, that `item` gives held in a hand: that of the block it places, 0
    /// for an item that places none.
    pub fn item_light(item: ItemId) -> u8 {
        content::item_light(item)
    }
}

/// The blocks of the world.
pub mod world {
    pub use crate::api::world::{
        copy, drop_item, explode, fill, find_in_box, find_nearest, flood_remove, get_block,
        is_loaded, now, prime_tnt, primed_tnt, set_blast_shields, set_block, set_chest_team,
        set_rail, set_time_of_day, string_zipline, Blast, BlastHit, BlastResult, RailShape,
    };
}

/// The players of the server.
pub mod players {
    pub use crate::api::players::{
        accessories, account, add_effect, air_moves, all, clear_effects, clear_ender_chest,
        clear_inventory, clear_portals, count_item, data_get, data_remove, data_set, enchant,
        equip, give_item, health, held, launch, lock_accessories, look, mode, name, nearest,
        off_hand, open_trade, parries, party, portals, position, recharge_moves, respawn,
        select_slot, set_accessory, set_build_zones, set_cooldown, set_damage_immune, set_ether,
        set_game_mode, set_glyphs, set_health, set_hunger, set_slot, set_spawn, set_team,
        take_item, team, teleport, teleport_facing, tell, tell_lang, unlock_accessories, AirState,
        Effect, Enchantment, PlacedPortal, TradeOffer, WornAccessories,
    };

    /// The slot of the off hand, the left one, for [`set_slot`]: after the 36 of the inventory.
    pub const OFF_HAND_SLOT: u8 = 36;
    /// The accessory slots, for [`set_accessory`]: the back (the wings), the active slot (a
    /// grapple, a rune), then the four passive slots from `PASSIVE_SLOT`.
    pub const BACK_SLOT: u8 = 0;
    pub const ACTIVE_SLOT: u8 = 1;
    pub const PASSIVE_SLOT: u8 = 2;
}

/// The rules of the world (`/gamerule`), by name: `pvp`, `hunger`, `mob_spawning`,
/// `natural_regen`, `fall_damage`, `item_drops`, `keep_inventory` (off by default: on, the dead
/// keep their inventory), `daylight_cycle`, `weather`, and those of the
/// moves (`MOVES`), one per family. The rules that hold a number are read and set with
/// [`get_number`](rules::get_number) and [`set_number`](rules::set_number): `rift_pearl_damage`
/// (the points of health a rift pearl takes from its thrower) and `rift_pearl_cooldown` (the
/// ticks between two pearls of a player). `rift_pearls` off forbids the pearls. The rule that
/// holds a word is read and set with [`get_choice`](rules::get_choice) and
/// [`set_choice`](rules::set_choice): `combat`, how the players fight with their weapons,
/// `crossed` (crossing blades, the default) or `classic`.
pub mod rules {
    pub use crate::api::rules::{get, get_choice, get_number, set, set_choice, set_number};

    /// The rules of the moves, one per family, all on by default: `sliding` (the slide, its long
    /// jump and the roll), `mantling` (a ledge climbed), `wall_kicking`, `gliding` (the wings
    /// open), `flapping` (the wings' flaps, the Storm Wings' dash, the Veil Wings' hover),
    /// `grappling` (the chain grapple hooks), `ziplining` (the ziplines are ridden), `bouncing`
    /// (the bounce mushrooms throw back up), `blinking` (the ether runes) and `climbing` (the ice
    /// axes), `rift_pearls` (the rift pearls are thrown), `air_jumping` (the Gust Anklet's air
    /// jump), `rocketing` (the Rocket Boots' thrust), `slow_falling` (the Down Cape's slow fall),
    /// `charged_jumping` (the Spring Soles' charged jump), `slamming` (the Anvil Heels' slam),
    /// `gusting` (the Gust Bellows' gust), `dashing` (the Dash Bracer's dash), `jetpacking` (the
    /// jetpack's thrust and dampeners) and `magnetising` (the magnetic boots' hold). Off, the shared
    /// simulation never does the move, for the client nor the server.
    /// `flapping` holds the wingbeats of the flying mounts too.
    pub const MOVES: [&str; 20] = [
        "sliding",
        "mantling",
        "wall_kicking",
        "gliding",
        "flapping",
        "grappling",
        "ziplining",
        "bouncing",
        "blinking",
        "climbing",
        "rift_pearls",
        "air_jumping",
        "rocketing",
        "slow_falling",
        "charged_jumping",
        "slamming",
        "gusting",
        "dashing",
        "jetpacking",
        "magnetising",
    ];
}

/// The bots: players with no connection that the mod adds to fill a game, and moves by giving
/// them [`Orders`] ([`order`]): where to go, whom to strike, which block to break or where to lay
/// one. The server finds their way and makes their inputs through a hand like a person's, of the
/// bot's [`Style`] ([`set_style`], [`style_of_skill`]); [`status`] says how it goes.
pub mod bots {
    pub use crate::api::bots::{
        all, is_bot, order, remove, say, set_style, spawn, spawn_habitant, status, style_of_skill,
        BotOrders as Orders, BotStatus as Status, BotStyle as Style, HabitantLook,
    };

    /// The style of a machine: no hand at all, the orders followed at once and exactly.
    pub fn exact() -> Style {
        Style {
            exact: true,
            ..style_of_skill(0.5)
        }
    }

    /// The orders that stand still, to change a field of: `Orders { goal, ..standing() }`.
    pub fn standing() -> Orders {
        Orders {
            goal: None,
            direct: false,
            sprint: false,
            look_at: None,
            attack: None,
            strike: false,
            mine: None,
            place: None,
            jump: false,
            sneak: false,
            slide: false,
            use_item: false,
            use_accessory: false,
            slot: None,
            facing: None,
        }
    }
}

/// The mobs of the world.
pub mod mobs {
    pub use crate::api::mobs::{
        count, fireball, hatched, health, launch_fireball, owner, pin, position, remove, ride,
        spawn, summon_boss, tame, touched_by, FireballFlight, MobHealth,
    };
}

/// The saved maps of the pack (`maps/<name>.ron` in its folder): [`place`] lays one in the world,
/// turned, [`reset`] puts back the cells that changed, between two rounds; [`mark`] finds the
/// points it names, and [`pending`] says when it stands whole.
pub mod maps {
    pub use crate::api::maps::{
        bounds, forget, info, mark, pending, place, reset, MapInfo, MapMark, PlacementId,
    };
}

/// What the players see and hear: sounds of the assets, titles, the side panel, the action bar,
/// the waiting room and its options, the intro card, the bar at the top, the series and the
/// results of a mini-game, the bar of a boss, the camera of a player who watches a round, the
/// shots of the camera, and the shop of a mod. The texts of `*_lang` are keys of the language
/// files with parameters ([`LangText`](crate::LangText), made by [`lang`]), which each client
/// shows in its language.
pub mod client {
    pub use crate::api::client::{
        action_bar, action_bar_lang, play_sound, play_sound_for, set_boss_bar, set_camera_shot,
        set_replay, set_round_hud, set_round_intro, set_round_results, set_round_series, set_shop, set_sidebar,
        set_spectating, set_waiting_room, set_waiting_room_options, show_title, show_title_lang,
        BossBar, BossColour, CameraKey, CameraOrbit, CameraShot, CameraSubject, HudEntry,
        IntroRule, Replay, ResultRow, RoundHud, RoundIntro, RoundResults, RoundSeries, SeriesSide, Shop,
        ShopOffer, ShopTab, Verdict, WaitingOption, WaitingPlayer, WaitingRoom, WatchedPlayer,
    };

    /// The text of the key `key` of the language files, its `{0}`, `{1}`... replaced by `args`.
    pub fn lang(key: &str, args: &[&str]) -> crate::LangText {
        crate::LangText {
            key: key.to_owned(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }

    /// What starts a line of [`set_sidebar`] that is a text of the language files, and parts its
    /// key from each of its arguments (made by [`lang_line`]).
    pub const LANG_MARK: char = '\u{1F}';

    /// A line of [`set_sidebar`] that each client shows in its language: the text of the key
    /// `key`, its `{0}`, `{1}`... replaced by `args`, each translated when it is a key too (the
    /// name of a team). It is `"\u{1F}key\u{1F}arg0\u{1F}arg1"`; the client cuts it to the 40
    /// characters once translated, the server only to 512 bytes. The answer of a command
    /// (`Gameplay::command`, `Ok` or `Err`) may be such a line too: each client writes it in its
    /// language in the chat.
    pub fn lang_line(key: &str, args: &[&str]) -> String {
        let mut line = String::new();
        line.push(LANG_MARK);
        line.push_str(key);
        for arg in args {
            line.push(LANG_MARK);
            line.push_str(arg);
        }
        line
    }
}

/// Things of the world that only the clients draw, seen by every player of the server, those
/// who join later included: floating texts ([`set_label`]), the films of light of the portals
/// ([`set_portal_film`]), the marks on the mobs and blocks a right click uses
/// ([`set_mob_interactable`], [`set_block_interactable`]), and the players shut in ice
/// ([`set_player_frozen`]). They go away when the mod stops or reloads.
pub mod scenery {
    pub use crate::api::scenery::{
        set_block_interactable, set_label, set_mob_interactable, set_player_frozen,
        set_portal_film, FilmStyle, Label, PortalFilm,
    };
}

/// Movers: groups of blocks off the grid that glide along a path told ahead ([`spawn`],
/// [`set_path`], [`set_cells`], [`remove`]), smoothly for every client, and push the players in
/// their way, which each client predicts exactly. Paths are keyed in the server's real-time
/// ticks ([`clock`], 60 a second, not [`world::now`](crate::world::now)); a change should start
/// [`lead`] ticks from now at the earliest. [`squeezed`] tells the players pushed into a block.
pub mod movers {
    pub use crate::api::movers::{
        clock, lead, position, remove, set_cells, set_path, spawn, squeezed, MoverCell, MoverId,
        MoverKey, Squeeze,
    };
}

/// The ghosts of the races: [`record_start`] and [`record_stop`] record a player's way
/// ([`record_last`] its last seconds alone, for a replay), [`play`] plays a ghost to chosen
/// players as a translucent player ([`play_at_speed`] slowed down, [`play_replay`] as the
/// player itself, for the replay of a moment), [`time_near`] gives its
/// time where a player stands, to show the gap at a checkpoint. [`network::save_ghost`] and
/// [`network::load_ghost`](crate::network::load_ghost) keep and bring back ghosts on the hub.
///
/// [`network::save_ghost`]: crate::network::save_ghost
pub mod ghosts {
    pub use crate::api::ghosts::{
        forget, info, play, play_at_speed, play_replay, record_last, record_start, record_stop,
        stop, time_near, GhostId, GhostInfo, PlayOptions, PlaybackId,
    };
}

/// The official network, on a server the hub runs as its lobby or as an instance of a game.
/// Nothing waits for the hub: a call that returns `Ok` sent a request, whose answer comes on a
/// later tick to [`Gameplay::queue_result`], [`Gameplay::profile_result`],
/// [`Gameplay::games_result`], [`Gameplay::report_result`], [`Gameplay::ghost_saved`] or
/// [`Gameplay::ghost_loaded`], with [`Registry::on_network`](crate::Registry::on_network). Off
/// the network every call returns `Err("unavailable")`, and [`instance`] `None`;
/// [`habitants_policy`] gives the default policy and [`report_habitants`] does nothing.
///
/// [`Gameplay::queue_result`]: crate::Gameplay::queue_result
/// [`Gameplay::profile_result`]: crate::Gameplay::profile_result
/// [`Gameplay::games_result`]: crate::Gameplay::games_result
/// [`Gameplay::report_result`]: crate::Gameplay::report_result
/// [`Gameplay::ghost_saved`]: crate::Gameplay::ghost_saved
/// [`Gameplay::ghost_loaded`]: crate::Gameplay::ghost_loaded
pub mod network {
    pub use crate::api::network::{
        bench, games, habitants_policy, instance, load_ghost, open_screen, profile, queue, report,
        report_habitants, report_stats, save_ghost, season, set_hall, set_phase, set_phase_max,
        start_night, to_lobby, Credit, GameInfo, GameResult, GameStats, HabitantPolicy, HallSlot,
        InstanceKind, LoadedGhost, NetworkProfile, Phase, Plinth, QueueOutcome, RoundStat,
        SavedGhost, SeasonWeek,
    };
}

/// The ground of the world: pure functions of its seed.
pub mod terrain {
    pub use crate::api::terrain::{bottom, reserved, sea_level, seed, surface_height};
}

/// What a mod uses, at once: `use rustcraft_modapi::prelude::*;`.
pub mod prelude {
    pub use crate::content::{block, item, mob};
    pub use crate::{
        cell_index, client, ghosts, log, maps, mobs, movers, network, players, rules, scenery,
        state, terrain, world, Belt, BlockEvent, BlockId, BlockPos, Body, Cells, GameMode,
        Gameplay, Intent, ItemId, ItemUseEvent, LangText, MobId, MobKind, MobUseEvent, MobView,
        Orbit, Planet, PlayerId, Region, Registry, Solar, TerrainLook, TickEvent, UseEvent, Vault,
        Vec3, Veil, Way, Worldgen, Zone, ZoneGravity, ZoneLook, AIR, CHUNK_CELLS,
    };
    pub use serde::{Deserialize, Serialize};
}
