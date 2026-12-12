//! The rules of a world (`WorldRules`): what the server lets happen in it by itself. A mod of
//! the official network sets them for its map (no hunger in the lobby, no item dropped in a
//! game); an operator with `/gamerule`. They are not saved: a server starts with the defaults,
//! which are the game as it always was, but for the way the players fight (`combat`), which is
//! crossing blades unless a server asks for the classic one.

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// What the server lets happen in the world. Each rule on is the game as it always was; a rule
/// off takes something away. But `keep_inventory`, off by default as in the game it names.
///
/// A rule a saved manifest leaves out (`WorldManifest::rules`, written by an older game) takes its
/// default.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldRules {
    /// The players may hurt each other, by their blows and their arrows (`server::mob::combat`):
    /// off, they pass through each other's.
    pub pvp: bool,
    /// The players get hungry: off, their food stays full and nothing tires them.
    pub hunger: bool,
    /// The mobs come by themselves: off, no hostile spawns, no herd comes back and the
    /// animals of the chunks made are not born; spawn eggs and mods still make mobs.
    pub mob_spawning: bool,
    /// The health of the players comes back by itself, with their food: off, only potions,
    /// effects and mods heal them.
    pub natural_regen: bool,
    /// A fall hurts.
    pub fall_damage: bool,
    /// What is broken or killed drops its items and its experience, and a dead player its
    /// inventory: off, nothing falls to the ground, and the dead keep their inventory. What a
    /// player throws still falls.
    pub item_drops: bool,
    /// A dead player keeps its inventory and its experience (`DroppedItems::keep_inventory`):
    /// off by default, the dead drop them. What is broken or killed still drops.
    pub keep_inventory: bool,
    /// The day goes by: off, the time of day stands still, for the server and the clients.
    pub daylight_cycle: bool,
    /// The weather changes by itself: off, it stays as it is (`/weather` still sets it).
    pub weather: bool,
    // The rules of the moves (`MoveRules`), one per family: what a Le Brasier kit or a mod
    // forbids its players, which the shared simulation then never does for client or server.
    /// The players may slide, long jump out of a slide and roll out of a hard landing
    /// (`players::movement`): off, sneak only sneaks. The momentum itself stays.
    pub sliding: bool,
    /// The players climb onto a ledge they run or jump into (`movement::start_mantle`): off,
    /// a ledge too high to step on stops them.
    pub mantling: bool,
    /// The players kick off a wall with a jump in the air (`movement::wall_kick`).
    pub wall_kicking: bool,
    /// The players may glide on wings (`players::movement`): off, the wings no longer open
    /// and a glide folds them, as in the arena of a minigame.
    pub gliding: bool,
    /// The wings' powers: the flaps, the Storm Wings' dash and the Veil Wings' hover
    /// (`players::wings`), and the wingbeats of a flying mount (`players::riding`). Off, the
    /// wings only glide, and a flying mount glides down.
    pub flapping: bool,
    /// The players may throw the hook of a chain grapple or a light tether (`players::grapple`):
    /// off, it is not thrown and a chain is let go.
    pub grappling: bool,
    /// The players may hang from the ziplines (`players::zipline`): off, a cable is not caught
    /// and a rider lets go.
    pub ziplining: bool,
    /// The bounce mushrooms throw the players back up (`movement::bounce`): off, their caps
    /// only take the fall.
    pub bouncing: bool,
    /// The players may cast the passage spells of the ether runes (`players::ether`): the ether
    /// step, the rising column and the ether bridge. Off, no rune is cast; a column or a bridge
    /// already cast runs its course.
    pub blinking: bool,
    /// The players may climb any wall with the ice axes worn (`players::ice_axes`): off,
    /// the axes do not bite and a climber lets go.
    pub climbing: bool,
    /// A blast breaks the blocks around it (`world::explosion`): off, it still hurts and throws,
    /// and lights the TNT around, but breaks nothing else.
    pub blast_breaking: bool,
    /// The giants break the blocks they tread on and go through (`server::mob::giants`): off,
    /// they walk over the world and leave it as it was.
    pub giant_breaking: bool,
    /// The drills dig (`world::power::drill`): off, a drill asks for no power and digs nothing,
    /// and says the rule forbids it.
    pub drilling: bool,
    /// The players may throw the rift pearls (`world::pearl`): off, a right click with one
    /// throws nothing; a pearl already in flight still lands.
    pub rift_pearls: bool,
    /// The players may jump once more in the air with the Gust Anklet worn
    /// (`players::air_moves`): off, a press of jump in the air jumps no more.
    pub air_jumping: bool,
    /// The players may thrust with the Rocket Boots worn (`players::air_moves`): off, a held
    /// jump in the air pushes nothing.
    pub rocketing: bool,
    /// The players may fall slowly with the Down Cape worn (`players::air_moves`): off, a held
    /// jump falling holds nothing.
    pub slow_falling: bool,
    /// The players may charge a jump with the Spring Soles worn (`players::air_moves`): off, a
    /// jump out of a held sneak is a plain one, and a bounce is not raised.
    pub charged_jumping: bool,
    /// The players may slam with the Anvil Heels worn (`players::air_moves`): off, a press of
    /// sneak in the air drops nothing.
    pub slamming: bool,
    /// The players may blow with the Gust Bellows worn (`players::air_moves`): off, a press of
    /// the key of the accessory blows nothing.
    pub gusting: bool,
    /// The players may dash with the Dash Bracer worn (`players::air_moves`): off, a press of the
    /// key of the accessory dashes nothing.
    pub dashing: bool,
    /// The players may print the shots of their cameras (`photos`): off, the server prints
    /// none, and the prints there are stay as they are.
    pub photography: bool,
    /// The players may thrust with the jetpack worn where they weigh little
    /// (`players::space_moves`): off, it pushes and brakes nothing.
    pub jetpacking: bool,
    /// The magnetic boots worn hold their wearer to what it drifts against
    /// (`players::space_moves`): off, they catch nothing and let go.
    pub magnetising: bool,
    /// The open air thins with height, and nobody breathes it in the void
    /// (`docs/rfcs/space-living.md`): off, the air is breathed everywhere, and a bed works
    /// anywhere.
    pub vacuum: bool,
    /// The points of health a rift pearl takes from its thrower where it lands
    /// (`pearl::PEARL_DAMAGE` by default).
    pub rift_pearl_damage: u32,
    /// How long a player waits between two rift pearls, in ticks
    /// (`pearl::PEARL_COOLDOWN_TICKS` by default).
    pub rift_pearl_cooldown: u32,
    /// How much a fall hurts, in percent of the points it takes by default
    /// (`game_mode::fall_damage`): 100 by default, more where a game wants its towers feared.
    /// The crash of a glider into a wall is left as it is.
    pub fall_damage_percent: u32,
    /// How the players fight with their weapons (`CombatStyle`): crossing blades by default.
    /// The server sets it on each player before each input (`Player::combat`), which the client
    /// predicts with.
    pub combat: CombatStyle,
}

