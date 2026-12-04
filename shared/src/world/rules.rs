//! The rules of a world (`WorldRules`): what the server lets happen in it by itself. A mod of
//! the official network sets them for its map (no hunger in the lobby, no item dropped in a
//! game); an operator with `/gamerule`. They are not saved: a server starts with the defaults,
//! which are the game as it always was.

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// What the server lets happen in the world. Each rule on is the game as it always was; a rule
/// off takes something away.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The day goes by: off, the time of day stands still, for the server and the clients.
    pub daylight_cycle: bool,
    /// The weather changes by itself: off, it stays as it is (`/weather` still sets it).
    pub weather: bool,
    /// The players may glide on an elytra (`players::movement`): off, the wings no longer open
    /// and a glide folds them, as in the arena of a minigame.
    pub gliding: bool,
    /// The players may throw the hook of a chain grapple (`players::grapple`): off, it is not
    /// thrown and a chain is let go.
    pub grappling: bool,
    /// The players may hang from the ziplines (`players::zipline`): off, a cable is not caught
    /// and a rider lets go.
    pub ziplining: bool,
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
            daylight_cycle: true,
            weather: true,
            gliding: true,
            grappling: true,
            ziplining: true,
        }
    }
}

impl WorldRules {
    /// The names of the rules, as `/gamerule` and the mods write them.
    pub const NAMES: [&'static str; 11] = [
        "pvp",
        "hunger",
        "mob_spawning",
        "natural_regen",
        "fall_damage",
        "item_drops",
        "daylight_cycle",
        "weather",
        "gliding",
        "grappling",
        "ziplining",
    ];

    /// The rule named `name`, for reading and writing.
    fn rule_mut(&mut self, name: &str) -> Option<&mut bool> {
        Some(match name {
            "pvp" => &mut self.pvp,
            "hunger" => &mut self.hunger,
            "mob_spawning" => &mut self.mob_spawning,
            "natural_regen" => &mut self.natural_regen,
            "fall_damage" => &mut self.fall_damage,
            "item_drops" => &mut self.item_drops,
            "daylight_cycle" => &mut self.daylight_cycle,
            "weather" => &mut self.weather,
            "gliding" => &mut self.gliding,
            "grappling" => &mut self.grappling,
            "ziplining" => &mut self.ziplining,
            _ => return None,
        })
    }

    /// The value of the rule `name`, `None` for a name of no rule.
    pub fn get(&self, name: &str) -> Option<bool> {
        let mut rules = *self;
        rules.rule_mut(name).map(|rule| *rule)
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
    fn every_rule_is_on_by_default_and_set_by_its_name() {
        let mut rules = WorldRules::default();
        for name in WorldRules::NAMES {
            assert_eq!(rules.get(name), Some(true), "{name}");
            assert!(rules.set(name, false));
            assert_eq!(rules.get(name), Some(false), "{name}");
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
                daylight_cycle: false,
                weather: false,
                gliding: false,
                grappling: false,
                ziplining: false,
            }
        );
        assert!(!rules.set("keep_inventory", true));
        assert_eq!(rules.get("keep_inventory"), None);
    }
}
