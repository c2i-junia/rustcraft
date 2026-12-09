//! Bed Wars' gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) on the saved map of the pack, laid with the kit's `Arena` when the mod
//! starts and put back before each round. Each team holds a base over the void and its bed:
//! while the bed stands, a player of it who dies (or falls) comes back to the base a few seconds
//! later, with its armour and a tier of its tools fewer; once it is broken, a death is the last
//! (a final kill). The forge of each base drops iron and gold, the islands of diamonds the
//! diamonds of the team upgrades, the middle the crystals of the best wares; the shopkeeper of
//! each base (a right click on him) sells blocks, weapons, armour, tools, bows and throws, the
//! keeper of the upgrades across from him the team upgrades and the traps (`npc`). The
//! generators rise on a timeline, the beds all break at 9 minutes, the void rises from 10:30 (the
//! sudden death), and the round ends at 13 at the latest, the last team standing first. What the
//! round shows and tells, as Hypixel's (labels, titles, deaths, sounds), is `presentation`'s.
//!
//! The waiting room sets the players of a team (`common::TEAM_SIZE`): one, each its base (2 to
//! 8 players, eight islands), two (4 to 16, eight islands, the default), three (6 to 18, six
//! islands) or four (8 to 16, four islands); the round waits for two full teams
//! (`common::min_players`), and the bots fill it to the most by default; two players play a duel,
//! face to face, the others two teams or more (`common::Mode`). It sets the map too (`common::MAP_OPTION`): one of `common::MAPS` by its name, or
//! `random` (the default), drawn at each intro among those but the last; the map changed, the
//! new one is laid over the old. A round is always a single one: no Match.

mod bots;
mod dragons;
mod mobs;
mod npc;
mod presentation;
mod wares;

use std::collections::BTreeSet;

use common::items::{Foe, BUG_KIND, DEFENDER_KIND, DRAGON_KIND};
use common::presentation::{Cause, Counter};
use common::{
    Base, Chip, Event, Flight, Holding, HudTeam, Landing, MapDef, Mode, Resource, Row, Tab,
    TeamScore, TowerCell, Trap, Upgrades, Ware, MAPS, MAP_OPTION, RANDOM_MAP, TEAMS, TEAM_SIZE,
    TICKS_PER_SECOND,
};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    loadouts, options, rule, Arena, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase,
    ResultLine, Settings, Standing,
};
use rustcraft_modapi::client::{HudEntry, RoundHud, Shop, ShopOffer, ShopTab};
use rustcraft_modapi::network::QueueOutcome;
use rustcraft_modapi::players::{Effect, Enchantment};
use rustcraft_modapi::prelude::*;

/// The height of a player, its position being the middle of its body, and its eyes over it.
const PLAYER_HEIGHT: f32 = 1.8;
const EYES: f32 = 0.8;
/// How far from a shopkeeper a player buys.
const SHOP_REACH: f32 = 6.0;
/// How near a generator's drops a player picks them up.
const PICKUP_REACH: f32 = 1.8;
/// How far from a hit player its striker is looked for.
const HIT_REACH: f32 = 6.0;
/// The ticks between two rift pearls of a player.
const PEARL_COOLDOWN: u32 = 20;
/// The colour of the counts of the bar at the top (the teams left, the beds standing).
const HUD_COUNT_COLOUR: u32 = 0xFFC14D;

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn mob_id((hi, lo): (u64, u64)) -> MobId {
    MobId { hi, lo }
}

fn kept(mob: MobId) -> (u64, u64) {
    (mob.hi, mob.lo)
}

fn lang(key: &str, args: &[&str]) -> LangText {
    client::lang(key, args)
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// No round: waiting, or the results.
    Idle,
    Playing {
        start: u64,
        /// The ticks an operator jumped the clock ahead by (`/bedwars skip`).
        #[serde(default)]
        skipped: u64,
    },
    Over,
}

/// A player of the round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fighter {
    player: PlayerId,
    team: usize,
    /// When it comes back from the gallery, after a death while its bed stands.
    back_at: Option<u64>,
    /// The tiers of its armour (0 to 3, kept), of its pickaxe and of its axe (0 for none).
    armour: u8,
    pickaxe: u8,
    axe: u8,
    /// Whether it bought a bow of power.
    power: bool,
    /// Its health at the last tick, to see the blows it takes, and the last player who struck it.
    health: u32,
    last_hit: Option<(PlayerId, u64)>,
    kills: u32,
    finals: u32,
    beds: u32,
    /// Until when it cannot be hurt, back at its base (`SPAWN_SHIELD_SECS`), while it stays
    /// there and strikes no one; 0 once its shield is gone.
    #[serde(default)]
    shield_until: u64,
    /// How its last blow that counts was dealt, with `last_hit`.
    #[serde(default)]
    cause: Cause,
    /// Its iron and gold on its forge's pad at the last look, to share what it picks up there
    /// (`presentation`); none off the pad.
    #[serde(default)]
    seen: Option<[u32; 2]>,
    /// Until when another line holds its action bar, which the tracker leaves.
    #[serde(default)]
    quiet_until: u64,
}

/// A team: its bed, when it was put out (0 while it stands), its upgrades and traps, and what
/// its forge let lie on its pad.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Side {
    bed: bool,
    out_order: u32,
    upgrades: Upgrades,
    traps: Vec<Trap>,
    trap_ready: u64,
    lying: [u32; 3],
}

/// A rift pearl thrown, flying.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Flying {
    owner: PlayerId,
    flight: Flight,
    ticks: u32,
}

/// A fireball in flight: the projectile of the base game (`mobs::launch_fireball`), which every
/// client sees fly, and its thrower, whose blast it is once it burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fireball {
    id: (u64, u64),
    owner: PlayerId,
}

/// A bridge an egg lays: the wool of its team, the cells still to lay.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Bridge {
    team: usize,
    cells: Vec<[i32; 3]>,
}

/// An instant tower rising: the wool of its team, its user, the cells still to lay.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Tower {
    team: usize,
    owner: PlayerId,
    cells: Vec<TowerCell>,
    /// The cells of a compact tower's ladder, the others wool.
    #[serde(default)]
    ladders: Vec<[i32; 3]>,
    /// The step from a ladder to the wall it leans on, toward which it is turned.
    #[serde(default)]
    ladder_way: [i32; 2],
}

#[derive(Clone, Serialize, Deserialize)]
struct Blocks {
    beds: Vec<BlockId>,
    /// What a blast breaks, of what the players placed.
    soft: Vec<BlockId>,
}

#[derive(Serialize, Deserialize)]
struct BedWars {
    arena: Arena,
    /// The map laid, an index of `MAPS`.
    #[serde(default)]
    map: usize,
    blocks: Blocks,
    mode: Mode,
    step: Step,
    fighters: Vec<Fighter>,
    sides: Vec<Side>,
    /// The teams put out so far.
    outs: u32,
    /// The shopkeeper of each base in play.
    smiths: Vec<Option<(u64, u64)>>,
    /// The cells of the blocks the players placed: the only ones broken for good.
    placed: BTreeSet<[i32; 3]>,
    /// What lies on the islands of diamonds and at the middle.
    diamonds: [u32; 4],
    crystals: u32,
    flying: Vec<Flying>,
    #[serde(default)]
    fireballs: Vec<Fireball>,
    bridges: Vec<Bridge>,
    /// The TNT lit and burning, which the mod blows up as their fuse ends.
    #[serde(default)]
    lit: Vec<LitTnt>,
    /// The instant towers rising.
    #[serde(default)]
    towers: Vec<Tower>,
    /// The keeper of the team upgrades of each base in play (`npc`).
    #[serde(default)]
    keepers: Vec<Option<(u64, u64)>>,
    /// The sounds, titles and lines to play a few ticks on (`presentation`).
    #[serde(default)]
    cues: Vec<presentation::Cue>,
    #[serde(skip)]
    shown: presentation::Shown,
    /// The wares of `wares`, the mobs of `mobs` and of `dragons`.
    #[serde(default)]
    extras: wares::Extras,
}

/// A TNT placed, which lit itself: the id of the primed TNT of the base game (`world::prime_tnt`)
/// and its placer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LitTnt {
    id: u32,
    owner: PlayerId,
}

/// What blows up: a fireball or a TNT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boom {
    Fireball,
    Tnt,
}

