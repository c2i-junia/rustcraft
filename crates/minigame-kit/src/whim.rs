//! The whim of the week of the network (`Caprices de la semaine`), as the kit plays it: the hub
//! names one each week (`network.whim`), with the games it plays in; in a round of one of them,
//! the kit adds its rule to the intro card and applies it. A game has nothing to do.
//!
//! - `night`: the round is played at midnight, from its intro; the next round without it goes
//!   back to the morning of a new world.
//! - `swift`: every participant runs faster (Swiftness II) from the start of the round, and
//!   again after each respawn.
//! - `leap`: every participant jumps higher (Jump Boost II), likewise.
//!
//! The effects end with the round. A whim the kit does not know plays nowhere.

use rustcraft_modapi::client::IntroRule;
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::PlayerId;

use crate::host::Host;

/// Midnight, and the morning a new world starts at (`shared::NEW_WORLD_TIME`), in ticks of a
/// day as `world.set-time-of-day` takes them.
pub const MIDNIGHT: u32 = 6_000;
pub const MORNING: u32 = 13_500;
/// How long the effect of a whim lasts: as long as a call allows, an hour, longer than a round.
const EFFECT_TICKS: u32 = 72_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whim {
    Night,
    Swift,
    Leap,
}

impl Whim {
    /// The whim of the id `id`, if the kit knows it.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            "night" => Some(Whim::Night),
            "swift" => Some(Whim::Swift),
            "leap" => Some(Whim::Leap),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Whim::Night => "night",
            Whim::Swift => "swift",
            Whim::Leap => "leap",
        }
    }

    /// Its line on the intro card: `whim.<id>.rule`, after the icon of an item.
    pub fn rule(self) -> IntroRule {
        let icon = match self {
            Whim::Night => "black_wool",
            Whim::Swift => "feather",
            Whim::Leap => "leather_boots",
        };
        IntroRule {
            icon: icon.to_string(),
            text: format!("whim.{}.rule", self.id()),
        }
    }

    /// The effect it gives every participant, if any.
    fn effect(self) -> Option<Effect> {
        match self {
            Whim::Night => None,
            Whim::Swift => Some(Effect::Swiftness),
            Whim::Leap => Some(Effect::JumpBoost),
        }
    }

    /// Gives `player` its effect, at the start of the round or once respawned.
    pub fn apply(self, host: &mut dyn Host, player: PlayerId) {
        if let Some(effect) = self.effect() {
            host.add_effect(player, effect, 2, EFFECT_TICKS);
        }
    }

    /// Whether the effects of the round are to be taken away at its end.
    pub fn has_effect(self) -> bool {
        self.effect().is_some()
    }
}
