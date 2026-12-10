//! What the mods have the clients draw in the world (`scenery` of the mod API): floating labels,
//! portal films, the marks on the mobs and blocks a right click uses, and the players drawn
//! frozen. The server keeps them and sends their changes (`ServerToClientMessage::Scenery`).

use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::{LangText, PlayerId};
use crate::world::MobId;

/// The farthest a label is seen from, in blocks.
pub const LABEL_MAX_DISTANCE: f32 = 256.0;
/// The bounds of the height of a line of a label, in blocks.
pub const LABEL_MIN_SIZE: f32 = 0.1;
pub const LABEL_MAX_SIZE: f32 = 16.0;
/// The longest side of the box of a portal film, in blocks.
pub const FILM_MAX_SIDE: f32 = 64.0;
/// The longest a player is drawn frozen, in ms.
pub const FROZEN_MAX_MS: u32 = 60_000;

/// A change of the scenery: a label, a film, a mark or a frozen player set, or taken away with
/// `None`. A label and a film are named `<pack>/<id>`, the id the mod chose.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum SceneryChange {
    Label {
        id: String,
        label: Option<SceneryLabel>,
    },
    Film {
        id: String,
        film: Option<PortalFilm>,
    },
    MobMark {
        mob: MobId,
        mark: Option<InteractMark>,
    },
    BlockMark {
        pos: IVec3,
        mark: Option<InteractMark>,
    },
    /// The player drawn frozen, shut in ice, for `ms` from when the client is told; `None`
    /// shatters the ice.
    Frozen { player: PlayerId, ms: Option<u32> },
}

/// A text floating in the world, facing the camera, unlit, with a dark outline: its centre, its
/// text, its colour (`0xRRGGBB`), the height of a line in blocks, the distance it is seen from,
/// and a smaller line under it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SceneryLabel {
    pub pos: Vec3,
    pub text: LangText,
    pub color: u32,
    pub size: f32,
    pub max_distance: f32,
    pub subtitle: Option<LangText>,
}

/// The look of a portal film.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilmStyle {
    #[default]
    Ember,
    Frost,
    Aurora,
    Verdant,
    Prism,
    Abyss,
    Storm,
    Gold,
}

impl FilmStyle {
    pub const ALL: [FilmStyle; 8] = [
        FilmStyle::Ember,
        FilmStyle::Frost,
        FilmStyle::Aurora,
        FilmStyle::Verdant,
        FilmStyle::Prism,
        FilmStyle::Abyss,
        FilmStyle::Storm,
        FilmStyle::Gold,
    ];

    /// Its number, as the shader of the films reads it.
    pub fn index(self) -> u32 {
        self as u32
    }
}

/// A film of light filling the opening of a portal, the box from `min` to `max` (its thinnest
/// axis is its normal), tinted `color` (`0xRRGGBB`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct PortalFilm {
    pub min: Vec3,
    pub max: Vec3,
    pub color: u32,
    pub style: FilmStyle,
}

/// A mob or a block a right click uses: the hint shown when it is aimed (`[Right click]
/// {prompt}`), and the colour of its glow and of the cue above it (`0xRRGGBB`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InteractMark {
    pub prompt: LangText,
    pub color: u32,
}