impl BedWars {
    /// The map laid.
    fn map(&self) -> &'static MapDef {
        &MAPS[self.map.min(MAPS.len() - 1)]
    }

    /// The bases of the map's slots, and the base of slot `t`, which team `t` holds.
    fn bases(&self) -> [Base; 8] {
        self.map().bases()
    }

    fn base(&self, t: usize) -> Base {
        self.map().base(t)
    }

    /// Lays the map `index` for the next round, in place of the one laid (a placement writes
    /// its air as air: the new map takes the old one's place whole).
    fn lay_map(&mut self, host: &mut dyn Host, index: usize) {
        if index == self.map && self.arena.map() == MAPS[index].name {
            return;
        }
        self.empty_team_chests();
        self.arena.forget(host);
        self.map = index;
        let [x, y, z] = common::MAP_AT;
        self.arena = Arena::new(MAPS[index].name, BlockPos { x, y, z }, 0);
        if let Err(err) = self.arena.lay(host) {
            host.log(&format!(
                "the map {} could not be laid: {err}",
                MAPS[index].name
            ));
        }
    }

    /// Takes the teams' chests away with what they hold, for the map laid next to put them back
    /// empty.
    fn empty_team_chests(&self) {
        for base in self.bases() {
            let cell = base.team_chest();
            if world::get_block(pos(cell)) == block(common::TEAM_CHEST) {
                world::set_block(pos(cell), AIR);
            }
        }
    }

    /// Keeps the chest of each base in play for its team, none for a base in play no more; and
    /// gives each player a new ender chest.
    fn keep_team_chests(&self) {
        for (t, base) in self.bases().iter().enumerate() {
            let team = (t < self.sides.len() && self.sides[t].out_order == 0)
                .then(|| &TEAMS[t].name["bedwars.team.".len()..]);
            world::set_chest_team(pos(base.team_chest()), team);
        }
    }

    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.fighters.iter().position(|f| f.player == player)
    }

    fn team_of(&self, player: PlayerId) -> Option<usize> {
        self.index_of(player).map(|i| self.fighters[i].team)
    }

    fn feet(host: &dyn Host, player: PlayerId) -> Option<[f32; 3]> {
        let at = host.position(player)?;
        Some([at.x, at.y - PLAYER_HEIGHT / 2.0, at.z])
    }

    fn playing(&self) -> bool {
        matches!(self.step, Step::Playing { .. })
    }

    /// The ticks since the round started, 0 out of one.
    fn elapsed(&self, ctx: &Ctx) -> u64 {
        match self.step {
            Step::Playing { start, skipped } => ctx.now().saturating_sub(start) + skipped,
            _ => 0,
        }
    }

    /// The members of team `t` still in the round.
    fn standing(&self, ctx: &Ctx, t: usize) -> usize {
        self.fighters
            .iter()
            .filter(|f| f.team == t && ctx.is_alive(f.player))
            .count()
    }

    /// Whether the fighter `index` fights now: in the round, and not waiting to come back.
    fn fighting(&self, ctx: &Ctx, index: usize) -> bool {
        let f = &self.fighters[index];
        f.back_at.is_none() && ctx.is_alive(f.player)
    }

    fn holding(&self, index: usize) -> Holding {
        let f = &self.fighters[index];
        let side = &self.sides[f.team];
        Holding {
            team: f.team,
            armour: f.armour,
            pickaxe: f.pickaxe,
            axe: f.axe,
            upgrades: side.upgrades,
            traps: side.traps.len(),
        }
    }

    /// The enchantments of its team, and its bow's, on what the fighter `index` carries.
    fn enchant(&self, host: &mut dyn Host, index: usize) {
        let f = &self.fighters[index];
        let up = self.sides[f.team].upgrades;
        if up.sharpness {
            for name in common::SWORDS.iter().chain(&common::AXES) {
                host.enchant(f.player, item(name), Enchantment::Sharpness, 1);
            }
        }
        if up.protection > 0 {
            let pieces = ["leather_helmet", "leather_chestplate"]
                .into_iter()
                .chain(common::ARMOUR.iter().flatten().copied());
            for name in pieces {
                host.enchant(f.player, item(name), Enchantment::Protection, up.protection);
            }
        }
        if up.haste > 0 {
            for name in common::PICKAXES.iter().chain(&common::AXES) {
                host.enchant(f.player, item(name), Enchantment::Efficiency, up.haste);
            }
        }
        if f.power {
            host.enchant(f.player, item("bow"), Enchantment::Power, 1);
        }
        host.enchant(
            f.player,
            item(common::KNOCKBACK_SWORD),
            Enchantment::Knockback,
            common::KNOCKBACK_LEVEL,
        );
    }

    /// The fighter `index` at its base, in survival, healed, with its kit: a wooden sword, its
    /// tools, its armour, its team's upgrades; shielded a few seconds while it stays there and
    /// strikes no one.
    fn send_home(&mut self, host: &mut dyn Host, index: usize, now: u64) {
        self.fighters[index].back_at = None;
        self.fighters[index].shield_until = now + common::SPAWN_SHIELD_SECS * TICKS_PER_SECOND;
        let f = self.fighters[index].clone();
        let base = self.base(f.team);
        host.teleport_facing(f.player, vec3(base.spawn()), base.spawn_yaw(), 0.0);
        host.set_game_mode(f.player, GameMode::Survival);
        host.set_health(f.player, 20);
        host.set_damage_immune(f.player, true);
        host.set_hunger(f.player, 20);
        host.clear_inventory(f.player);
        // Its build zone but the cells kept free, which its client refuses to place a block in
        // as the server does, instead of drawing the block until `on_block_placed` takes it back
        let zones: Vec<Region> = common::allowed_zones(self.map())
            .into_iter()
            .map(|(low, high)| Region {
                min: pos(low),
                max: pos(high),
            })
            .collect();
        host.set_build_zones(f.player, Some(&zones));
        host.give_item(f.player, item("wooden_sword"), 1);
        if f.pickaxe > 0 {
            host.give_item(f.player, item(common::PICKAXES[f.pickaxe as usize - 1]), 1);
        }
        if f.axe > 0 {
            host.give_item(f.player, item(common::AXES[f.axe as usize - 1]), 1);
        }
        let [legs, boots] = common::ARMOUR[f.armour as usize];
        for piece in ["leather_helmet", "leather_chestplate", legs, boots] {
            host.equip(f.player, item(piece));
        }
        self.enchant(host, index);
        host.select_slot(f.player, 0);
        self.fighters[index].health = 20;
    }

    /// The spawn shield of the fighter `index` goes, if it still had it.
    fn end_shield(&mut self, host: &mut dyn Host, index: usize) {
        if std::mem::take(&mut self.fighters[index].shield_until) > 0 {
            host.set_damage_immune(self.fighters[index].player, false);
        }
    }

    /// Puts the bed of `base` back, whole and turned, from its copy in the rock under it.
    fn restore_bed(host: &mut dyn Host, base: Base) {
        let corner = |cells: [[i32; 3]; 2]| {
            let low = [0, 1, 2].map(|i| cells[0][i].min(cells[1][i]));
            let high = [0, 1, 2].map(|i| cells[0][i].max(cells[1][i]));
            (low, high)
        };
        let (low, high) = corner(base.vault());
        let (dest, _) = corner(base.bed());
        host.copy(
            Region {
                min: pos(low),
                max: pos(high),
            },
            pos(dest),
        );
    }

    /// Takes away the bases nobody holds.
    fn lay_bases(&self, host: &mut dyn Host) {
        for (t, base) in self.bases().iter().enumerate() {
            if t >= self.sides.len() {
                let (low, high) = base.region();
                host.fill(
                    Region {
                        min: pos(low),
                        max: pos(high),
                    },
                    AIR,
                );
            }
        }
    }

    /// The bed of team `t` breaks, by `by` (none at the hour the beds go).
    fn break_bed(&mut self, ctx: &mut Ctx, t: usize, by: Option<usize>) {
        if !self.sides[t].bed {
            return;
        }
        self.sides[t].bed = false;
        for cell in self.base(t).bed() {
            world::set_block(pos(cell), AIR);
        }
        if let Some(i) = by {
            self.fighters[i].beds += 1;
        }
        self.bed_feedback(ctx, t, by);
    }

    /// The round is over: its titles and fanfares.
    fn finish(&mut self, ctx: &mut Ctx) {
        self.step = Step::Over;
        self.celebrate(ctx);
        self.clear(ctx.host);
    }

    /// Removes the keepers, what flies and what a bridge has still to lay.
    fn clear(&mut self, host: &mut dyn Host) {
        self.clear_creatures(host);
        self.dismiss_keepers(host);
        self.flying.clear();
        for fireball in self.fireballs.drain(..) {
            host.remove_mob(mob_id(fireball.id));
        }
        self.bridges.clear();
        self.towers.clear();
        self.lit.clear();
        self.unlabel();
        for player in host.connected() {
            host.set_shop(player, None);
            host.set_damage_immune(player, false);
        }
    }

    /// The players back from the gallery whose time came, and those fallen into the void (under
    /// `void`, which rises in the sudden death).
    fn players(&mut self, ctx: &mut Ctx, now: u64, void: f32) {
        for index in 0..self.fighters.len() {
            let fighter = &self.fighters[index];
            let player = fighter.player;
            let dead = ctx.member(player).is_none_or(|member| member.dead);
            if !ctx.is_alive(player) || dead {
                continue;
            }
            match fighter.back_at {
                Some(when) if now >= when => {
                    self.send_home(ctx.host, index, now);
                    ctx.host.show_title_lang(
                        player,
                        &lang("bedwars.respawned", &[]),
                        &lang("bedwars.respawned.sub", &[]),
                    );
                    ctx.host.play_sound_for(player, "player/orb2", 0.7, 1.2);
                }
                Some(when) => {
                    if (when - now).is_multiple_of(TICKS_PER_SECOND) {
                        let left = (when - now).div_ceil(TICKS_PER_SECOND).to_string();
                        ctx.host.show_title_lang(
                            player,
                            &lang("bedwars.dead", &[]),
                            &lang("bedwars.back_in", &[&left]),
                        );
                    }
                }
                None => {
                    let Some(feet) = Self::feet(ctx.host, player) else {
                        continue;
                    };
                    if feet[1] < void {
                        // the void kills at once: `on_death` then brings it back, or puts it
                        // out, the last who struck it credited
                        ctx.host.set_health(player, 0);
                        continue;
                    }
                    // the shield of a spawn wears off, and holds at the base only
                    let home = self.base(fighter.team);
                    if fighter.shield_until <= now || !home.near(feet) {
                        self.end_shield(ctx.host, index);
                    }
                    // the rising void, close under the feet
                    if void > common::FALL_Y
                        && feet[1] - void < 4.0
                        && now.is_multiple_of(TICKS_PER_SECOND)
                    {
                        self.bar(ctx.host, index, now, &lang("bedwars.void_near", &[]));
                    }
                }
            }
        }
    }

    /// The blows of the tick: a player whose health fell, with an enemy near, was struck by
    /// the nearest, whose kill its death is for a few seconds.
    fn hits(&mut self, ctx: &mut Ctx, now: u64) {
        for index in 0..self.fighters.len() {
            if !self.fighting(ctx, index) {
                continue;
            }
            let player = self.fighters[index].player;
            let Some(health) = players::health(player) else {
                continue;
            };
            let before = std::mem::replace(&mut self.fighters[index].health, health);
            if health >= before {
                continue;
            }
            if self.fighters[index].shield_until > now {
                // shielded at its spawn: the blows of the players do nothing already (the
                // server stops them), and what else hurts it takes nothing either
                self.fighters[index].health = before;
                ctx.host.set_health(player, before);
                continue;
            }
            let Some(at) = ctx.host.position(player).map(arr) else {
                continue;
            };
            if let Some((i, cause)) = self.striker(ctx, index, at) {
                self.fighters[index].last_hit = Some((self.fighters[i].player, now));
                self.fighters[index].cause = cause;
                // who strikes is shielded no more
                self.end_shield(ctx.host, i);
            }
        }
    }

    /// The generators: iron and gold on the forges, diamonds on their islands, crystals at the
    /// middle, each waiting for a player past its cap.
    fn generators(&mut self, elapsed: u64) {
        if elapsed == 0 {
            return;
        }
        let secs = elapsed / TICKS_PER_SECOND;
        let (diamond_tier, crystal_tier) = common::tiers(secs);
        let bases = self.bases();
        for (t, side) in self.sides.iter_mut().enumerate() {
            let forge = side.upgrades.forge as usize;
            let drops = [
                (Resource::Iron, common::IRON_TICKS[forge]),
                (Resource::Gold, common::GOLD_TICKS[forge]),
                (Resource::Crystal, common::FORGE_CRYSTAL_TICKS),
            ];
            for (k, (resource, every)) in drops.into_iter().enumerate() {
                if resource == Resource::Crystal && forge < 3 {
                    continue;
                }
                if elapsed.is_multiple_of(every) && side.lying[k] < resource.cap() {
                    side.lying[k] += 1;
                    world::drop_item(item(resource.item()), 1, vec3(bases[t].forge()));
                }
            }
        }
        if elapsed.is_multiple_of(common::DIAMOND_TICKS[diamond_tier]) {
            for (k, at) in self.map().diamond_drops().into_iter().enumerate() {
                if self.diamonds[k] < Resource::Diamond.cap() {
                    self.diamonds[k] += 1;
                    world::drop_item(item("diamond"), 1, vec3(at));
                }
            }
        }
        if elapsed.is_multiple_of(common::CRYSTAL_TICKS[crystal_tier])
            && self.crystals < Resource::Crystal.cap()
        {
            self.crystals += 1;
            world::drop_item(item("crystal_shard"), 1, vec3(self.map().crystal_drop()));
        }
    }

    /// The pads a player stands on are taken: their drops count again from none.
    fn pickups(&mut self, ctx: &Ctx) {
        let feet: Vec<[f32; 3]> = (0..self.fighters.len())
            .filter(|&i| self.fighting(ctx, i))
            .filter_map(|i| Self::feet(ctx.host, self.fighters[i].player))
            .collect();
        let near = |at: [f32; 3]| feet.iter().any(|&f| far(f, at) <= PICKUP_REACH);
        let bases = self.bases();
        for (t, side) in self.sides.iter_mut().enumerate() {
            if near(bases[t].forge()) {
                side.lying = [0; 3];
            }
        }
        for (k, at) in self.map().diamond_drops().into_iter().enumerate() {
            if near(at) {
                self.diamonds[k] = 0;
            }
        }
        if near(self.map().crystal_drop()) {
            self.crystals = 0;
        }
    }

    /// Once a second: the beds standing, each shopkeeper pinned in his stall, the traps, the
    /// heal pools.
    fn upkeep(&mut self, ctx: &mut Ctx, now: u64) {
        for (t, side) in self.sides.iter().enumerate() {
            let broken = self
                .base(t)
                .bed()
                .iter()
                .any(|&cell| world::get_block(pos(cell)) != self.blocks.beds[t]);
            if side.bed && broken {
                Self::restore_bed(ctx.host, self.base(t));
            }
        }
        self.keep_keepers(ctx);
        self.pickups(ctx);
        // where each fighter stands
        let feet: Vec<Option<[f32; 3]>> = (0..self.fighters.len())
            .map(|i| {
                self.fighting(ctx, i)
                    .then(|| Self::feet(ctx.host, self.fighters[i].player))
                    .flatten()
            })
            .collect();
        for t in 0..self.sides.len() {
            let base = self.base(t);
            if self.sides[t].upgrades.heal_pool {
                for (i, at) in feet.iter().enumerate() {
                    if self.fighters[i].team == t && at.is_some_and(|at| base.near(at)) {
                        ctx.host
                            .add_effect(self.fighters[i].player, Effect::Regeneration, 1, 50);
                    }
                }
            }
            if self.sides[t].traps.is_empty() || now < self.sides[t].trap_ready {
                continue;
            }
            let intruder = (0..self.fighters.len())
                .filter(|&i| self.fighters[i].team != t && feet[i].is_some_and(|at| base.near(at)))
                .find(|&i| !self.extras.immune_to_traps(self.fighters[i].player, now));
            if let Some(i) = intruder {
                self.spring(ctx, t, i, now);
            }
        }
    }

    /// The first trap of team `t` springs on the fighter `intruder`.
    fn spring(&mut self, ctx: &mut Ctx, t: usize, intruder: usize, now: u64) {
        let trap = self.sides[t].traps.remove(0);
        self.sides[t].trap_ready = now + common::TRAP_REST_SECS * TICKS_PER_SECOND;
        let ticks = (common::TRAP_EFFECT_SECS * TICKS_PER_SECOND) as u32;
        let who = self.fighters[intruder].player;
        let name = ctx.name(who);
        let team = self.fighters[intruder].team;
        match trap {
            Trap::Alarm => {}
            Trap::Snare => {
                ctx.host.add_effect(who, Effect::Slowness, 2, ticks);
                ctx.host.add_effect(who, Effect::Weakness, 1, ticks);
            }
            Trap::Rally => {
                for f in self.fighters.iter().filter(|f| f.team == t) {
                    ctx.host.add_effect(f.player, Effect::Swiftness, 2, ticks);
                    ctx.host.add_effect(f.player, Effect::JumpBoost, 2, ticks);
                }
            }
        }
        for f in self.fighters.iter().filter(|f| f.team == t) {
            ctx.host.show_title_lang(
                f.player,
                &lang(trap.key(), &[]),
                &lang("bedwars.trap.by", &[&name, TEAMS[team].name]),
            );
            ctx.host.play_sound_for(f.player, "ui/boss_bar", 1.0, 1.4);
        }
        self.bar(ctx.host, intruder, now, &lang("bedwars.trap.you", &[]));
        ctx.host.play_sound_for(who, "ui/refused", 1.0, 0.8);
    }

    /// The fireballs and the pearls of the tick, and the bridges the eggs lay.
    fn flights(&mut self, ctx: &mut Ctx, now: u64) {
        // a fireball that burst, on a block, a player or at the end of its time, blows up there;
        // one lost (out of the world) or taken away is forgotten
        let mut burst = Vec::new();
        self.fireballs
            .retain(|fireball| match ctx.host.fireball(mob_id(fireball.id)) {
                Some(flight) if flight.burst => {
                    burst.push((arr(flight.at), fireball.owner));
                    false
                }
                Some(_) => true,
                None => false,
            });
        for (at, owner) in burst {
            self.blast(ctx, at, owner, now, Boom::Fireball);
        }
        let mut landed = Vec::new();
        for (k, flying) in self.flying.iter_mut().enumerate() {
            flying.ticks += 1;
            let landing = flying.flight.step(common::PEARL_GRAVITY, |cell| {
                world::get_block(pos(cell)) != AIR
            });
            match landing {
                Landing::Flying if flying.ticks < common::PEARL_TICKS => {}
                Landing::Hit { at, .. } => landed.push((k, Some(at))),
                Landing::Flying | Landing::Lost => landed.push((k, None)),
            }
        }
        for &(k, at) in landed.iter().rev() {
            let flying = self.flying.remove(k);
            if let Some(at) = at {
                self.land_pearl(ctx, flying.owner, at);
            }
        }
        // the bridges: a few cells each a tick
        let mut done = Vec::new();
        let map = self.map();
        for (k, bridge) in self.bridges.iter_mut().enumerate() {
            let wool = block(TEAMS[bridge.team].wool);
            for _ in 0..common::EGG_CELLS_PER_TICK {
                if bridge.cells.is_empty() {
                    break;
                }
                let cell = bridge.cells.remove(0);
                if Self::free(map, cell) {
                    world::set_block(pos(cell), wool);
                    self.placed.insert(cell);
                }
            }
            if bridge.cells.is_empty() {
                done.push(k);
            }
        }
        for k in done.into_iter().rev() {
            self.bridges.remove(k);
        }
        self.raise_towers(ctx);
    }

    /// Whether a cell may take a block a throw or a tower lays: in the build zone, not
    /// protected, and empty.
    fn free(map: &MapDef, cell: [i32; 3]) -> bool {
        let (low, high) = common::build_zone();
        let inside = (0..3).all(|i| (low[i]..=high[i]).contains(&cell[i]));
        inside && !common::protected(map, cell) && world::get_block(pos(cell)) == AIR
    }

    /// The towers rising: a few cells each a tick, their users lifted with their pillar.
    fn raise_towers(&mut self, ctx: &mut Ctx) {
        let mut done = Vec::new();
        for k in 0..self.towers.len() {
            let wool = block(TEAMS[self.towers[k].team].wool);
            let ladder = block("ladder");
            let owner = self.towers[k].owner;
            for _ in 0..common::TOWER_CELLS_PER_TICK {
                if self.towers[k].cells.is_empty() {
                    break;
                }
                let TowerCell { at, lift } = self.towers[k].cells.remove(0);
                if !Self::free(self.map(), at) {
                    continue;
                }
                // its user is lifted only while it stands in the column
                let standing = Self::feet(ctx.host, owner)
                    .is_some_and(|f| [f[0].floor() as i32, f[2].floor() as i32] == [at[0], at[2]]);
                if lift && !standing {
                    continue;
                }
                let way = self.towers[k].ladder_way;
                if self.towers[k].ladders.contains(&at) && way != [0, 0] {
                    // turned toward its wall, from its copy under the middle
                    let kept = pos(common::maps::ladder_vault(common::Facing::toward(way)));
                    let region = Region {
                        min: kept,
                        max: kept,
                    };
                    if ctx.host.copy(region, pos(at)) == 0 {
                        world::set_block(pos(at), ladder);
                    }
                } else if self.towers[k].ladders.contains(&at) {
                    world::set_block(pos(at), ladder);
                } else {
                    world::set_block(pos(at), wool);
                }
                self.placed.insert(at);
                if lift {
                    let feet = [at[0] as f32 + 0.5, (at[1] + 1) as f32, at[2] as f32 + 0.5];
                    ctx.host.teleport(owner, vec3(feet));
                }
            }
            if self.towers[k].cells.is_empty() {
                done.push(k);
            }
        }
        for k in done.into_iter().rev() {
            self.towers.remove(k);
        }
    }

    /// A fireball bursts, or a TNT blows up, at `at`, as the base game's blast
    /// (`world::explode`): the soft blocks the players placed around it break, never a bed nor
    /// the map (a bed is broken by a player's hand only); team glass stops it. The players around
    /// fly away; an enemy is hurt, the thrower or the placer a little, a teammate not.
    fn blast(&mut self, ctx: &mut Ctx, at: [f32; 3], owner: PlayerId, now: u64, boom: Boom) {
        let power = match boom {
            Boom::Fireball => common::FIREBALL_POWER,
            Boom::Tnt => common::TNT_POWER,
        };
        let owner_team = self.team_of(owner);
        let reach = power.ceil() as i32 + 2;
        let centre = at.map(|v| v.floor() as i32);
        let only: Vec<BlockPos> = self
            .placed
            .iter()
            .filter(|cell| (0..3).all(|i| (cell[i] - centre[i]).abs() <= reach))
            .filter(|&&cell| self.blocks.soft.contains(&world::get_block(pos(cell))))
            .map(|&cell| pos(cell))
            .collect();
        let stops = TEAMS
            .iter()
            .map(|team| team.glass)
            .chain(["glass"])
            .map(block)
            .collect();
        let result = ctx.host.explode(&world::Blast {
            at: vec3(at),
            power,
            breaks: true,
            only: Some(only),
            hurts: false,
            stops,
        });
        for cell in &result.broken {
            self.placed.remove(&[cell.x, cell.y, cell.z]);
        }
        for hit in &result.hits {
            let Some(index) = self.index_of(hit.player) else {
                continue;
            };
            if !self.fighting(ctx, index) {
                continue;
            }
            let Some(body) = ctx.host.position(hit.player).map(arr) else {
                continue;
            };
            let own = hit.player == owner;
            let damage = match boom {
                Boom::Fireball => common::blast_push(at, body, own).map(|(_, damage)| damage),
                Boom::Tnt => common::tnt_damage(at, body, own),
            };
            let Some(damage) = damage else {
                continue;
            };
            let foe = owner_team != Some(self.fighters[index].team);
            if !own && !foe || self.fighters[index].shield_until > now {
                // a teammate, or a player shielded at its spawn, is thrown, not hurt
                continue;
            }
            if !own {
                self.fighters[index].last_hit = Some((owner, now));
                self.fighters[index].cause = match boom {
                    Boom::Fireball => Cause::Fireball,
                    Boom::Tnt => Cause::Tnt,
                };
            }
            let health = players::health(hit.player).unwrap_or(0);
            let left = health.saturating_sub(damage);
            // its blow counts as a blow, not as the striker's
            self.fighters[index].health = left;
            ctx.host.set_health(hit.player, left);
        }
    }

    /// The TNT lit: each blows up as its fuse ends, where it lies.
    fn tnts(&mut self, ctx: &mut Ctx, now: u64) {
        let mut k = 0;
        while k < self.lit.len() {
            let LitTnt { id, owner } = self.lit[k];
            match ctx.host.primed_tnt(id) {
                // the base game takes it away at the end of this tick, without a blast
                Some((at, fuse)) if fuse <= 1 => {
                    self.lit.remove(k);
                    self.blast(ctx, arr(at), owner, now, Boom::Tnt);
                }
                Some(_) => k += 1,
                None => {
                    self.lit.remove(k);
                }
            }
        }
    }

    /// A rift pearl lands: its thrower comes there, and it costs it a little.
    fn land_pearl(&mut self, ctx: &mut Ctx, owner: PlayerId, at: [f32; 3]) {
        let Some(index) = self.index_of(owner).filter(|&i| self.fighting(ctx, i)) else {
            return;
        };
        ctx.host.teleport(owner, vec3(at));
        client::play_sound("player/orb2", vec3(at), 1.0);
        let health = players::health(owner).unwrap_or(0);
        let left = health.saturating_sub(common::PEARL_DAMAGE).max(1);
        self.fighters[index].health = left;
        ctx.host.set_health(owner, left);
    }

    /// The timeline: the generators rise, the beds go, the round ends.
    fn timeline(&mut self, ctx: &mut Ctx, elapsed: u64) {
        if !elapsed.is_multiple_of(TICKS_PER_SECOND) {
            return;
        }
        let secs = elapsed / TICKS_PER_SECOND;
        let Some(&(_, event)) = common::TIMELINE.iter().find(|&&(at, _)| at == secs) else {
            return;
        };
        match event {
            Event::End => {
                self.finish(ctx);
                return;
            }
            Event::BedsGone => {
                for t in 0..self.sides.len() {
                    self.break_bed(ctx, t, None);
                }
            }
            _ => {}
        }
        let sub = format!("{}.sub", event.key());
        let (sound, pitch) = match event {
            Event::BedsGone | Event::SuddenDeath => ("weather/thunder_far1", 0.8),
            _ => ("ui/boss_bar", 1.0),
        };
        for player in ctx.connected() {
            ctx.host
                .show_title_lang(player, &lang(event.key(), &[]), &lang(&sub, &[]));
            ctx.host.play_sound_for(player, sound, 1.0, pitch);
            ctx.host
                .tell_lang(player, &lang(&format!("{}.chat", event.key()), &[]));
        }
    }

    /// `/bedwars`, the operators', for a show or a test that reaches the end of a round in
    /// seconds: `skip <seconds>` jumps the clock of the round ahead, what its timeline holds in
    /// between played at once (the generators rise, the beds go, the dragons come at the next
    /// tick); `break <player>` breaks the bed of that player's team, as the author would with a
    /// sword when it plays on another team.
    fn operator_command(
        &mut self,
        ctx: &mut Ctx,
        args: &[String],
        author: PlayerId,
    ) -> Result<String, String> {
        let usage = || client::lang_line("bedwars.command.usage", &[]);
        if !self.playing() {
            return Err(client::lang_line("bedwars.command.no_round", &[]));
        }
        match args {
            [verb, secs] if verb == "skip" => {
                let secs: u64 = secs
                    .parse()
                    .ok()
                    .filter(|&secs| secs > 0)
                    .ok_or_else(usage)?;
                Ok(self.skip(ctx, secs))
            }
            [verb, name] if verb == "break" => {
                let t = self
                    .fighters
                    .iter()
                    .find(|f| ctx.name(f.player).eq_ignore_ascii_case(name))
                    .map(|f| f.team)
                    .ok_or_else(|| client::lang_line("bedwars.command.no_player", &[name]))?;
                if !self.sides[t].bed {
                    return Err(client::lang_line(
                        "bedwars.command.no_bed",
                        &[TEAMS[t].name],
                    ));
                }
                let by = self
                    .index_of(author)
                    .filter(|&i| self.fighters[i].team != t);
                self.break_bed(ctx, t, by);
                Ok(client::lang_line(
                    "bedwars.command.broken",
                    &[TEAMS[t].name],
                ))
            }
            _ => Err(usage()),
        }
    }

    /// The clock of the round `secs` ahead (to its end at most), the events of the timeline
    /// passed meanwhile played in their order; the answer to the operator.
    fn skip(&mut self, ctx: &mut Ctx, secs: u64) -> String {
        let Step::Playing { start, skipped } = self.step else {
            return String::new();
        };
        let from = self.elapsed(ctx) / TICKS_PER_SECOND;
        let secs = secs.min(common::TIMELINE[common::TIMELINE.len() - 1].0);
        self.step = Step::Playing {
            start,
            skipped: skipped + secs * TICKS_PER_SECOND,
        };
        let to = from + secs;
        for &(at, _) in common::TIMELINE.iter() {
            if at > from && at <= to && self.playing() {
                self.timeline(ctx, at * TICKS_PER_SECOND);
            }
        }
        client::lang_line("bedwars.command.skipped", &[&clock(to * TICKS_PER_SECOND)])
    }

    /// The teams put out, and the end once one is left.
    fn outs(&mut self, ctx: &mut Ctx) {
        for t in 0..self.sides.len() {
            let side = &self.sides[t];
            if side.out_order == 0 && !side.bed && self.standing(ctx, t) == 0 {
                self.outs += 1;
                self.sides[t].out_order = self.outs;
                self.team_out(ctx, t);
                // its chest is anyone's once it is out, as on the big servers
                world::set_chest_team(pos(self.base(t).team_chest()), None);
            }
        }
        let standing = (0..self.sides.len())
            .filter(|&t| self.standing(ctx, t) > 0)
            .count();
        if standing <= 1 {
            self.finish(ctx);
        }
    }

    /// The items the mod takes the right clicks of: the throws, the golden apple, the feather of
    /// the leap and the instant tower.
    const USED: [&'static str; 6] = [
        common::FIREBALL,
        common::BRIDGE_EGG,
        common::RIFT_PEARL,
        common::GOLDEN_APPLE,
        common::LEAP,
        common::TOWER,
    ];

    /// A right click holding a fireball, a bridge egg, a rift pearl, a golden apple, a feather of
    /// the leap or an instant tower.
    fn throw(&mut self, host: &mut dyn Host, ctx_alive: bool, player: PlayerId, used: ItemId) {
        if !self.playing() || !ctx_alive {
            return;
        }
        let Some(index) = self
            .index_of(player)
            .filter(|&i| self.fighters[i].back_at.is_none())
        else {
            return;
        };
        let (Some(body), Some(look)) = (host.position(player), host.look(player)) else {
            return;
        };
        let eyes = [body.x, body.y + EYES, body.z];
        let look = arr(look);
        let name = Self::USED.into_iter().find(|&name| item(name) == used);
        let Some(name) = name else {
            return;
        };
        if players::take_item(player, used, 1) == 0 {
            return;
        }
        match name {
            common::FIREBALL => {
                let at = [0, 1, 2].map(|i| eyes[i] + look[i] * 0.8);
                // in blocks per second, as the server flies it
                let speed = common::FIREBALL_SPEED * TICKS_PER_SECOND as f32;
                let velocity = look.map(|v| v * speed);
                let launched =
                    host.launch_fireball(player, vec3(at), vec3(velocity), common::FIREBALL_TICKS);
                if let Some(id) = launched {
                    self.fireballs.push(Fireball {
                        id: kept(id),
                        owner: player,
                    });
                }
                host.set_cooldown(player, used, common::FIREBALL_COOLDOWN);
                client::play_sound("mob/ember_mother/approach", vec3(eyes), 0.8);
            }
            common::BRIDGE_EGG => {
                let feet = [body.x, body.y - PLAYER_HEIGHT / 2.0, body.z];
                let cells = common::egg_cells(feet, [look[0], look[2]]);
                self.bridges.push(Bridge {
                    team: self.fighters[index].team,
                    cells,
                });
                client::play_sound("bow/loose", vec3(eyes), 0.8);
            }
            common::GOLDEN_APPLE => {
                let health = players::health(player).unwrap_or(0);
                let healed = (health + common::APPLE_HEAL).min(20);
                self.fighters[index].health = healed;
                host.set_health(player, healed);
                host.add_effect(player, Effect::Regeneration, 2, common::APPLE_REGEN_TICKS);
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                host.play_sound_for(player, "player/eat1", 1.0, 1.1);
            }
            common::LEAP => {
                host.add_effect(
                    player,
                    Effect::JumpBoost,
                    common::LEAP_LEVEL,
                    common::LEAP_TICKS,
                );
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                host.play_sound_for(player, "player/bounce", 0.8, 1.2);
            }
            common::TOWER => {
                let feet = [body.x, body.y - PLAYER_HEIGHT / 2.0, body.z];
                self.towers.push(Tower {
                    team: self.fighters[index].team,
                    owner: player,
                    cells: common::tower_cells(feet),
                    ladders: Vec::new(),
                    ladder_way: [0, 0],
                });
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                client::play_sound("player/rising_column", vec3(eyes), 1.0);
            }
            _ => {
                let at = [0, 1, 2].map(|i| eyes[i] + look[i] * 0.6);
                self.flying.push(Flying {
                    owner: player,
                    flight: Flight {
                        at,
                        velocity: look.map(|v| v * common::PEARL_SPEED),
                    },
                    ticks: 0,
                });
                host.set_cooldown(player, used, PEARL_COOLDOWN);
                client::play_sound("bow/loose", vec3(eyes), 1.0);
            }
        }
    }

    /// The shop of the keeper `counter` as the fighter `index` sees it.
    fn shop(&self, index: usize, open: bool, counter: Counter) -> Shop {
        let holding = self.holding(index);
        // the quick buy is edited at the shopkeeper's only
        let editing =
            counter == Counter::Items && self.extras.editing(self.fighters[index].player).is_some();
        let offer = |ware: Ware| {
            let offer = ware.offer(&holding);
            let (note, arg) = &offer.note;
            ShopOffer {
                id: ware.id(),
                goods: item(offer.goods),
                goods_count: offer.count,
                name: lang(offer.name, &[]),
                cost: item(offer.cost.0.item()),
                cost_count: offer.cost.1,
                note: lang(note, &[arg]),
                enabled: offer.enabled || editing,
                enchanted: ware.enchanted(),
            }
        };
        let tabs = counter
            .tabs()
            .iter()
            .map(|&tab| {
                let offers = match tab {
                    Tab::Quick => self.quick_offers(index, offer),
                    tab => common::WARES
                        .iter()
                        .filter(|w| w.tab() == tab)
                        .map(|&w| offer(w))
                        .collect(),
                };
                ShopTab {
                    name: lang(tab.key(), &[]),
                    icon: item(tab.icon()),
                    offers,
                }
            })
            .collect();
        Shop {
            title: match editing {
                false => lang(counter.title(), &[TEAMS[holding.team].name]),
                true => lang("bedwars.shop.edit", &[]),
            },
            command: "buy".to_string(),
            tabs,
            open,
        }
    }

    /// `/buy <offer>`: the fighter pays and gets the ware, near a keeper who sells it (the
    /// shopkeeper the items, the keeper of the upgrades the upgrades and the traps).
    fn buy(&mut self, ctx: &mut Ctx, player: PlayerId, id: Option<u32>) -> Result<String, String> {
        let index = self
            .index_of(player)
            .filter(|&i| self.playing() && self.fighting(ctx, i))
            .ok_or_else(|| client::lang_line("bedwars.command.not_playing", &[]))?;
        if let Some(answer) = self.quick_click(ctx, index, id) {
            return answer;
        }
        let ware = id
            .and_then(Ware::of)
            .ok_or_else(|| client::lang_line("bedwars.command.no_offer", &[]))?;
        let counter = ware.counter();
        let near = Self::feet(ctx.host, player).is_some_and(|at| self.near_keeper(at, counter));
        if !near {
            return Err(client::lang_line(counter.too_far(), &[]));
        }
        let offer = ware.offer(&self.holding(index));
        let (resource, price) = offer.cost;
        let cost = item(resource.item());
        if !offer.enabled || players::count_item(player, cost) < price {
            ctx.host
                .play_sound_for(player, "ui/trade_refused", 1.0, 1.0);
            return Ok(String::new());
        }
        players::take_item(player, cost, price);
        let team = self.fighters[index].team;
        let goods = item(offer.goods);
        match ware {
            Ware::StoneSword | Ware::IronSword | Ware::DiamondSword => {
                players::take_item(player, item("wooden_sword"), 1);
                ctx.host.give_item(player, goods, 1);
            }
            Ware::BronzeArmour | Ware::IronArmour | Ware::DiamondArmour => {
                let old = common::ARMOUR[self.fighters[index].armour as usize];
                let tier = match ware {
                    Ware::BronzeArmour => 1,
                    Ware::IronArmour => 2,
                    _ => 3,
                };
                self.fighters[index].armour = tier;
                for piece in common::ARMOUR[tier as usize] {
                    ctx.host.equip(player, item(piece));
                }
                for piece in old {
                    players::take_item(player, item(piece), 1);
                }
            }
            Ware::Pickaxe => {
                let f = &mut self.fighters[index];
                if f.pickaxe > 0 {
                    players::take_item(player, item(common::PICKAXES[f.pickaxe as usize - 1]), 1);
                }
                f.pickaxe += 1;
                ctx.host.give_item(player, goods, 1);
            }
            Ware::Axe => {
                let f = &mut self.fighters[index];
                if f.axe > 0 {
                    players::take_item(player, item(common::AXES[f.axe as usize - 1]), 1);
                }
                f.axe += 1;
                ctx.host.give_item(player, goods, 1);
            }
            Ware::PowerBow => {
                self.fighters[index].power = true;
                ctx.host.give_item(player, goods, 1);
            }
            Ware::Sharpness
            | Ware::Protection
            | Ware::Haste
            | Ware::Forge
            | Ware::HealPool
            | Ware::Alarm
            | Ware::Snare
            | Ware::Rally
            | Ware::DragonBuff => {
                self.upgrade(ctx, team, index, ware);
            }
            _ => ctx.host.give_item(player, goods, offer.count),
        }
        self.enchant(ctx.host, index);
        ctx.host.play_sound_for(player, "ui/trade_done", 1.0, 1.0);
        // the shop as it is now, its tiers risen
        let shop = self.shop(index, false, counter);
        ctx.host.set_shop(player, Some(&shop));
        Ok(String::new())
    }

    /// A team upgrade or a trap, bought by the fighter `buyer` for its team `t`: told to the
    /// team, put on all of its fighters.
    fn upgrade(&mut self, ctx: &mut Ctx, t: usize, buyer: usize, ware: Ware) {
        let side = &mut self.sides[t];
        match ware {
            Ware::Sharpness => side.upgrades.sharpness = true,
            Ware::Protection => side.upgrades.protection += 1,
            Ware::Haste => side.upgrades.haste += 1,
            Ware::Forge => side.upgrades.forge += 1,
            Ware::HealPool => side.upgrades.heal_pool = true,
            Ware::Alarm => side.traps.push(Trap::Alarm),
            Ware::Snare => side.traps.push(Trap::Snare),
            Ware::DragonBuff => side.upgrades.dragon_buff = true,
            _ => side.traps.push(Trap::Rally),
        }
        let name = ctx.name(self.fighters[buyer].player);
        let told = lang("bedwars.chat.upgrade", &[&name, ware.key()]);
        for index in 0..self.fighters.len() {
            if self.fighters[index].team != t {
                continue;
            }
            ctx.host.tell_lang(self.fighters[index].player, &told);
            if self.fighting(ctx, index) {
                self.enchant(ctx.host, index);
            }
        }
    }
}

