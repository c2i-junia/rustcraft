//! What Bed Wars shows and tells around its rules, as Hypixel's does: the two keepers of a base
//! (the item shop and the team upgrades, [`Counter`]), the labels over the forges and the
//! generators, the share of the forge's iron and gold between the teammates on its pad
//! ([`shares`]), the wordings of the deaths ([`Death`]), the line that points to the nearest
//! teammate ([`arrow`]), and the sequences of sounds of a bed lost, a bed broken, a victory and a
//! defeat ([`Note`]). Pure: the gameplay sends them.

use serde::{Deserialize, Serialize};

use crate::{roman, Tab, Ware, TICKS_PER_SECOND};

/// The two keepers of a base, each with his shop: the shopkeeper (the item shop, a `smith`)
/// at one side of the spawn, the keeper of the team upgrades (a `librarian`, its upgrades and
/// its traps) across from him.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Counter {
    Items,
    Upgrades,
}

impl Counter {
    pub const ALL: [Counter; 2] = [Counter::Items, Counter::Upgrades];

    /// The tabs of its shop: the upgrades' two, the item shop all the others.
    pub fn tabs(self) -> Vec<Tab> {
        Tab::ALL
            .into_iter()
            .filter(|&tab| Self::of_tab(tab) == self)
            .collect()
    }

    /// The keeper who sells the wares of `tab`.
    pub fn of_tab(tab: Tab) -> Counter {
        match tab {
            Tab::Upgrades | Tab::Traps => Counter::Upgrades,
            _ => Counter::Items,
        }
    }

    /// The kind of mob that keeps it.
    pub fn kind(self) -> &'static str {
        match self {
            Counter::Items => "smith",
            Counter::Upgrades => "librarian",
        }
    }

    /// The key of the title of its shop, `{0}` the team's name.
    pub fn title(self) -> &'static str {
        match self {
            Counter::Items => "bedwars.shop",
            Counter::Upgrades => "bedwars.shop.upgrades",
        }
    }

    /// The key of the name floating over its keeper, of the hint of a right click on him, and
    /// of the answer of a `/buy` too far from any keeper of its kind.
    pub fn name(self) -> &'static str {
        match self {
            Counter::Items => "bedwars.npc.items",
            Counter::Upgrades => "bedwars.npc.upgrades",
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Counter::Items => "bedwars.npc.items.prompt",
            Counter::Upgrades => "bedwars.npc.upgrades.prompt",
        }
    }

    pub fn too_far(self) -> &'static str {
        match self {
            Counter::Items => "bedwars.command.too_far",
            Counter::Upgrades => "bedwars.command.too_far_upgrades",
        }
    }

    /// The colour of its name and of its mark.
    pub fn colour(self) -> u32 {
        match self {
            Counter::Items => 0xFFC14D,
            Counter::Upgrades => 0x7FE8FF,
        }
    }
}

impl Ware {
    /// The keeper who sells it: the upgrades and the traps at the keeper of the upgrades, the
    /// rest at the shopkeeper.
    pub fn counter(self) -> Counter {
        Counter::of_tab(self.tab())
    }
}

/// How the last blow that counts was dealt: a strike, an arrow, a fireball or a TNT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    #[default]
    Melee,
    Bow,
    Fireball,
    Tnt,
}

/// How a player died, for the wording of the line of the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Death {
    Melee,
    Bow,
    Fireball,
    Tnt,
    /// Knocked into the void by a player.
    VoidBy,
    /// Into the void alone.
    Void,
    /// Any other death with nobody to credit: a fall, mostly.
    Fall,
}

/// The wordings of each kind of death in the language files: `bedwars.death.<set>.1` to `.4`.
pub const WORDINGS: u64 = 4;

/// The key of the chat line's tail of a final kill (`{2}` of a death's wording).
pub const FINAL_TAG: &str = "bedwars.death.final";

impl Death {
    /// The death credited to a killer, by how its blow was dealt (`None`: nobody to credit), and
    /// whether the player fell into the void.
    pub fn of(credited: Option<Cause>, fell: bool) -> Death {
        match (credited, fell) {
            (Some(_), true) => Death::VoidBy,
            (None, true) => Death::Void,
            (None, false) => Death::Fall,
            (Some(Cause::Melee), false) => Death::Melee,
            (Some(Cause::Bow), false) => Death::Bow,
            (Some(Cause::Fireball), false) => Death::Fireball,
            (Some(Cause::Tnt), false) => Death::Tnt,
        }
    }