/// How the players fight with their weapons, a rule of the world (`WorldRules::combat`), set by
/// its name (`CombatStyle::NAMES`). Both judge a blow on a player where its striker saw it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatStyle {
    /// The blows as they always were: hurried blows, jump crits, a moment untouchable after a
    /// hit, a knockback that overwrites the speed, a shield an axe knocks down.
    Classic,
    /// Crossing blades (`docs/rfcs/combat.md`): the duel's cadence, held blows, guard,
    /// posture and hitstun (`players::fencing`); the living knockback comes in a later lot.
    #[default]
    Crossed,
}

impl CombatStyle {
    /// The names of the styles, as `/gamerule combat` and the mods write them.
    pub const NAMES: [&'static str; 2] = ["classic", "crossed"];

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Crossed => "crossed",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "classic" => Some(Self::Classic),
            "crossed" => Some(Self::Crossed),
            _ => None,
        }
    }
}

/// The moves a world forbids its players, from its rules (`WorldRules::forbidden_moves`): the
/// server sets them on each player before each input (`Player::forbidden_moves`), and they are
/// part of the `MovementState`, so that the client's prediction forbids the same. All allowed
/// by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForbiddenMoves {
    /// The slide, the long jump and the roll (`WorldRules::sliding` off).
    pub sliding: bool,
    pub mantling: bool,
    pub wall_kicking: bool,
    pub gliding: bool,
    /// The flaps, the dash, the hover and a flying mount's wingbeats (`WorldRules::flapping`
    /// off).
    pub flapping: bool,
    pub grappling: bool,
    pub ziplining: bool,
    pub bouncing: bool,
    /// The ether runes (`WorldRules::blinking` off).
    pub blinking: bool,
    /// The ice axes (`WorldRules::climbing` off).
    pub climbing: bool,
    /// The rift pearls (`WorldRules::rift_pearls` off).
    pub rift_pearls: bool,
    /// The air jump of the Gust Anklet (`WorldRules::air_jumping` off).
    pub air_jumping: bool,
    /// The thrust of the Rocket Boots (`WorldRules::rocketing` off).
    pub rocketing: bool,
    /// The slow fall of the Down Cape (`WorldRules::slow_falling` off).
    pub slow_falling: bool,
    /// The charged jump of the Spring Soles (`WorldRules::charged_jumping` off).
    pub charged_jumping: bool,
    /// The slam of the Anvil Heels (`WorldRules::slamming` off).
    pub slamming: bool,
    /// The gust of the Gust Bellows (`WorldRules::gusting` off).
    pub gusting: bool,
    /// The dash of the Dash Bracer (`WorldRules::dashing` off).
    pub dashing: bool,
    /// The thrust and the dampeners of the jetpack (`WorldRules::jetpacking` off).
    pub jetpacking: bool,
    /// The hold of the magnetic boots (`WorldRules::magnetising` off).
    pub magnetising: bool,
}