impl Game for BedWars {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(reg: &mut Registry) -> Self {
        reg.on_blocks();
        reg.command_for_all("buy", "/buy <offer>");
        reg.command_for_all("qb", "/qb [<slot> <ware> | reset]");
        // the operators': the clock of the round jumped ahead
        reg.command("bedwars", "/bedwars skip <seconds> | break <player>");
        // the void and the others are the danger: no hunger, no mob of its own, nothing
        // dropped on a death (the killer takes the resources), the day held
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("natural_regen", true),
            ("fall_damage", true),
            ("item_drops", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the slide alone, as fair for all; nothing that saves a player knocked
            // off the edge (a ledge grabbed, a wall kicked, wings, a hook) nor that flies over
            // the fight
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("bouncing", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        // laid at once, so that the players wait in its gallery
        let [x, y, z] = common::MAP_AT;
        let mut arena = Arena::new(MAPS[0].name, BlockPos { x, y, z }, 0);
        if let Err(err) = arena.lay(&mut ModHost) {
            log::warn(&format!("the map could not be laid: {err}"));
        }
        let soft = TEAMS
            .iter()
            .flat_map(|team| [team.wool, team.clay])
            .chain(["oak_planks", "ladder"])
            .filter(|name| common::blast_breaks(name))
            .map(block)
            .collect();
        BedWars {
            arena,
            map: 0,
            blocks: Blocks {
                beds: TEAMS.iter().map(|team| block(team.bed)).collect(),
                soft,
            },
            mode: Mode::of(2, 2),
            step: Step::Idle,
            fighters: Vec::new(),
            sides: Vec::new(),
            outs: 0,
            smiths: Vec::new(),
            keepers: Vec::new(),
            cues: Vec::new(),
            shown: Default::default(),
            placed: BTreeSet::new(),
            diamonds: [0; 4],
            crystals: 0,
            flying: Vec::new(),
            fireballs: Vec::new(),
            bridges: Vec::new(),
            lit: Vec::new(),
            towers: Vec::new(),
            extras: wares::Extras::default(),
        }
    }

    fn settings(&self) -> Settings {
        // two a team, the default (`settings_with` follows the option)
        let least = common::min_players(2) as u32;
        let most = common::max_players(2) as u32;
        let map = self.map();
        let mut settings = Settings::new("bedwars.name", least, most, vec3(common::WAITING_SPAWN));
        // The roll and the slide, lent and locked (`docs/design/accessories.md`)
        settings.loadout = Some(loadouts::RUNNER.map(item).to_vec());
        settings.stage = vec3([0.5, common::FEET_Y, 0.5]);
        settings.stage_radius = map.stage_radius();
        settings.replay_secs = 3;
        // the goal names the map
        settings.intro_goal = map.goal.to_string();
        settings.intro_rules = vec![
            rule(TEAMS[0].bed, "bedwars.intro.bed"),
            rule("iron_ingot", "bedwars.intro.shop"),
            rule("diamond", "bedwars.intro.upgrades"),
        ];
        settings
    }

    /// The players of a team: one, each its base, two (the default), three or four; and the
    /// map, at random (the default) or one by its name.
    fn options(&self) -> Vec<GameOption> {
        let sizes = [
            ("solo", "bedwars.option.team_size.solo"),
            ("duo", "bedwars.option.team_size.duo"),
            ("trio", "bedwars.option.team_size.trio"),
            ("squad", "bedwars.option.team_size.squad"),
        ];
        let size = GameOption::new(TEAM_SIZE, "bedwars.option.team_size", &sizes);
        let keys: Vec<(String, String)> = std::iter::once(RANDOM_MAP)
            .chain(MAPS.iter().map(|map| map.name))
            .map(|name| (name.to_string(), format!("bedwars.option.map.{name}")))
            .collect();
        let maps: Vec<(&str, &str)> = keys
            .iter()
            .map(|(name, key)| (name.as_str(), key.as_str()))
            .collect();
        let map = GameOption::new(MAP_OPTION, "bedwars.option.map", &maps);
        vec![size.with_default("duo"), map.with_default(RANDOM_MAP)]
    }

    /// A round lasts up to 13 minutes: never a series.
    fn has_series(&self) -> bool {
        false
    }

    /// A player's colour in the results, the replay and the camera's list: its team's, of the
    /// eight.
    fn colour(&self, _: &Ctx, player: PlayerId) -> Option<u32> {
        self.team_of(player).map(|t| TEAMS[t].colour)
    }

    /// A team a base: 2 to 8 players one a team, 4 to 16 two a team, 6 to 18 three, 8 to 16
    /// four (`common::min_players`, `common::max_players`).
    fn settings_with(&self, mut settings: Settings, choices: &[(String, String)]) -> Settings {
        let per_team = common::per_team(options::choice(choices, TEAM_SIZE));
        settings.min_players = common::min_players(per_team) as u32;
        settings.max_players = common::max_players(per_team) as u32;
        settings
    }

    /// The map of the round: the one the option names, or one drawn among those but the last,
    /// laid over the last if it changed, before the camera of the intro shows it.
    fn on_intro(&mut self, ctx: &mut Ctx) {
        let index = common::maps::pick(ctx.option(MAP_OPTION), ctx.now(), self.map);
        self.lay_map(ctx.host, index);
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        let per_team = common::per_team(ctx.option(TEAM_SIZE));
        self.mode = Mode::of(players.len(), per_team);
        // the members of a group of the network play in one team
        let teams = ctx.party_teams(&players, &self.mode.usual());
        self.fighters = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Fighter {
                player,
                team: teams[i],
                back_at: None,
                armour: 0,
                pickaxe: 0,
                axe: 0,
                power: false,
                health: 20,
                last_hit: None,
                kills: 0,
                finals: 0,
                beds: 0,
                shield_until: 0,
                cause: Cause::Melee,
                seen: None,
                quiet_until: 0,
            })
            .collect();
        let mode = self.mode;
        // a team short of a player (the lone one of three, five or seven) starts as the others
        self.sides = (0..mode.teams)
            .map(|_| Side {
                bed: true,
                ..Side::default()
            })
            .collect();
        self.lay_bases(ctx.host);
        self.keep_team_chests();
        self.extras = wares::Extras::default();
        let now = ctx.now();
        for index in 0..self.fighters.len() {
            let Fighter { player, team, .. } = self.fighters[index];
            // a death comes back through the gallery
            ctx.host
                .set_spawn(player, Some(vec3(common::WAITING_SPAWN)));
            ctx.host
                .set_team(player, Some(&TEAMS[team].name["bedwars.team.".len()..]));
            // its own, empty: what it put in a round before is not of this one
            players::clear_ender_chest(player);
            self.send_home(ctx.host, index, now);
        }
        self.smiths = vec![None; self.mode.teams];
        self.keepers = vec![None; self.mode.teams];
        self.upkeep(ctx, now);
        self.step = Step::Playing {
            start: now,
            skipped: 0,
        };
        self.greet(ctx, now);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        if !self.playing() {
            return;
        }
        let now = ctx.now();
        let elapsed = self.elapsed(ctx);
        let void = common::void_y(elapsed / TICKS_PER_SECOND);
        self.players(ctx, now, void);
        self.hits(ctx, now);
        self.generators(elapsed);
        self.flights(ctx, now);
        self.tnts(ctx, now);
        self.creatures(ctx, now, elapsed);
        if elapsed.is_multiple_of(TICKS_PER_SECOND) {
            self.upkeep(ctx, now);
        }
        self.present(ctx, elapsed);
        self.timeline(ctx, elapsed);
        if self.step != Step::Over {
            self.outs(ctx);
        }
    }

