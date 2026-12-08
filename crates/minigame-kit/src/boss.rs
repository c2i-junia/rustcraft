//! A fight against a boss in an arena: [`Arena`] lays a saved map of the pack in the world and
//! puts it back as it was saved before each round, and [`BossFight`] follows a mob, its health
//! in a bar at the top of the screen of the players chosen, until it is beaten.
//!
//! ```ignore
//! // in `Game::reset`: the arena as it was saved, the boss of the last round gone
//! self.arena.lay(ctx.host)?;
//! if let Some(mut fight) = self.fight.take() { fight.end(ctx.host); }
//! // in `Game::on_start`: the players at the door, the boss at its mark
//! let door = self.arena.mark(ctx.host, "enter").unwrap();
//! let lair = self.arena.mark(ctx.host, "boss").unwrap();
//! self.fight = BossFight::spawn(ctx.host, self.kind, lair, lang("mob.Stumpling", &[]), BarColour::Braise);
//! // in `Game::on_tick`
//! if let Some(fight) = &mut self.fight {
//!     if fight.update(ctx.host, &ctx.participants()) == BossState::Beaten { self.won = true; }
//! }
//! ```

use rustcraft_modapi::client::{BossBar, BossColour};
use rustcraft_modapi::maps::PlacementId;
use rustcraft_modapi::{BlockPos, LangText, MobId, MobKind, PlayerId, Region, Vec3, AIR};
use serde::{Deserialize, Serialize};

use crate::host::Host;

/// A saved map of the pack (`maps/<name>.ron`) as the arena of a game: where it stands, and its
/// placement once laid. Kept in the game's state, so that a reload of the mod finds it placed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Arena {
    map: String,
    at: [i32; 3],
    turns: u8,
    placement: Option<PlacementId>,
}

impl Arena {
    /// The map `map` of the pack, its lowest corner at `at`, turned by `turns` quarter turns
    /// (0 to 3, a turn taking its north to the east), not laid yet.
    pub fn new(map: &str, at: BlockPos, turns: u8) -> Self {
        Self {
            map: map.to_string(),
            at: [at.x, at.y, at.z],
            turns,
            placement: None,
        }
    }

    /// Lays the arena in the world: places its map the first time, and after puts it back as
    /// it was saved, writing only the cells that changed. Its loaded chunks get it at once, the
    /// others once they load ([`Arena::is_laid`]). The cells written at once, or why it could
    /// not: a map the pack does not have, or the quota of the tick spent. A placement the
    /// server lost (it started again) is placed anew.
    pub fn lay(&mut self, host: &mut dyn Host) -> Result<u32, String> {
        if let Some(placement) = self.placement {
            if host.map_bounds(placement).is_some() {
                return host.reset_map(placement);
            }
        }
        let [x, y, z] = self.at;
        let placement = host.place_map(&self.map, BlockPos { x, y, z }, self.turns)?;
        self.placement = Some(placement);
        Ok(0)
    }

    /// Whether the arena stands whole in the world: laid, and every chunk of its box loaded
    /// since.
    pub fn is_laid(&self, host: &dyn Host) -> bool {
        self.placement
            .and_then(|placement| host.map_pending(placement))
            .is_some_and(|pending| pending == 0)
    }

    /// The feet of a player or a mob standing in the cell the map marks `name` (its middle, on
    /// its floor), turned with the arena; none before it is laid, or for a name of no mark.
    pub fn mark(&self, host: &dyn Host, name: &str) -> Option<Vec3> {
        let at = host.map_mark(self.placement?, name)?;
        Some(Vec3 {
            x: at.x as f32 + 0.5,
            y: at.y as f32,
            z: at.z as f32 + 0.5,
        })
    }