impl Default for WorldRules {
    fn default() -> Self {
        Self {
            pvp: true,
            hunger: true,
            mob_spawning: true,
            natural_regen: true,
            fall_damage: true,
            item_drops: true,
            keep_inventory: false,
            daylight_cycle: true,
            weather: true,
            sliding: true,
            mantling: true,
            wall_kicking: true,
            gliding: true,
            flapping: true,
            grappling: true,
            ziplining: true,
            bouncing: true,
            blinking: true,
            climbing: true,
            blast_breaking: true,
            giant_breaking: true,
            drilling: true,
            rift_pearls: true,
            air_jumping: true,
            rocketing: true,
            slow_falling: true,
            charged_jumping: true,
            slamming: true,
            gusting: true,
            dashing: true,
            photography: true,
            jetpacking: true,
            magnetising: true,
            vacuum: true,
            rift_pearl_damage: super::pearl::PEARL_DAMAGE,
            rift_pearl_cooldown: super::pearl::PEARL_COOLDOWN_TICKS,
            fall_damage_percent: 100,
            combat: CombatStyle::default(),
        }
    }
}

impl WorldRules {
    /// The names of the rules, as `/gamerule` and the mods write them.
    pub const NAMES: [&'static str; 34] = [
        "pvp",
        "hunger",
        "mob_spawning",
        "natural_regen",
        "fall_damage",
        "item_drops",
        "keep_inventory",
        "daylight_cycle",
        "weather",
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
        "blast_breaking",
        "giant_breaking",
        "drilling",
        "rift_pearls",
        "air_jumping",
        "rocketing",
        "slow_falling",
        "charged_jumping",
        "slamming",
        "gusting",
        "dashing",
        "photography",
        "jetpacking",
        "magnetising",
        "vacuum",
    ];

    /// The names of the rules that hold a number, as the mods write them (`get_number`).
    pub const NUMBER_NAMES: [&'static str; 3] = [
        "rift_pearl_damage",
        "rift_pearl_cooldown",
        "fall_damage_percent",
    ];

    /// The names of the rules that hold one of a few words, as the mods write them
    /// (`get_choice`), and `/gamerule` with one of the words (`choices`).
    pub const CHOICE_NAMES: [&'static str; 1] = ["combat"];

    /// Every name `/gamerule` takes: the switches (`NAMES`), then the rules of a few words
    /// (`CHOICE_NAMES`).
    pub const COMMAND_NAMES: [&'static str; 35] = {
        let mut names = [""; 35];
        let mut i = 0;
        while i < Self::NAMES.len() {
            names[i] = Self::NAMES[i];
            i += 1;
        }
        names[i] = Self::CHOICE_NAMES[0];
        names
    };

    /// The words of the rule `name` that holds one of a few, `None` for a name of no such rule.
    pub fn choices(name: &str) -> Option<&'static [&'static str]> {
        match name {
            "combat" => Some(&CombatStyle::NAMES),
            _ => None,
        }
    }