    /// While its bed stands, a player comes back through the gallery; once it is broken, the
    /// death is final. Its killer (or the last who struck it) takes its resources.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let Some(index) = self.index_of(player) else {
            ctx.eliminate(player);
            return;
        };
        let now = ctx.now();
        let team = self.fighters[index].team;
        let struck = self.fighters[index]
            .last_hit
            .filter(|&(_, at)| now.saturating_sub(at) <= common::LAST_HIT_SECS * TICKS_PER_SECOND)
            .map(|(by, _)| by);
        // a blow of the game's own credit (a strike, an arrow) not seen by `hits`: a strike
        if killer.is_some_and(|by| struck != Some(by)) {
            self.fighters[index].cause = Cause::Melee;
        }
        let killer = killer
            .or(struck)
            .and_then(|by| self.index_of(by))
            .filter(|&k| self.fighters[k].team != team);
        let void = common::void_y(self.elapsed(ctx) / TICKS_PER_SECOND);
        let fell = Self::feet(ctx.host, player).is_some_and(|at| at[1] < void + 2.0);
        let bed = self.sides[team].bed && self.playing();
        self.end_shield(ctx.host, index);
        let f = &mut self.fighters[index];
        f.last_hit = None;
        f.pickaxe = common::tool_after_death(f.pickaxe);
        f.axe = common::tool_after_death(f.axe);
        // the resources go to the killer
        if let Some(k) = killer {
            let by = self.fighters[k].player;
            for resource in Resource::ALL {
                let id = item(resource.item());
                let taken = players::take_item(player, id, u32::MAX);
                if taken > 0 {
                    ctx.host.give_item(by, id, taken);
                    let key = format!("bedwars.loot.{}", resource.key());
                    ctx.host.tell_lang(by, &lang(&key, &[&taken.to_string()]));
                }
            }
            // a loot is not the forge's: never shared
            self.recount(ctx.host, k);
            if bed {
                self.fighters[k].kills += 1;
                ctx.host.play_sound_for(by, "bow/hit_player", 1.0, 1.0);
            } else {
                self.fighters[k].finals += 1;
                ctx.host.play_sound_for(by, "combat/critical", 1.0, 0.8);
                ctx.host.show_title_lang(
                    by,
                    &lang("", &[]),
                    &lang("bedwars.final_kill", &[&ctx.name(player)]),
                );
            }
        }
        self.death_feedback(ctx, index, killer, fell, !bed);
        self.fighters[index].seen = None;
        if bed {
            ctx.host.respawn(player);
        } else {
            ctx.eliminate(player);
            // back at once, to watch from the gallery
            ctx.host.respawn(player);
            ctx.host.show_title_lang(
                player,
                &lang("bedwars.out", &[]),
                &lang("bedwars.out.sub", &[]),
            );
        }
    }

    /// Back from a death, in the gallery: to its base a few seconds later.
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.set_build_zones(player, None);
        ctx.host.clear_inventory(player);
        ctx.host.set_shop(player, None);
        self.fighters[index].back_at = Some(ctx.now() + common::RESPAWN_SECS * TICKS_PER_SECOND);
        let left = common::RESPAWN_SECS.to_string();
        ctx.host.show_title_lang(
            player,
            &lang("bedwars.dead", &[]),
            &lang("bedwars.back_in", &[&left]),
        );
    }

    /// A block placed: kept where blocks may go, else taken back to its placer's hand.
    fn on_block_placed(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        let at = [x, y, z];
        if self.playing() && !common::protected(self.map(), at) {
            // a TNT lights itself at once
            if block(common::TNT) == event.block {
                let lit = ctx.host.prime_tnt(event.pos, common::TNT_FUSE_TICKS, false);
                if let Some(id) = lit {
                    self.lit.push(LitTnt {
                        id,
                        owner: event.player,
                    });
                }
                return;
            }
            self.placed.insert(at);
            return;
        }
        world::set_block(event.pos, AIR);
        if let Some(given) = rustcraft_modapi::content::item_of(event.block) {
            ctx.host.give_item(event.player, given, 1);
        }
        self.bar_for(ctx, event.player, &lang("bedwars.no_place", &[]));
    }

    /// What a player breaks: a block placed goes for good (to the breaker's hand), an enemy's
    /// bed breaks, its own stays, and the map is put back.
    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        let at = [x, y, z];
        let playing = self.playing();
        if playing && self.placed.remove(&at) {
            if let Some(given) = rustcraft_modapi::content::item_of(event.block) {
                ctx.host.give_item(event.player, given, 1);
            }
            return;
        }
        let bed = (0..self.sides.len()).find(|&t| self.base(t).bed().contains(&at));
        if let (true, Some(t)) = (playing, bed) {
            let breaker = self.index_of(event.player);
            let mine = breaker.is_some_and(|i| self.fighters[i].team == t);
            if self.sides[t].bed && !mine && breaker.is_some() {
                self.break_bed(ctx, t, breaker);
                return;
            }
            if mine {
                self.bar_for(ctx, event.player, &lang("bedwars.own_bed", &[]));
            }
            // a bed breaks whole: it comes back whole, turned
            if self.sides[t].bed {
                Self::restore_bed(ctx.host, self.base(t));
            }
            return;
        }
        // the map stays as it is
        world::set_block(event.pos, event.block);
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player)
            && self
                .index_of(player)
                .is_some_and(|i| self.fighters[i].back_at.is_none())
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let scores: Vec<TeamScore> = (0..self.sides.len())
            .map(|t| TeamScore {
                standing: self.standing(ctx, t) > 0,
                out_order: self.sides[t].out_order,
                bed: self.sides[t].bed,
                finals: self
                    .fighters
                    .iter()
                    .filter(|f| f.team == t)
                    .map(|f| f.finals)
                    .sum(),
            })
            .collect();
        let places = common::placements(&scores);
        let winners = places.iter().filter(|&&p| p == 1).count();
        self.fighters
            .iter()
            .map(|f| Standing {
                player: f.player,
                placement: places[f.team],
                won: places[f.team] == 1 && winners == 1,
                score: i64::from(f.kills + f.finals),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the map as it was saved, what the last round left gone.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear(ctx.host);
        self.empty_team_chests();
        if let Err(err) = self.arena.lay(ctx.host) {
            ctx.host
                .log(&format!("the map could not be put back: {err}"));
        }
        self.step = Step::Idle;
        self.fighters.clear();
        self.sides.clear();
        self.outs = 0;
        self.placed.clear();
        self.diamonds = [0; 4];
        self.crystals = 0;
    }

    /// The time to the next event, and each team's bed and players.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let elapsed = self.elapsed(ctx);
        let mine = self.team_of(viewer);
        let teams: Vec<HudTeam> = self
            .sides
            .iter()
            .enumerate()
            .map(|(t, side)| HudTeam {
                players: self.standing(ctx, t),
                bed: side.bed,
                mine: mine == Some(t),
            })
            .collect();
        // six scores at most: past six teams, the viewer's and the counts of all
        let count = |label: &str, left: usize, of: usize| HudEntry {
            label: label.to_string(),
            value: format!("{left}/{of}"),
            color: HUD_COUNT_COLOUR,
            you: false,
            out: left == 0,
        };
        let entries = common::hud_chips(&teams)
            .into_iter()
            .map(|chip| match chip {
                Chip::Team(t) => {
                    let HudTeam { players, bed, .. } = teams[t];
                    let value = match (players, bed) {
                        (0, _) => "bedwars.hud.out".to_string(),
                        // a value is 16 characters at most: its keys are short
                        (n, true) => format!("bedwars.hud.b{}", n.min(4)),
                        (n, false) => format!("bedwars.hud.n{}", n.min(4)),
                    };
                    HudEntry {
                        label: TEAMS[t].name.to_string(),
                        value,
                        color: TEAMS[t].colour,
                        you: mine == Some(t),
                        out: players == 0,
                    }
                }
                Chip::TeamsLeft { left, of } => count("bedwars.hud.teams", left, of),
                Chip::BedsLeft { left, of } => count("bedwars.hud.beds", left, of),
            })
            .collect();
        let secs = elapsed / TICKS_PER_SECOND;
        let (left, objective) = match common::next_event(secs) {
            Some((event, left)) => (
                left * TICKS_PER_SECOND - elapsed % TICKS_PER_SECOND,
                format!(
                    "bedwars.hud.next.{}",
                    &event.key()["bedwars.event.".len()..]
                ),
            ),
            None => (0, "bedwars.hud.last".to_string()),
        };
        Some(RoundHud {
            clock: clock(left),
            urgent: left <= 30 * TICKS_PER_SECOND,
            entries,
            objective,
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let f = self.fighters.iter().find(|f| f.player == standing.player);
        let (kills, finals, beds) = f.map_or((0, 0, 0), |f| (f.kills, f.finals, f.beds));
        ResultLine {
            score: format!("{kills}/{finals}/{beds}"),
            stat: "bedwars.results.line".to_string(),
        }
    }

    /// The kills, final kills and beds broken of the player.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(f) = self.fighters.iter().find(|f| f.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("kills".to_string(), i64::from(f.kills)),
            ("final_kills".to_string(), i64::from(f.finals)),
            ("beds".to_string(), i64::from(f.beds)),
        ]
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let elapsed = self.elapsed(ctx);
        let mine = self.team_of(viewer);
        let rows: Vec<Row> = self
            .sides
            .iter()
            .enumerate()
            .map(|(t, side)| Row {
                name: TEAMS[t].name,
                tag: TEAMS[t].tag,
                bed: side.bed,
                players: self.standing(ctx, t),
                mine: mine == Some(t),
            })
            .collect();
        let secs = elapsed / TICKS_PER_SECOND;
        let next = common::next_event(secs)
            .map(|(event, left)| (common::event_key(event), clock(left * TICKS_PER_SECOND)));
        let counts = self.index_of(viewer).map(|i| {
            [
                self.fighters[i].kills,
                self.fighters[i].finals,
                self.fighters[i].beds,
            ]
        });
        let void = common::void_y(secs);
        let rising = (void > common::FALL_Y).then_some(void as i32);
        common::sidebar(
            next.as_ref().map(|(name, clock)| (*name, clock.as_str())),
            rising,
            self.map().key,
            &rows,
            counts,
        )
    }

    fn command(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        match name {
            "buy" => {
                let id = args.first().and_then(|a| a.parse().ok());
                self.buy(ctx, player, id)
            }
            "qb" => self.quick_command(player, args),
            "bedwars" => self.operator_command(ctx, args, player),
            _ => Err(client::lang_line("minigame.command.nothing", &[name])),
        }
    }
}

