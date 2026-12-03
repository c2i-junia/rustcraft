//! The cosmetics of the official network, which the Workshop (L'Atelier) of the hub sells for
//! shards or hands to the players who earned them: trails behind a player who moves, auras around
//! it, feathers on its arrows and titles under its name. They change nothing but the looks, and
//! none is drawn at random: each is bought at its price, or earned by a level, a trophy or a tier
//! of the track of a season (`crate::season`).
//!
//! The catalogue is here, so that the hub (which keeps what each account owns and wears,
//! `hub/src/network/workshop.rs`), the server and the client read the same: the client draws a
//! cosmetic from its id and its colours, and names it with the keys `cosmetic.<id>` and
//! `cosmetic.<id>.desc` of the language files. A new one is a line of [`COSMETICS`] and its two
//! keys.

use serde::{Deserialize, Serialize};

/// What a cosmetic dresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CosmeticKind {
    /// Particles left behind a player who moves.
    Trail,
    /// A glow around a player, which flares when it wins a round.
    Aura,
    /// The colour of the feathers of the arrows a player shoots.
    Feather,
    /// A word shown under a player's name.
    Title,
}

impl CosmeticKind {
    pub const ALL: [CosmeticKind; 4] = [Self::Trail, Self::Aura, Self::Feather, Self::Title];

    /// Its name in the commands and the requests: `trail`, `aura`, `feather`, `title`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Trail => "trail",
            Self::Aura => "aura",
            Self::Feather => "feather",
            Self::Title => "title",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// How a cosmetic is had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlock {
    /// Bought in the Workshop for this many shards.
    Shards(u32),
    /// Earned at this Braise level.
    Level(u32),
    /// Earned with this trophy (an id of the hub's trophies, `trophy.<id>` of the language files).
    Trophy(&'static str),
    /// Earned at this tier of the track of this season (`crate::season`), and kept after it.
    Season { season: u32, tier: u32 },
}

/// A cosmetic: its id, what it dresses, how it is had, and its two colours (`0xRRGGBB`), the main
/// one and the one it fades or sparkles to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cosmetic {
    pub id: &'static str,
    pub kind: CosmeticKind,
    pub unlock: Unlock,
    pub colours: [u32; 2],
}

const fn cosmetic(
    id: &'static str,
    kind: CosmeticKind,
    unlock: Unlock,
    colours: [u32; 2],
) -> Cosmetic {
    Cosmetic {
        id,
        kind,
        unlock,
        colours,
    }
}

use CosmeticKind::{Aura, Feather, Title, Trail};
use Unlock::{Level, Season, Shards, Trophy};

/// The ember orange and gold of Braise, the frost cyan of Givre.
const EMBER: u32 = 0xFF6A1A;
const GOLD: u32 = 0xFFC14D;
const FROST: u32 = 0x5FE1FF;
const SNOW: u32 = 0xF2FBFF;

/// The catalogue, by kind. A round gives about 2 shards, a win 10 more, a challenge of the day
/// 10, the duo challenge of the week 30: an evening of a pair buys about one trail. Those of
/// Season 1 come at the end, one every fifth tier of its track.
pub const COSMETICS: &[Cosmetic] = &[
    cosmetic("trail_embers", Trail, Shards(150), [EMBER, GOLD]),
    cosmetic("trail_frost", Trail, Shards(150), [FROST, SNOW]),
    cosmetic("trail_ash", Trail, Level(5), [0x6B6670, 0xB9B2BF]),
    cosmetic("trail_gilded", Trail, Trophy("six_games"), [GOLD, 0xFFF1C9]),
    cosmetic("aura_hearth", Aura, Shards(300), [EMBER, GOLD]),
    cosmetic("aura_rime", Aura, Shards(300), [FROST, SNOW]),
    cosmetic("aura_crowned", Aura, Trophy("night_won"), [GOLD, 0xFFF1C9]),
    cosmetic("feather_ember", Feather, Shards(80), [EMBER, GOLD]),
    cosmetic("feather_frost", Feather, Shards(80), [FROST, SNOW]),
    cosmetic(
        "feather_gold",
        Feather,
        Trophy("firebrand_win"),
        [GOLD, 0xFFF1C9],
    ),
    cosmetic("title_spark", Title, Level(2), [GOLD, GOLD]),
    cosmetic("title_duelist", Title, Shards(60), [EMBER, EMBER]),
    cosmetic(
        "title_architect",
        Title,
        Trophy("replica_perfect"),
        [FROST, FROST],
    ),
    cosmetic(
        "title_reveler",
        Title,
        Trophy("night_played"),
        [0xB48CFF, 0xB48CFF],
    ),
    cosmetic("title_firekeeper", Title, Shards(150), [EMBER, GOLD]),
    cosmetic("title_legend", Title, Level(25), [GOLD, GOLD]),
    // the track of Season 1
    cosmetic(
        "title_stoker",
        Title,
        Season { season: 1, tier: 5 },
        [EMBER, EMBER],
    ),
    cosmetic(
        "feather_cinder",
        Feather,
        Season {
            season: 1,
            tier: 10,
        },
        [0xFF8A3D, 0x6B6670],
    ),
    cosmetic(
        "trail_sparks",
        Trail,
        Season {
            season: 1,
            tier: 15,
        },
        [GOLD, EMBER],
    ),
    cosmetic(
        "aura_twin_flames",
        Aura,
        Season {
            season: 1,
            tier: 20,
        },
        [EMBER, FROST],
    ),
    cosmetic(
        "trail_aurora",
        Trail,
        Season {
            season: 1,
            tier: 25,
        },
        [FROST, 0xB48CFF],
    ),
    cosmetic(
        "title_first_flame",
        Title,
        Season {
            season: 1,
            tier: 30,
        },
        [GOLD, EMBER],
    ),
];