    /// The word of the rule `name` that holds one of a few, `None` for a name of no such rule.
    pub fn get_choice(&self, name: &str) -> Option<&'static str> {
        match name {
            "combat" => Some(self.combat.name()),
            _ => None,
        }
    }

    /// Sets the rule `name` that holds one of a few words to `value`. Returns whether `name` is
    /// such a rule and `value` one of its words.
    pub fn set_choice(&mut self, name: &str, value: &str) -> bool {
        match (name, CombatStyle::from_name(value)) {
            ("combat", Some(style)) => {
                self.combat = style;
                true
            }
            _ => false,
        }
    }

    /// The names of the rules of the moves (`ForbiddenMoves`), one per family, as `NAMES`
    /// spells them.
    pub const MOVE_NAMES: [&'static str; 20] = [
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

    /// The moves these rules forbid.
    pub fn forbidden_moves(&self) -> ForbiddenMoves {
        ForbiddenMoves {
            sliding: !self.sliding,
            mantling: !self.mantling,
            wall_kicking: !self.wall_kicking,
            gliding: !self.gliding,
            flapping: !self.flapping,
            grappling: !self.grappling,
            ziplining: !self.ziplining,
            bouncing: !self.bouncing,
            blinking: !self.blinking,
            climbing: !self.climbing,
            rift_pearls: !self.rift_pearls,
            air_jumping: !self.air_jumping,
            rocketing: !self.rocketing,
            slow_falling: !self.slow_falling,
            charged_jumping: !self.charged_jumping,
            slamming: !self.slamming,
            gusting: !self.gusting,
            dashing: !self.dashing,
            jetpacking: !self.jetpacking,
            magnetising: !self.magnetising,
        }
    }

    /// The rule named `name`, for reading and writing.
    fn rule_mut(&mut self, name: &str) -> Option<&mut bool> {
        Some(match name {
            "pvp" => &mut self.pvp,
            "hunger" => &mut self.hunger,
            "mob_spawning" => &mut self.mob_spawning,
            "natural_regen" => &mut self.natural_regen,
            "fall_damage" => &mut self.fall_damage,
            "item_drops" => &mut self.item_drops,
            "keep_inventory" => &mut self.keep_inventory,
            "daylight_cycle" => &mut self.daylight_cycle,
            "weather" => &mut self.weather,
            "sliding" => &mut self.sliding,
            "mantling" => &mut self.mantling,
            "wall_kicking" => &mut self.wall_kicking,
            "gliding" => &mut self.gliding,
            "flapping" => &mut self.flapping,
            "grappling" => &mut self.grappling,
            "ziplining" => &mut self.ziplining,
            "bouncing" => &mut self.bouncing,
            "blinking" => &mut self.blinking,
            "climbing" => &mut self.climbing,
            "blast_breaking" => &mut self.blast_breaking,
            "giant_breaking" => &mut self.giant_breaking,
            "drilling" => &mut self.drilling,
            "rift_pearls" => &mut self.rift_pearls,
            "air_jumping" => &mut self.air_jumping,
            "rocketing" => &mut self.rocketing,
            "slow_falling" => &mut self.slow_falling,
            "charged_jumping" => &mut self.charged_jumping,
            "slamming" => &mut self.slamming,
            "gusting" => &mut self.gusting,
            "dashing" => &mut self.dashing,
            "photography" => &mut self.photography,
            "jetpacking" => &mut self.jetpacking,
            "magnetising" => &mut self.magnetising,
            "vacuum" => &mut self.vacuum,
            _ => return None,
        })
    }

    /// The points a fall that hurts `damage` by default takes under `fall_damage_percent`,
    /// rounded to the nearest: a fall that hurts keeps hurting at least a point, unless the rule
    /// is 0.
    pub fn fall_hurt(&self, damage: u32) -> u32 {
        let scaled = (u64::from(damage) * u64::from(self.fall_damage_percent) + 50) / 100;
        let scaled = u32::try_from(scaled).unwrap_or(u32::MAX);
        if damage > 0 && self.fall_damage_percent > 0 {
            scaled.max(1)
        } else {
            scaled
        }
    }

    /// The rule named `name` that holds a number, for reading and writing.
    fn number_mut(&mut self, name: &str) -> Option<&mut u32> {
        Some(match name {
            "rift_pearl_damage" => &mut self.rift_pearl_damage,
            "rift_pearl_cooldown" => &mut self.rift_pearl_cooldown,
            "fall_damage_percent" => &mut self.fall_damage_percent,
            _ => return None,
        })
    }

    /// The value of the rule `name` that holds a number, `None` for a name of no such rule.
    pub fn get_number(&self, name: &str) -> Option<u32> {
        let mut rules = *self;
        rules.number_mut(name).map(|rule| *rule)
    }

    /// Sets the rule `name` that holds a number to `value`. Returns whether `name` is such a
    /// rule.
    pub fn set_number(&mut self, name: &str, value: u32) -> bool {
        match self.number_mut(name) {
            Some(rule) => {
                *rule = value;
                true
            }
            None => false,
        }
    }

    /// The value of the rule `name`, `None` for a name of no rule.
    pub fn get(&self, name: &str) -> Option<bool> {
        let mut rules = *self;
        rules.rule_mut(name).map(|rule| *rule)
    }

    /// The value of the rule `name` of any kind, by any name `/gamerule` and the mods give it
    /// (`NAMES`, `NUMBER_NAMES`, `CHOICE_NAMES`), written as `set_by_name` reads it: `"true"`,
    /// `"5"`, `"classic"`. `None` for a name of no rule.
    pub fn get_by_name(&self, name: &str) -> Option<String> {
        self.get(name)
            .map(|value| value.to_string())
            .or_else(|| self.get_number(name).map(|value| value.to_string()))
            .or_else(|| self.get_choice(name).map(str::to_string))
    }

    /// Sets the rule `name` of any kind to `value`, as `get_by_name` writes it: `"true"` or
    /// `"false"` for a switch, a whole number for a number, one of its words for a choice.
    /// Fails, changing nothing, for a name of no rule or a value the rule cannot take.
    pub fn set_by_name(&mut self, name: &str, value: &str) -> Result<(), String> {
        if self.get(name).is_some() {
            let value = value
                .parse::<bool>()
                .map_err(|_| format!("rule \"{name}\" is true or false, not \"{value}\""))?;
            self.set(name, value);
            Ok(())
        } else if self.get_number(name).is_some() {
            let value = value
                .parse::<u32>()
                .map_err(|_| format!("rule \"{name}\" is a whole number, not \"{value}\""))?;
            self.set_number(name, value);
            Ok(())
        } else if let Some(choices) = Self::choices(name) {
            if self.set_choice(name, value) {
                Ok(())
            } else {
                Err(format!(
                    "rule \"{name}\" is one of {}, not \"{value}\"",
                    choices.join(", ")
                ))
            }
        } else {
            Err(format!("no rule is named \"{name}\""))
        }
    }

    /// Sets the rule `name` to `value`. Returns whether `name` is a rule.
    pub fn set(&mut self, name: &str, value: bool) -> bool {
        match self.rule_mut(name) {
            Some(rule) => {
                *rule = value;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_but_keep_inventory_is_on_by_default_and_set_by_its_name() {
        let mut rules = WorldRules::default();
        for name in WorldRules::NAMES {
            let on = name != "keep_inventory";
            assert_eq!(rules.get(name), Some(on), "{name}");
            assert!(rules.set(name, !on));
            assert_eq!(rules.get(name), Some(!on), "{name}");
        }
        assert_eq!(
            rules,
            WorldRules {
                pvp: false,
                hunger: false,
                mob_spawning: false,
                natural_regen: false,
                fall_damage: false,
                item_drops: false,
                keep_inventory: true,
                daylight_cycle: false,
                weather: false,
                sliding: false,
                mantling: false,
                wall_kicking: false,
                gliding: false,
                flapping: false,
                grappling: false,
                ziplining: false,
                bouncing: false,
                blinking: false,
                climbing: false,
                blast_breaking: false,
                giant_breaking: false,
                drilling: false,
                rift_pearls: false,
                air_jumping: false,
                rocketing: false,
                slow_falling: false,
                charged_jumping: false,
                slamming: false,
                gusting: false,
                dashing: false,
                photography: false,
                jetpacking: false,
                magnetising: false,
                vacuum: false,
                ..WorldRules::default()
            }
        );
        assert!(!rules.set("keepInventory", true));
        // Every rule of the moves forbids its move, and only it
        assert_eq!(
            WorldRules::default().forbidden_moves(),
            ForbiddenMoves::default()
        );
        for name in WorldRules::MOVE_NAMES {
            assert!(WorldRules::NAMES.contains(&name), "{name}");
            let mut rules = WorldRules::default();
            rules.set(name, false);
            let forbidden = rules.forbidden_moves();
            let flags = [
                forbidden.sliding,
                forbidden.mantling,
                forbidden.wall_kicking,
                forbidden.gliding,
                forbidden.flapping,
                forbidden.grappling,
                forbidden.ziplining,
                forbidden.bouncing,
                forbidden.blinking,
                forbidden.climbing,
                forbidden.rift_pearls,
                forbidden.air_jumping,
                forbidden.rocketing,
                forbidden.slow_falling,
                forbidden.charged_jumping,
                forbidden.slamming,
                forbidden.gusting,
                forbidden.dashing,
                forbidden.jetpacking,
                forbidden.magnetising,
            ];
            assert_eq!(flags.iter().filter(|&&f| f).count(), 1, "{name}");
        }
        assert_eq!(rules.get("keepInventory"), None);
    }

    #[test]
    fn every_rule_is_read_and_set_by_its_name_as_a_word() {
        let mut rules = WorldRules::default();
        let all = WorldRules::NAMES
            .iter()
            .chain(&WorldRules::NUMBER_NAMES)
            .chain(&WorldRules::CHOICE_NAMES);
        for name in all {
            let value = rules.get_by_name(name).unwrap();
            rules.set_by_name(name, &value).unwrap();
        }
        assert_eq!(rules, WorldRules::default());
        rules.set_by_name("hunger", "false").unwrap();
        assert!(!rules.hunger);
        rules.set_by_name("rift_pearl_damage", "7").unwrap();
        assert_eq!(rules.get_by_name("rift_pearl_damage").as_deref(), Some("7"));
        rules.set_by_name("combat", "classic").unwrap();
        assert_eq!(rules.combat, CombatStyle::Classic);
        let before = rules;
        for (name, value) in [
            ("hunger", "no"),
            ("rift_pearl_damage", "-1"),
            ("combat", "fencing"),
            ("keepInventory", "true"),
        ] {
            let err = rules.set_by_name(name, value).unwrap_err();
            assert!(err.contains(name), "{err}");
        }
        assert_eq!(rules, before, "a refused value changes nothing");
        assert_eq!(rules.get_by_name("keepInventory"), None);
    }

    #[test]
    fn the_rules_that_hold_a_number_are_set_by_their_names() {
        let mut rules = WorldRules::default();
        for name in WorldRules::NUMBER_NAMES {
            assert!(
                rules.get_number(name).is_some_and(|value| value > 0),
                "{name}"
            );
            assert!(rules.set_number(name, 7));
            assert_eq!(rules.get_number(name), Some(7), "{name}");
            assert_eq!(rules.get(name), None, "{name} holds no switch");
        }
        assert_eq!(rules.rift_pearl_damage, 7);
        assert!(!rules.set_number("pvp", 1));
        assert_eq!(rules.get_number("pvp"), None);
    }

    #[test]
    fn a_fall_hurts_as_the_rule_says_and_a_fall_that_hurt_still_hurts() {
        let mut rules = WorldRules::default();
        for damage in 0..30 {
            assert_eq!(rules.fall_hurt(damage), damage, "the default is the game's");
        }
        rules.fall_damage_percent = rules.fall_damage_percent * 5 / 2;
        for damage in 1..30 {
            assert!(rules.fall_hurt(damage) > damage, "{damage}");
            assert!(rules.fall_hurt(damage + 1) >= rules.fall_hurt(damage));
        }
        assert_eq!(rules.fall_hurt(0), 0, "a safe fall stays safe");
        rules.fall_damage_percent = 10;
        assert!(rules.fall_hurt(1) >= 1, "softened, a fall still hurts");
        rules.fall_damage_percent = 0;
        assert_eq!(rules.fall_hurt(20), 0);
    }

    #[test]
    fn the_players_cross_blades_unless_the_combat_rule_is_set_classic() {
        let mut rules = WorldRules::default();
        assert_eq!(rules.combat, CombatStyle::Crossed);
        assert_eq!(rules.get_choice("combat"), Some("crossed"));
        assert!(rules.set_choice("combat", "classic"));
        assert_eq!(rules.combat, CombatStyle::Classic);
        assert_eq!(rules.get_choice("combat"), Some("classic"));
        // Neither a word of no style nor a rule of no words
        assert!(!rules.set_choice("combat", "true"));
        assert!(!rules.set_choice("pvp", "classic"));
        assert_eq!(rules.combat, CombatStyle::Classic);
        assert_eq!(rules.get_choice("pvp"), None);
        assert_eq!(rules.get("combat"), None);
        // The command takes every name, each once, and the words of each style
        for name in WorldRules::NAMES.iter().chain(&WorldRules::CHOICE_NAMES) {
            assert_eq!(
                WorldRules::COMMAND_NAMES
                    .iter()
                    .filter(|known| *known == name)
                    .count(),
                1,
                "{name}"
            );
        }
        assert_eq!(WorldRules::choices("combat"), Some(&CombatStyle::NAMES[..]));
        for name in CombatStyle::NAMES {
            assert_eq!(
                CombatStyle::from_name(name).map(CombatStyle::name),
                Some(name)
            );
        }
    }
}