    pub const ALL: [Death; 7] = [
        Death::Melee,
        Death::Bow,
        Death::Fireball,
        Death::Tnt,
        Death::VoidBy,
        Death::Void,
        Death::Fall,
    ];

    fn set(self) -> &'static str {
        match self {
            Death::Melee => "melee",
            Death::Bow => "bow",
            Death::Fireball => "fireball",
            Death::Tnt => "tnt",
            Death::VoidBy => "void_by",
            Death::Void => "void",
            Death::Fall => "fall",
        }
    }

    /// The key of one of its wordings, drawn from `seed`: `{0}` the victim, `{1}` the killer,
    /// `{2}` the tail of a final kill ([`FINAL_TAG`]) or nothing.
    pub fn key(self, seed: u64) -> String {
        format!("bedwars.death.{}.{}", self.set(), 1 + mix(seed) % WORDINGS)
    }
}

/// A number from `seed`, the same for the same seed (splitmix64).
pub fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// How near the pad of its forge a teammate stands to get a copy of what another picks up there.
pub const SHARE_REACH: f32 = 2.0;

/// The forge's iron and gold shared, as Hypixel's: `gains` what each teammate on the pad picked
/// up since the last look; each gets a copy of what the others picked up.
pub fn shares(gains: &[u32]) -> Vec<u32> {
    let all: u32 = gains.iter().sum();
    gains.iter().map(|&mine| all - mine).collect()
}

/// The arrow toward `to` for a player at `from` looking along `look` (a direction, its height
/// ignored): ahead, then a step of 45° at a time clockwise. The pixel font has no arrows, hence
/// the letters.
pub const ARROWS: [&str; 8] = ["^", "^>", ">", "v>", "v", "<v", "<", "<^"];

pub fn arrow(look: [f32; 3], from: [f32; 3], to: [f32; 3]) -> &'static str {
    let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
    let (fx, fz) = (look[0], look[2]);
    // the right hand of a look toward -z is +x
    let ahead = dx * fx + dz * fz;
    let right = -dx * fz + dz * fx;
    if ahead == 0.0 && right == 0.0 || !(ahead.is_finite() && right.is_finite()) {
        return ARROWS[0];
    }
    let angle = right.atan2(ahead).to_degrees();
    let sector = (angle / 45.0).round() as i32;
    ARROWS[sector.rem_euclid(8) as usize]
}

/// The label of a forge at its level of the upgrade Forge: its title (a key and its tier) and
/// what it drops.
pub fn forge_label(level: u8) -> (&'static str, &'static str, &'static str) {
    let title = if level == 0 {
        "bedwars.label.forge"
    } else {
        "bedwars.label.forge_tier"
    };
    let drops = if level >= 3 {
        "bedwars.label.forge.crystals"
    } else {
        "bedwars.label.forge.drops"
    };
    (title, roman(u32::from(level)), drops)
}

/// The height over its drops of the label of a generator of diamonds or of crystals, `secs`
/// into the round: it bobs, a step up and down each second, as its block would turn.
pub fn bob(secs: u64) -> f32 {
    const STEPS: [f32; 4] = [2.5, 2.65, 2.8, 2.65];
    STEPS[(secs % 4) as usize]
}

/// A sound of a sequence: `delay` ticks after its start, a file of `assets/sounds`, its volume
/// and its pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub delay: u64,
    pub sound: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

const fn note(delay: u64, sound: &'static str, volume: f32, pitch: f32) -> Note {
    Note {
        delay,
        sound,
        volume,
        pitch,
    }
}

/// To the team whose bed is broken: a cry, a crack of thunder, and a low toll.
pub const BED_LOST: [Note; 4] = [
    note(0, "mob/ember_mother/cry2", 1.0, 1.0),
    note(4, "weather/thunder_near2", 1.0, 1.0),
    note(12, "ui/boss_bar", 1.0, 0.6),
    note(22, "ui/boss_bar", 0.8, 0.5),
];

/// To its breaker: a fanfare.
pub const BED_BROKEN: [Note; 2] = [
    note(0, "ui/achievement", 1.0, 1.2),
    note(6, "player/level_up", 0.8, 1.0),
];