/// The game, with the right clicks on the keepers and those holding a throw, which the kit
/// does not pass on, and the cues of its presentation played each tick.
struct TheBedWars {
    kit: MiniGame<BedWars>,
}

impl TheBedWars {
    fn playing(&self, player: PlayerId) -> bool {
        self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(player)
                .is_some_and(|member| member.alive())
    }
}

impl Gameplay for TheBedWars {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<BedWars> as Gameplay>::init(reg);
        for name in BedWars::USED {
            reg.on_use_item(item(name));
        }
        for counter in Counter::ALL {
            reg.on_use_mob(mob(counter.kind()));
        }
        for name in wares::USED {
            reg.on_use_item(item(name));
        }
        for kind in [DEFENDER_KIND, BUG_KIND, DRAGON_KIND] {
            reg.think(mob(kind));
        }
        TheBedWars { kit }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let alive = self.playing(event.player);
        let now = self.kit.state().last_now.unwrap_or(0);
        let game = self.kit.game_mut();
        if game.use_ware(&mut ModHost, alive, event.player, event.item, now) {
            return;
        }
        self.kit
            .game_mut()
            .throw(&mut ModHost, alive, event.player, event.item);
    }

    fn use_mob(&mut self, event: MobUseEvent) {
        if !self.playing(event.player) {
            return;
        }
        let game = self.kit.game();
        let Some(index) = game
            .index_of(event.player)
            .filter(|&i| game.fighters[i].back_at.is_none() && game.playing())
        else {
            return;
        };
        // a shop opened shows the quick buy to buy from, not to edit
        self.kit.game_mut().extras.stop_editing(event.player);
        let game = self.kit.game();
        let shop = game.shop(index, true, BedWars::counter_of(event.kind));
        ModHost.set_shop(event.player, Some(&shop));
        ModHost.play_sound_for(event.player, "ui/trade_open", 1.0, 1.0);
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        Gameplay::command(&mut self.kit, name, args, player)
    }

    /// The Dream Defenders, the bed bugs and the dragons (`mobs`): they go at the players of the
    /// other teams fighting.
    fn think(&mut self, kind: MobKind, mobs: &[MobView]) -> Vec<(MobId, Intent)> {
        let game = self.kit.game();
        let foes: Vec<Foe> = game
            .fighters
            .iter()
            .filter(|f| f.back_at.is_none() && self.playing(f.player))
            .filter(|f| players::mode(f.player) == Some(GameMode::Survival))
            .filter_map(|f| {
                Some(Foe {
                    player: f.player,
                    team: f.team,
                    at: arr(players::position(f.player)?),
                })
            })
            .collect();
        self.kit.game_mut().think(kind, mobs, &foes)
    }

    fn tick(&mut self, now: u64) {
        Gameplay::tick(&mut self.kit, now);
        // the sounds and lines a few ticks on, the end's after the round's last tick
        self.kit.game_mut().play_cues(&mut ModHost, now);
    }

    fn player_joined(&mut self, player: PlayerId) {
        Gameplay::player_joined(&mut self.kit, player);
    }

    fn player_left(&mut self, player: PlayerId) {
        Gameplay::player_left(&mut self.kit, player);
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        Gameplay::player_died(&mut self.kit, player, killer);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        Gameplay::player_respawned(&mut self.kit, player);
    }

    fn block_broken(&mut self, event: BlockEvent) {
        Gameplay::block_broken(&mut self.kit, event);
    }

    fn block_placed(&mut self, event: BlockEvent) {
        Gameplay::block_placed(&mut self.kit, event);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        Gameplay::queue_result(&mut self.kit, player, outcome);
    }

    fn report_result(&mut self, credited: Result<Vec<rustcraft_modapi::network::Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(TheBedWars);