    /// Takes the arena out of the world: forgets its placement, so that the chunks that load
    /// stay without it, and fills its box with air where it is loaded. Laid again, it is placed
    /// anew. Returns the cells filled; a box of more than 32 768 cells is cleared a slab of x at
    /// a time, within `world::fill`'s limit of a call.
    pub fn clear(&mut self, host: &mut dyn Host) -> u32 {
        let Some(placement) = self.placement.take() else {
            return 0;
        };
        let bounds = host.map_bounds(placement);
        host.forget_map(placement);
        let Some(Region { min, max }) = bounds else {
            return 0;
        };
        let slab = (max.y - min.y + 1) * (max.z - min.z + 1);
        let step = (32_768 / slab.max(1)).max(1);
        let mut cleared = 0;
        let mut x = min.x;
        while x <= max.x {
            let to = (x + step - 1).min(max.x);
            let area = Region {
                min: BlockPos { x, ..min },
                max: BlockPos { x: to, ..max },
            };
            cleared += host.fill(area, AIR);
            x = to + 1;
        }
        cleared
    }

    /// Forgets the arena's placement and writes nothing: for a game that lays another map over
    /// the same box (a placement writes its air as air, so the new map takes the old one's
    /// place whole), where clearing the box first would only spend the quota of the tick.
    /// Laid again, it is placed anew.
    pub fn forget(&mut self, host: &mut dyn Host) {
        if let Some(placement) = self.placement.take() {
            host.forget_map(placement);
        }
    }

    /// The name of its map, `maps/<name>.ron` of the pack.
    pub fn map(&self) -> &str {
        &self.map
    }

    /// The box the arena fills in the world, once laid.
    pub fn bounds(&self, host: &dyn Host) -> Option<Region> {
        host.map_bounds(self.placement?)
    }

    /// Whether `at` is inside the box of the arena (its upper face included).
    pub fn contains(&self, host: &dyn Host, at: Vec3) -> bool {
        self.bounds(host).is_some_and(|Region { min, max }| {
            let inside =
                |value: f32, low: i32, high: i32| value >= low as f32 && value <= high as f32 + 1.0;
            inside(at.x, min.x, max.x) && inside(at.y, min.y, max.y) && inside(at.z, min.z, max.z)
        })
    }
}

/// The colour of the gauge of a boss bar.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarColour {
    /// The ember orange.
    Braise,
    /// The frost cyan.
    Givre,
    /// White.
    Neutral,
}

impl BarColour {
    fn of_api(self) -> BossColour {
        match self {
            Self::Braise => BossColour::Braise,
            Self::Givre => BossColour::Givre,
            Self::Neutral => BossColour::Neutral,
        }
    }
}

/// Where a fight is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossState {
    /// The boss stands, with these points of health of those it has unhurt.
    Alive { health: u32, max: u32 },
    /// The boss is gone: killed, or removed.
    Beaten,
}

/// A boss followed by its bar: the mob, the title of the bar (a key of the language files and
/// its parameters), its colour, whether the music of the bosses plays, and the players it shows
/// to. Kept in the game's state.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct BossFight {
    mob: (u64, u64),
    title: String,
    args: Vec<String>,
    colour: BarColour,
    music: bool,
    shown: Vec<PlayerId>,
}

impl BossFight {
    /// Makes a mob of `kind` appear standing at `at` and follows it, its bar titled `title`;
    /// none when it could not appear (`mobs::spawn`: the chunk not loaded, the kind unique).
    pub fn spawn(
        host: &mut dyn Host,
        kind: MobKind,
        at: Vec3,
        title: LangText,
        colour: BarColour,
    ) -> Option<Self> {
        let mob = host.spawn_mob(kind, at)?;
        Some(Self::follow(mob, title, colour))
    }

    /// Summons the Ember Mother standing at `at` and follows her, her bar titled `title`
    /// (`mobs::summon_boss`: she wakes once a player comes near, and fights around that spot);
    /// none when she could not come.
    pub fn summon(
        host: &mut dyn Host,
        at: Vec3,
        title: LangText,
        colour: BarColour,
    ) -> Option<Self> {
        let mob = host.summon_boss(at)?;
        Some(Self::follow(mob, title, colour))
    }