/// To the winners: the fanfare of a victory, then the whistle and the bursts of fireworks (the
/// mods draw no particles: the sounds alone).
pub const VICTORY: [Note; 9] = [
    note(0, "ui/victory", 1.0, 1.0),
    note(10, "player/rocket_ignite", 0.7, 1.4),
    note(22, "tnt/explode", 0.35, 1.8),
    note(26, "player/rocket_ignite", 0.6, 1.6),
    note(36, "tnt/explode", 0.3, 2.0),
    note(40, "tnt/explode", 0.3, 1.7),
    note(46, "player/rocket_ignite", 0.6, 1.3),
    note(58, "tnt/explode", 0.35, 1.9),
    note(64, "player/level_up", 0.8, 1.2),
];

/// To the others: a low toll.
pub const DEFEAT: [Note; 3] = [
    note(0, "ui/boss_bar", 1.0, 0.7),
    note(10, "weather/thunder_far1", 0.8, 0.8),
    note(20, "ui/boss_bar", 0.8, 0.5),
];

/// The seconds a teammate is tracked again after another line of the action bar, so that the
/// tracker does not hide it.
pub const BAR_QUIET_TICKS: u64 = 3 * TICKS_PER_SECOND;

/// The players named on the chat at the end, best first: the three with the most kills (final
/// kills counted), `scores` each player's (kills, final kills), those with none left out.
pub fn top_killers(scores: &[(u32, u32)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len())
        .filter(|&i| scores[i].0 + scores[i].1 > 0)
        .collect();
    order.sort_by_key(|&i| {
        (
            std::cmp::Reverse(scores[i].0 + scores[i].1),
            std::cmp::Reverse(scores[i].1),
            i,
        )
    });
    order.truncate(3);
    order
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::{Resource, Tab, WARES};

    #[test]
    fn upgrades_and_traps_sit_with_their_keeper_and_every_ware_with_one() {
        let items = Counter::Items.tabs();
        let team = Counter::Upgrades.tabs();
        assert_eq!(items[0], Tab::Quick);
        assert_eq!(team, [Tab::Upgrades, Tab::Traps]);
        assert!(items.iter().all(|tab| !team.contains(tab)));
        assert_eq!(items.len() + team.len(), Tab::ALL.len());
        for counter in Counter::ALL {
            assert!(counter.tabs().len() <= 8, "a shop shows 8 tabs at most");
        }
        for ware in WARES {
            let tabs = ware.counter().tabs();
            assert!(tabs.contains(&ware.tab()), "{ware:?}");
            // the upgrades are paid in diamonds, the items never are
            let offer = ware.offer(&Default::default());
            let diamonds = offer.cost.0 == Resource::Diamond;
            assert_eq!(diamonds, ware.counter() == Counter::Upgrades, "{ware:?}");
        }
        assert_eq!(Ware::Sharpness.counter(), Counter::Upgrades);
        assert_eq!(Ware::Alarm.tab(), Tab::Traps);
        assert_eq!(Ware::Wool.counter(), Counter::Items);
    }

    #[test]
    fn a_death_is_worded_by_its_cause_at_random_among_four() {
        assert_eq!(Death::of(Some(Cause::Bow), false), Death::Bow);
        assert_eq!(Death::of(Some(Cause::Tnt), true), Death::VoidBy);
        assert_eq!(Death::of(None, true), Death::Void);
        assert_eq!(Death::of(None, false), Death::Fall);
        assert_eq!(Death::of(Some(Cause::Fireball), false), Death::Fireball);
        for death in Death::ALL {
            let keys: HashSet<String> = (0..200).map(|seed| death.key(seed)).collect();
            assert_eq!(keys.len() as u64, WORDINGS, "{death:?}: {keys:?}");
            for key in keys {
                assert!(key.starts_with("bedwars.death."), "{key}");
            }
        }
    }

    #[test]
    fn what_one_picks_up_on_the_forge_the_others_on_it_get_too() {
        assert_eq!(shares(&[3]), [0]);
        assert_eq!(shares(&[2, 0]), [0, 2]);
        assert_eq!(shares(&[1, 2, 0]), [2, 1, 3]);
        assert!(shares(&[]).is_empty());
    }

    #[test]
    fn the_arrow_points_to_the_teammate_from_where_one_looks() {
        let north = [0.0, 0.0, -1.0];
        let at = [0.0, 65.0, 0.0];
        assert_eq!(arrow(north, at, [0.0, 65.0, -10.0]), "^");
        assert_eq!(arrow(north, at, [10.0, 65.0, 0.0]), ">");
        assert_eq!(arrow(north, at, [-10.0, 65.0, 0.0]), "<");
        assert_eq!(arrow(north, at, [0.0, 65.0, 10.0]), "v");
        assert_eq!(arrow(north, at, [7.0, 65.0, -7.0]), "^>");
        assert_eq!(arrow(north, at, [-7.0, 65.0, 7.0]), "<v");
        // looking east, the north is on the left
        let east = [1.0, 0.3, 0.0];
        assert_eq!(arrow(east, at, [0.0, 65.0, -10.0]), "<");
        assert_eq!(arrow(east, at, [10.0, 70.0, 0.0]), "^");
        // on the same spot, or a look that is no direction
        assert_eq!(arrow(north, at, at), "^");
        assert_eq!(arrow([f32::NAN; 3], at, [1.0, 65.0, 0.0]), "^");
    }

    #[test]
    fn a_forge_is_labelled_with_its_tier_and_its_drops() {
        assert_eq!(
            forge_label(0),
            ("bedwars.label.forge", "", "bedwars.label.forge.drops")
        );
        assert_eq!(
            forge_label(2),
            (
                "bedwars.label.forge_tier",
                "II",
                "bedwars.label.forge.drops"
            )
        );
        assert_eq!(forge_label(3).2, "bedwars.label.forge.crystals");
        let heights: HashSet<u32> = (0..8).map(|s| (bob(s) * 100.0) as u32).collect();
        assert!(heights.len() >= 3, "the label bobs");
    }

    #[test]
    fn the_sequences_play_files_of_the_game_in_order() {
        let sounds = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../assets/sounds");
        for notes in [&BED_LOST[..], &BED_BROKEN, &VICTORY, &DEFEAT] {
            assert_eq!(notes[0].delay, 0);
            assert!(notes.windows(2).all(|w| w[0].delay <= w[1].delay));
            for n in notes {
                let file = format!("{sounds}/{}.ogg", n.sound);
                assert!(std::path::Path::new(&file).is_file(), "{file}");
                assert!((0.0..=1.0).contains(&n.volume) && (0.5..=2.0).contains(&n.pitch));
            }
        }
    }

    #[test]
    fn the_end_names_the_three_best_killers() {
        let scores = [(1, 0), (0, 0), (3, 1), (2, 2), (0, 1)];
        // ties go to the final kills
        assert_eq!(top_killers(&scores), [3, 2, 4]);
        assert!(top_killers(&[(0, 0)]).is_empty());
    }

    /// Every key of the texts of this module, and its wordings, in both languages.
    #[test]
    fn every_text_is_in_english_and_in_french() {
        let mut keys: Vec<String> = Vec::new();
        for counter in Counter::ALL {
            keys.extend(
                [
                    counter.title(),
                    counter.name(),
                    counter.prompt(),
                    counter.too_far(),
                ]
                .map(str::to_string),
            );
            for tab in counter.tabs() {
                keys.push(tab.key().to_string());
            }
        }
        for death in Death::ALL {
            let mut seen: HashSet<String> = HashSet::new();
            for seed in 0..200 {
                seen.insert(death.key(seed));
            }
            keys.extend(seen);
        }
        keys.push(FINAL_TAG.to_string());
        for level in 0..4 {
            let (title, _, drops) = forge_label(level);
            keys.extend([title, drops].map(str::to_string));
        }
        for extra in [
            "bedwars.label.next",
            "bedwars.npc.hint",
            "bedwars.track",
            "bedwars.respawned",
            "bedwars.respawned.sub",
            "bedwars.bed.yours.by",
            "bedwars.bed.yours.gone",
            "bedwars.chat.bed",
            "bedwars.chat.team_out",
            "bedwars.kill_count",
            "bedwars.final_count",
            "bedwars.end.victory",
            "bedwars.end.victory.sub",
            "bedwars.end.over",
            "bedwars.end.over.sub",
            "bedwars.end.draw.sub",
            "bedwars.end.winner",
            "bedwars.end.killer1",
            "bedwars.end.killer2",
            "bedwars.end.killer3",
            "bedwars.end.rule",
        ] {
            keys.push(extra.to_string());
        }
        for lang in ["en", "fr"] {
            let path = format!("{}/../../../../assets/lang/{lang}.ron", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(&path).expect("the language file");
            for key in &keys {
                assert!(text.contains(&format!("\"{key}\":")), "{lang}: {key}");
            }
        }
    }
}