/// The cosmetic of this id.
pub fn cosmetic_of(id: &str) -> Option<&'static Cosmetic> {
    COSMETICS.iter().find(|cosmetic| cosmetic.id == id)
}

/// The Style level of a player who owns `owned` cosmetics: each counts one, from level 1 with
/// none, so that collecting is a progression of its own.
pub fn style_level(owned: usize) -> u32 {
    1 + u32::try_from(owned).unwrap_or(u32::MAX - 1)
}

/// What a player wears: one cosmetic of each kind at most, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Looks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aura: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feather: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Looks {
    /// The cosmetic it wears of `kind`.
    pub fn get(&self, kind: CosmeticKind) -> Option<&str> {
        match kind {
            Trail => self.trail.as_deref(),
            Aura => self.aura.as_deref(),
            Feather => self.feather.as_deref(),
            Title => self.title.as_deref(),
        }
    }

    /// Wears `id` as its cosmetic of `kind`, or none.
    pub fn set(&mut self, kind: CosmeticKind, id: Option<String>) {
        let slot = match kind {
            Trail => &mut self.trail,
            Aura => &mut self.aura,
            Feather => &mut self.feather,
            Title => &mut self.title,
        };
        *slot = id;
    }

    /// Whether it wears nothing.
    pub fn is_empty(&self) -> bool {
        CosmeticKind::ALL
            .into_iter()
            .all(|kind| self.get(kind).is_none())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_catalogue_has_unique_ids_named_after_their_kind() {
        let mut ids = HashSet::new();
        for cosmetic in COSMETICS {
            assert!(ids.insert(cosmetic.id), "{} twice", cosmetic.id);
            assert!(
                cosmetic
                    .id
                    .starts_with(&format!("{}_", cosmetic.kind.name())),
                "{}",
                cosmetic.id
            );
            assert!(cosmetic.id.len() <= 32 && cosmetic.id.is_ascii());
        }
    }

    #[test]
    fn the_starter_catalogue_has_some_of_each_kind_and_some_earned() {
        let count = |kind| COSMETICS.iter().filter(|c| c.kind == kind).count();
        assert_eq!(
            (count(Trail), count(Aura), count(Feather), count(Title)),
            (6, 4, 4, 8)
        );
        let earned = COSMETICS
            .iter()
            .filter(|c| !matches!(c.unlock, Shards(_)))
            .count();
        assert!(earned >= 5, "{earned}");
    }

    #[test]
    fn looks_wear_one_of_each_kind() {
        let mut looks = Looks::default();
        assert!(looks.is_empty());
        looks.set(Trail, Some("trail_frost".into()));
        looks.set(Title, Some("title_spark".into()));
        assert_eq!(looks.get(Trail), Some("trail_frost"));
        assert_eq!(looks.get(Aura), None);
        looks.set(Trail, None);
        assert_eq!(looks.get(Trail), None);
        assert!(!looks.is_empty());
        assert_eq!(CosmeticKind::parse("feather"), Some(Feather));
        assert_eq!(style_level(0), 1);
        assert_eq!(style_level(3), 4);
    }
}