    /// Follows `mob`, already in the world, its bar titled `title`. The music of the bosses
    /// plays while the bar shows (`with_music` changes it).
    pub fn follow(mob: MobId, title: LangText, colour: BarColour) -> Self {
        Self {
            mob: (mob.hi, mob.lo),
            title: title.key,
            args: title.args,
            colour,
            music: true,
            shown: Vec::new(),
        }
    }

    /// The fight, with or without the music of the bosses.
    pub fn with_music(mut self, music: bool) -> Self {
        self.music = music;
        self
    }

    /// The boss.
    pub fn mob(&self) -> MobId {
        MobId {
            hi: self.mob.0,
            lo: self.mob.1,
        }
    }

    /// Shows the bar to `viewers`, its gauge the health of the boss, and takes it from those it
    /// showed to that are not among them; once the boss is gone, takes it from everyone and
    /// says it is beaten. Call it each tick: the server sends a bar only when it changed.
    pub fn update(&mut self, host: &mut dyn Host, viewers: &[PlayerId]) -> BossState {
        let Some(health) = host
            .mob_health(self.mob())
            .filter(|health| health.health > 0)
        else {
            self.hide(host);
            return BossState::Beaten;
        };
        let bar = BossBar {
            title: LangText {
                key: self.title.clone(),
                args: self.args.clone(),
            },
            fraction: health.health as f32 / health.max.max(1) as f32,
            colour: self.colour.of_api(),
            music: self.music,
        };
        for &gone in self.shown.iter().filter(|shown| !viewers.contains(shown)) {
            host.set_boss_bar(gone, None);
        }
        for &viewer in viewers {
            host.set_boss_bar(viewer, Some(&bar));
        }
        self.shown = viewers.to_vec();
        BossState::Alive {
            health: health.health,
            max: health.max,
        }
    }

    /// Takes the bar away from everyone it shows to.
    pub fn hide(&mut self, host: &mut dyn Host) {
        for player in self.shown.drain(..) {
            host.set_boss_bar(player, None);
        }
    }

    /// Ends the fight: the bar taken away, the boss removed if it is still there.
    pub fn end(&mut self, host: &mut dyn Host) {
        self.hide(host);
        host.remove_mob(self.mob());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcraft_modapi::mobs::MobHealth;
    use rustcraft_modapi::network::{GameResult, Phase};
    use rustcraft_modapi::{GameMode, ItemId};
    use std::collections::HashMap;

    /// A server with a map `room` of 9 by 5 by 9 marking `boss` at (4, 1, 4), and mobs.
    #[derive(Default)]
    struct Fake {
        placed: HashMap<PlacementId, (BlockPos, u8)>,
        pending: u32,
        resets: u32,
        mobs: HashMap<(u64, u64), MobHealth>,
        removed: Vec<MobId>,
        bars: HashMap<PlayerId, Option<BossBar>>,
        forgotten: Vec<PlacementId>,
        filled: Vec<(Region, u16)>,
    }

    impl Host for Fake {
        fn connected(&self) -> Vec<PlayerId> {
            vec![1, 2]
        }
        fn name(&self, _: PlayerId) -> Option<String> {
            None
        }
        fn account(&self, _: PlayerId) -> Option<String> {
            None
        }
        fn position(&self, _: PlayerId) -> Option<Vec3> {
            None
        }
        fn teleport(&mut self, _: PlayerId, _: Vec3) -> bool {
            true
        }
        fn set_health(&mut self, _: PlayerId, _: u32) {}
        fn set_hunger(&mut self, _: PlayerId, _: u32) {}
        fn clear_inventory(&mut self, _: PlayerId) {}
        fn set_game_mode(&mut self, _: PlayerId, _: GameMode) {}
        fn set_spawn(&mut self, _: PlayerId, _: Option<Vec3>) {}
        fn give_item(&mut self, _: PlayerId, _: ItemId, _: u32) {}
        fn tell(&mut self, _: PlayerId, _: &str) {}
        fn show_title(&mut self, _: PlayerId, _: &str, _: &str) {}
        fn action_bar(&mut self, _: PlayerId, _: &str) {}
        fn set_sidebar(&mut self, _: PlayerId, _: &str, _: &[String]) {}
        fn set_phase(&mut self, _: Phase, _: u32) -> Result<(), String> {
            Ok(())
        }
        fn report(&mut self, _: &[GameResult]) -> Result<(), String> {
            Ok(())
        }
        fn to_lobby(&mut self, _: PlayerId) -> Result<(), String> {
            Ok(())
        }
        fn log(&mut self, _: &str) {}

        fn set_boss_bar(&mut self, player: PlayerId, bar: Option<&BossBar>) {
            self.bars.insert(player, bar.cloned());
        }
        fn spawn_mob(&mut self, _: MobKind, _: Vec3) -> Option<MobId> {
            let id = MobId {
                hi: 0,
                lo: self.mobs.len() as u64 + 1,
            };
            let health = MobHealth {
                health: 40,
                max: 40,
            };
            self.mobs.insert((id.hi, id.lo), health);
            Some(id)
        }
        fn remove_mob(&mut self, mob: MobId) {
            self.mobs.remove(&(mob.hi, mob.lo));
            self.removed.push(mob);
        }
        fn mob_health(&self, mob: MobId) -> Option<MobHealth> {
            self.mobs.get(&(mob.hi, mob.lo)).copied()
        }
        fn place_map(
            &mut self,
            name: &str,
            at: BlockPos,
            turns: u8,
        ) -> Result<PlacementId, String> {
            if name != "room" {
                return Err(format!("cannot read maps/{name}.ron"));
            }
            let id = self.placed.len() as u64 + 1;
            self.placed.insert(id, (at, turns));
            Ok(id)
        }
        fn reset_map(&mut self, placement: PlacementId) -> Result<u32, String> {
            self.placed.get(&placement).ok_or("no such placement")?;
            self.resets += 1;
            Ok(3)
        }
        fn map_mark(&self, placement: PlacementId, name: &str) -> Option<BlockPos> {
            let (at, _) = self.placed.get(&placement)?;
            (name == "boss").then_some(BlockPos {
                x: at.x + 4,
                y: at.y + 1,
                z: at.z + 4,
            })
        }
        fn map_bounds(&self, placement: PlacementId) -> Option<Region> {
            let (at, _) = *self.placed.get(&placement)?;
            Some(Region {
                min: at,
                max: BlockPos {
                    x: at.x + 8,
                    y: at.y + 4,
                    z: at.z + 8,
                },
            })
        }
        fn map_pending(&self, placement: PlacementId) -> Option<u32> {
            self.placed.get(&placement).map(|_| self.pending)
        }
        fn forget_map(&mut self, placement: PlacementId) {
            self.placed.remove(&placement);
            self.forgotten.push(placement);
        }
        fn fill(&mut self, area: Region, block: u16) -> u32 {
            self.filled.push((area, block));
            let side = |a: i32, b: i32| (b - a + 1) as u32;
            side(area.min.x, area.max.x)
                * side(area.min.y, area.max.y)
                * side(area.min.z, area.max.z)
        }
    }

    #[test]
    fn an_arena_cleared_is_forgotten_and_filled_with_air_then_placed_anew() {
        let mut host = Fake::default();
        let mut arena = Arena::new("room", AT, 0);
        assert_eq!(arena.clear(&mut host), 0, "nothing laid, nothing cleared");
        arena.lay(&mut host).unwrap();
        assert_eq!(arena.clear(&mut host), 9 * 5 * 9);
        assert_eq!(host.forgotten, [1]);
        let [(area, block)] = host.filled[..] else {
            panic!("one fill: {:?}", host.filled);
        };
        assert_eq!((area.min, block), (AT, AIR));
        assert_eq!(area.max.x, AT.x + 8);
        assert!(arena.bounds(&host).is_none());
        // laid again, it is placed anew
        arena.lay(&mut host).unwrap();
        assert_eq!(host.placed.len(), 1);
        assert_eq!(host.resets, 0);
    }

    const AT: BlockPos = BlockPos {
        x: 10,
        y: 60,
        z: -4,
    };

    #[test]
    fn an_arena_is_placed_once_then_put_back() {
        let mut host = Fake {
            pending: 2,
            ..Fake::default()
        };
        let mut arena = Arena::new("room", AT, 1);
        assert_eq!(arena.mark(&host, "boss"), None, "not laid yet");
        assert_eq!(arena.lay(&mut host), Ok(0));
        assert_eq!(host.placed.len(), 1);
        assert!(!arena.is_laid(&host), "two chunks to come");
        host.pending = 0;
        assert!(arena.is_laid(&host));
        assert_eq!(
            arena.mark(&host, "boss"),
            Some(Vec3 {
                x: 14.5,
                y: 61.0,
                z: 0.5
            })
        );
        assert!(arena.contains(
            &host,
            Vec3 {
                x: 19.0,
                y: 65.0,
                z: 5.0
            }
        ));
        assert!(!arena.contains(
            &host,
            Vec3 {
                x: 19.1,
                y: 64.0,
                z: 0.0
            }
        ));
        assert_eq!(arena.lay(&mut host), Ok(3), "put back, not placed again");
        assert_eq!((host.placed.len(), host.resets), (1, 1));
        // the server started again: the placement is gone, the arena placed anew
        host.placed.clear();
        assert_eq!(arena.lay(&mut host), Ok(0));
        assert_eq!(host.placed.len(), 1);
        let mut missing = Arena::new("cellar", AT, 0);
        assert!(missing.lay(&mut host).unwrap_err().contains("cellar"));
    }

    #[test]
    fn a_boss_shows_its_health_to_the_viewers_until_it_is_beaten() {
        let mut host = Fake::default();
        let title = rustcraft_modapi::client::lang("mob.Stumpling", &[]);
        let at = Vec3 {
            x: 0.5,
            y: 64.0,
            z: 0.5,
        };
        let mut fight = BossFight::spawn(&mut host, 3, at, title, BarColour::Givre).unwrap();
        assert_eq!(
            fight.update(&mut host, &[1, 2]),
            BossState::Alive {
                health: 40,
                max: 40
            }
        );
        let bar = host.bars[&1].clone().unwrap();
        assert_eq!(
            (bar.fraction, bar.colour, bar.music),
            (1.0, BossColour::Givre, true)
        );
        assert_eq!(bar.title.key, "mob.Stumpling");
        // hurt, and one viewer left the arena: its bar goes
        host.mobs.get_mut(&(0, 1)).unwrap().health = 10;
        assert_eq!(
            fight.update(&mut host, &[2]),
            BossState::Alive {
                health: 10,
                max: 40
            }
        );
        assert_eq!(host.bars[&1], None);
        assert_eq!(host.bars[&2].as_ref().unwrap().fraction, 0.25);
        // dead: every bar goes
        host.mobs.get_mut(&(0, 1)).unwrap().health = 0;
        assert_eq!(fight.update(&mut host, &[2]), BossState::Beaten);
        assert_eq!(host.bars[&2], None);
        // another, ended before it is beaten: removed
        let title = rustcraft_modapi::client::lang("mob.Stumpling", &[]);
        let mut other = BossFight::spawn(&mut host, 3, at, title, BarColour::Braise)
            .unwrap()
            .with_music(false);
        other.update(&mut host, &[1]);
        assert!(!host.bars[&1].as_ref().unwrap().music);
        other.end(&mut host);
        assert_eq!(host.bars[&1], None);
        assert_eq!(host.removed, vec![other.mob()]);
        assert_eq!(other.update(&mut host, &[1]), BossState::Beaten);
    }
}
