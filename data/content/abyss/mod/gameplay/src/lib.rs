//! The Abyss's gameplay, as the pack's `gameplay.wasm`: `/locate abyss` finds the shaft, a
//! player who enters a band of it is shown its title, once, and the life of the precipice lives
//! there: the swifts along the wall, the parasols out of the Veil at night, and the wyverns
//! and la Vieille on their nests, after whoever breaks one of their eggs (`common::life`, whose
//! orders this carries out). A wyvern fed `TAME_FEEDS` lantern fruits by a player is tamed for
//! them (`mobs::tame`): it then waits where it is, out of the life of the precipice, and carries
//! its owner, and anyone behind, as a flying mount of the engine (`mount: true`). Under the
//! Veil (docs/design/abyss-creatures.md), the garden tortoises graze, give their garden to a
//! right click once a day and lay their eggs, the weavers weave their webs and attack only
//! whoever breaks one or hurts them, the root prowlers stalk the players on the roots and pounce
//! at a back turned, and at night the mist snatchers drag down into the Veil whoever holds no
//! light (`players::held`, `players::off_hand`). The Veil Serpent swims its ring in the Veil and
//! breaches at dawn; fed five lantern fruits, it trusts a player, and catches them once a day
//! when they fall fast into the Veil, setting them down unhurt on safe ground over it (the falls
//! are watched every 4 ticks, `tick`). `/summon` puts one of the pack's creatures at a point, for
//! the pictures of the places (`mod/creatures.txt`).
//!
//! A creature a player put with a spawn egg (`mobs::hatched`) is out of that life: it lives
//! around its egg point, anywhere in the world, and is never removed (the `think_hatched`s).
//! Its wyverns are fed and tamed as the wild ones.

use common::life::deep::Probe;
use common::life::parasols::{self, Parasol};
use common::life::prowlers::{self, Prowler};
use common::life::serpents::{self, Catch, Ring, Serpent, Trust};
use common::life::snatchers::{self, Grab, Snatcher};
use common::life::swifts::{self, Swift};
use common::life::tortoises::{self, Tortoise};
use common::life::weavers::{self, Spot, Weaver, Web};
use common::life::wyverns::{self, State, Wyvern};
use common::life::{self, Order, Seen, View, P3, PLAYER_HALF_HEIGHT, THINK_TICKS};
use common::{Band, Box3, Shape, REACH};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::{content, terrain};

/// The ticks between two looks at where the players are: for the titles of the bands and the
/// creatures that appear around them.
const LOOK_TICKS: u32 = 20;
/// The height `/locate abyss` answers: just over the lip.
const LOCATE_Y: i32 = 80;
/// The height around which the wyverns of the shaft are counted, within `REACH`.
const SHAFT_Y: f32 = 50.0;
/// The lantern fruits a wyvern eats before it is tamed for the player who fed it the last.
const TAME_FEEDS: u8 = 3;
/// The creatures `/summon` puts in the world: the pack's kinds.
const CREATURES: [&str; 9] = [
    "abyss_swift",
    "abyss_parasol",
    "abyss_wyvern",
    "abyss_matriarch",
    "abyss_tortoise",
    "abyss_weaver",
    "abyss_prowler",
    "abyss_snatcher",
    "abyss_serpent",
];
const SUMMON_USAGE: &str = "/summon <creature of the Abyss> <x> <y> <z>";

/// The Abyss's state: the bands each player was shown the title of, and what each creature
/// remembers.
pub struct Abyss {
    /// For each player, the bands it entered: a bit per band (`band_bit`).
    shown: Vec<(PlayerId, u8)>,
    /// The shape of the shaft as its creatures see it (`Shape::for_life`): the worldgen's
    /// nests, colonies, thermals and deck, worked out in `init`, which reads the world's ground.
    /// Not saved: it is a function of the seed.
    shape: Shape,
    /// The kinds of the swift, the parasol, the wyvern and la Vieille, and the wyvern's egg,
    /// resolved in `init`.
    swift: MobKind,
    parasol: MobKind,
    wyvern: MobKind,
    matriarch: MobKind,
    egg: BlockId,
    /// What each swift, parasol, wyvern and matriarch that `think` was told of remembers, by id.
    swifts: Vec<(u128, Swift)>,
    parasols: Vec<(u128, Parasol)>,
    wyverns: Vec<(u128, Wyvern)>,
    matriarchs: Vec<(u128, Wyvern)>,
    /// What each wyvern and matriarch hatched from a spawn egg remembers, by id: kept apart
    /// from the wild ones', so that nothing of the wild life ever sees it. Not saved: only a
    /// defence under way is lost to a restart.
    hatched_wyverns: Vec<(u128, Wyvern)>,
    hatched_matriarchs: Vec<(u128, Wyvern)>,
    /// For each nest, the last day it called for wyverns, and for la Vieille
    /// (`wyverns::spawns`).
    wyvern_days: Vec<Option<u64>>,
    matriarch_days: Vec<Option<u64>>,
    /// The lantern fruit, which tames a wyvern.
    fruit: ItemId,
    /// The fruits each wild wyvern was fed, by id. Not saved: a restart starts the count again,
    /// while a tamed wyvern keeps its owner with the engine's mob.
    fed: Vec<(u128, u8)>,
    /// The creatures under the Veil: the kinds of the tortoise and the weaver, what each
    /// remembers, and the blocks and items they live by.
    tortoise: MobKind,
    weaver: MobKind,
    tortoises: Vec<(u128, Tortoise)>,
    weavers: Vec<(u128, Weaver)>,
    /// The webs the weavers planned (`weavers::weave`): an orphaned one is the home of the
    /// next weaver near it.
    webs: Vec<Web>,
    /// The root prowler and the mist snatcher, and what each remembers (never saved: a prowler
    /// starts again round where it is, the snatchers go by day).
    prowler: MobKind,
    snatcher: MobKind,
    prowlers: Vec<(u128, Prowler)>,
    snatchers: Vec<(u128, Snatcher)>,
    deep: Deep,
    /// The Veil Serpent: its kind and its ring; what each one remembers, by id (their ids
    /// saved: one may sleep far from every player, and be put back by a player); what it knows
    /// of each player (saved); the day the shaft last called for one (saved); where each player
    /// was at the last look at the falls, and when; and the players being caught.
    serpent: MobKind,
    ring: Ring,
    serpents: Vec<(u128, Serpent)>,
    trust: Vec<(PlayerId, Trust)>,
    serpent_day: Option<u64>,
    falls: Vec<(PlayerId, P3, u64)>,
    catches: Vec<(PlayerId, Catch)>,
    /// The kinds `/summon` knows, by name.
    creatures: Vec<(&'static str, MobKind)>,
}

/// The blocks and items of the creatures under the Veil.
#[derive(Clone, Copy)]
struct Deep {
    /// The plants a walker goes through, as through air: the floor's tall grass and ferns.
    plants: [BlockId; 2],
    grass: BlockId,
    root: BlockId,
    /// What a strand of web neither goes through nor holds to: water, the plants that stand
    /// on the ground, the eggs.
    soft: [BlockId; 9],
    tortoise_egg: BlockId,
    web: BlockId,
    glowcap: ItemId,
    blossom: ItemId,
}

impl Deep {
    /// Whether a walker goes through the cell: air, or a plant.
    fn clear(self, cell: [i32; 3]) -> bool {
        let block = block_at(cell);
        block == AIR || self.plants.contains(&block)
    }

    /// The world as a tortoise's spawn or egg looks at it: the grass under the air.
    fn grass(self) -> Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool> {
        Probe {
            ground: move |cell| block_at(cell) == self.grass,
            air: move |cell| self.clear(cell),
        }
    }

    /// The world as a weaver's spawn looks at it: the roots under the air.
    fn roots(self) -> Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool> {
        Probe {
            ground: move |cell| block_at(cell) == self.root,
            air: move |cell| self.clear(cell),
        }
    }

    /// The world as a prowler stands on it: any block but air, the plants, the soft ones and
    /// the webs, under the air.
    fn ground(self) -> Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool> {
        Probe {
            ground: move |cell| {
                let block = block_at(cell);
                block != AIR && block != self.web && !self.soft.contains(&block)
            },
            air: move |cell| self.clear(cell),
        }
    }

    /// Whether a player's body goes through the cell, dragged by a snatcher: air, a plant, a
    /// web.
    fn passed(self, cell: [i32; 3]) -> bool {
        self.clear(cell) || block_at(cell) == self.web
    }

    /// The world as a weaver's web looks at it: any block but air, web and the soft ones holds a
    /// strand (the lianas and hanging roots too, hung from what holds them).
    fn spot(self, cell: [i32; 3]) -> Spot {
        match block_at(cell) {
            AIR => Spot::Air,
            block if block == self.web => Spot::Web,
            block if self.soft.contains(&block) => Spot::Other,
            _ => Spot::Anchor,
        }
    }
}

/// The block at a cell.
fn block_at([x, y, z]: [i32; 3]) -> BlockId {
    world::get_block(BlockPos { x, y, z })
}

/// How many of `blocks` are within `radius` of `at`, along each axis, counted up to `limit`.
fn count_around([x, y, z]: [i32; 3], radius: i32, block: BlockId, limit: u32) -> u32 {
    let region = Region {
        min: BlockPos {
            x: x - radius,
            y: y - radius,
            z: z - radius,
        },
        max: BlockPos {
            x: x + radius,
            y: y + radius,
            z: z + radius,
        },
    };
    world::find_in_box(region, &[block], limit).len() as u32
}

/// The state as it is saved: `Abyss`'s memories, the contract's records as plain numbers.
#[derive(Serialize, Deserialize)]
struct Saved {
    shown: Vec<(PlayerId, u8)>,
    swifts: Vec<SavedSwift>,
    parasols: Vec<SavedParasol>,
    wyverns: Vec<SavedWyvern>,
    matriarchs: Vec<SavedWyvern>,
    wyvern_days: Vec<Option<u64>>,
    matriarch_days: Vec<Option<u64>>,
}

/// The state as it is saved since the creatures under the Veil: the state before them, then
/// theirs. A state saved before them is read as `Saved` alone (`Abyss::load`).
#[derive(Serialize, Deserialize)]
struct SavedDeep {
    first: Saved,
    tortoises: Vec<SavedTortoise>,
    weavers: Vec<SavedWeaver>,
}

/// The state as it is saved since the webs are kept in mind: `SavedDeep`, then the webs, each
/// its `flat` and its hub. A state saved before is read as `SavedDeep`, with no web.
#[derive(Serialize, Deserialize)]
struct SavedWebs {
    deep: SavedDeep,
    webs: Vec<(u8, [i32; 3])>,
}

/// The state as it is saved since the Veil Serpent: `SavedWebs`, then the serpents' ids, the
/// day the shaft last called for one, and what it knows of each player: the fruits it was fed
/// and the day it last caught them. A state saved before is read as `SavedWebs`.
#[derive(Serialize, Deserialize)]
struct SavedSerpents {
    webs: SavedWebs,
    serpents: Vec<(u64, u64)>,
    day: Option<u64>,
    trust: Vec<(PlayerId, u8, Option<u64>)>,
}

/// A tortoise of `Abyss::tortoises` as it is saved: its id's two halves, then its `Tortoise`.
#[derive(Serialize, Deserialize)]
struct SavedTortoise {
    id: (u64, u64),
    home: P3,
    harvested: Option<u64>,
    laid: Option<u64>,
}

/// A weaver of `Abyss::weavers` as it is saved: its id's two halves, then its `Weaver`.
#[derive(Serialize, Deserialize)]
struct SavedWeaver {
    id: (u64, u64),
    home: P3,
    /// Its web's `flat` and hub.
    web: Option<(u8, [i32; 3])>,
    health: u32,
    anger: Option<(u64, u64)>,
}

/// A swift of `Abyss::swifts` as it is saved: its id's two halves, then its `Swift`.
#[derive(Serialize, Deserialize)]
struct SavedSwift {
    id: (u64, u64),
    colony: u16,
    phase: f32,
}

/// A parasol of `Abyss::parasols` as it is saved: its id's two halves, then its `Parasol`.
#[derive(Serialize, Deserialize)]
struct SavedParasol {
    id: (u64, u64),
    height: f32,
    day: Option<u64>,
}

/// A wyvern of `Abyss::wyverns` or `Abyss::matriarchs` as it is saved: its id's two halves,
/// then its `Wyvern`, its state as its index in `STATES`.
#[derive(Serialize, Deserialize)]
struct SavedWyvern {
    id: (u64, u64),
    nest: u16,
    state: u8,
    since: u64,
    health: u32,
    prey: Option<u64>,
}

/// The states of a wyvern, in the order their indices are saved.
const STATES: [State; 7] = [
    State::Soar,
    State::Roost,
    State::Ring,
    State::Guard,
    State::Climb,
    State::Defend,
    State::Wrath,
];

impl SavedWyvern {
    fn new(&(id, w): &(u128, Wyvern)) -> Self {
        SavedWyvern {
            id: halves(id),
            nest: w.nest,
            state: STATES.iter().position(|&s| s == w.state).unwrap_or(0) as u8,
            since: w.since,
            health: w.health,
            prey: w.prey,
        }
    }

    /// The wyvern saved; an unknown state is soaring.
    fn wyvern(&self) -> (u128, Wyvern) {
        let (hi, lo) = self.id;
        let wyvern = Wyvern {
            nest: self.nest,
            state: STATES
                .get(self.state as usize)
                .copied()
                .unwrap_or(State::Soar),
            since: self.since,
            health: self.health,
            prey: self.prey,
        };
        (id_of(MobId { hi, lo }), wyvern)
    }
}

/// The boxes the engine reserved, which the site keeps away from.
fn reserved() -> Vec<Box3> {
    terrain::reserved()
        .iter()
        .map(|r| ([r.min.x, r.min.y, r.min.z], [r.max.x, r.max.y, r.max.z]))
        .collect()
}

/// The bit of `band` in the bands a player entered.
fn band_bit(band: Band) -> u8 {
    match band {
        Band::Rim => 1,
        Band::HangingWoods => 2,
        Band::DrownedCaves => 4,
        Band::InvertedForest => 8,
    }
}

/// The engine's id of a mob as one number, and back.
fn id_of(id: MobId) -> u128 {
    (u128::from(id.hi) << 64) | u128::from(id.lo)
}

fn halves(id: u128) -> (u64, u64) {
    ((id >> 64) as u64, id as u64)
}

fn mob_id(id: u128) -> MobId {
    let (hi, lo) = halves(id);
    MobId { hi, lo }
}

fn vec3([x, y, z]: P3) -> Vec3 {
    Vec3 { x, y, z }
}

/// The players, and how the creatures see them, in the same order.
fn players_seen() -> (Vec<PlayerId>, Vec<Seen>) {
    players::all()
        .into_iter()
        .filter_map(|player| {
            let at = players::position(player)?;
            let hurt = matches!(
                players::mode(player),
                Some(GameMode::Survival | GameMode::Adventure)
            );
            let alive = players::health(player).is_some_and(|health| health > 0);
            let seen = Seen {
                at: [at.x, at.y, at.z],
                prey: hurt && alive,
            };
            Some((player, seen))
        })
        .unzip()
}

impl Abyss {
    /// Shows each player who entered a band for the first time the title of that band.
    fn show_titles(&mut self) {
        let site = self.shape.site;
        for player in players::all() {
            let Some(at) = players::position(player) else {
                continue;
            };
            let Some(band) = common::band(
                &site,
                at.x.floor() as i32,
                at.y.floor() as i32,
                at.z.floor() as i32,
            ) else {
                continue;
            };
            let bit = band_bit(band);
            let seen = match self.shown.iter_mut().find(|(id, _)| *id == player) {
                Some((_, seen)) => seen,
                None => {
                    self.shown.push((player, 0));
                    &mut self.shown.last_mut().expect("pushed above").1
                }
            };
            if *seen & bit == 0 {
                *seen |= bit;
                let title = match band {
                    Band::Rim => "The Rim",
                    Band::HangingWoods => "The Hanging Woods",
                    Band::DrownedCaves => "The Drowned Caves",
                    Band::InvertedForest => "The Inverted Forest",
                };
                client::show_title(player, title, "");
            }
        }
    }

    /// Makes the swifts, the parasols and the wyverns that the players around call for appear.
    fn people(&mut self, now: u64) {
        let (_, seen) = players_seen();
        let (swift, parasol) = (self.swift, self.parasol);
        let count = |kind: MobKind| move |at: P3, radius: f32| mobs::count(kind, vec3(at), radius);
        for at in swifts::spawns(&self.shape, now, &seen, count(swift)) {
            mobs::spawn(swift, vec3(at));
        }
        let is_air = |[x, y, z]: [i32; 3]| world::get_block(BlockPos { x, y, z }) == AIR;
        for at in parasols::spawns(&self.shape, now, &seen, count(parasol), is_air) {
            mobs::spawn(parasol, vec3(at));
        }
        let site = self.shape.site;
        let middle = vec3([site.x as f32 + 0.5, SHAFT_Y, site.z as f32 + 0.5]);
        for (kind, known, days, matriarch) in [
            (self.wyvern, &self.wyverns, &mut self.wyvern_days, false),
            (
                self.matriarch,
                &self.matriarchs,
                &mut self.matriarch_days,
                true,
            ),
        ] {
            let in_shaft = mobs::count(kind, middle, REACH as f32);
            let shape = &self.shape;
            let before = days.clone();
            for (nest, at) in wyverns::spawns(shape, now, matriarch, &seen, known, in_shaft, days) {
                // its chunk not loaded yet (a player just came): the nest calls again at the
                // next look, not at the next dawn
                if mobs::spawn(kind, vec3(at)).is_none() {
                    days[nest] = before.get(nest).copied().flatten();
                }
            }
        }
        let (tortoise, weaver) = (self.tortoise, self.weaver);
        let deep = self.deep;
        for at in tortoises::spawns(&self.shape, now, &seen, count(tortoise), &deep.grass()) {
            mobs::spawn(tortoise, vec3(at));
        }
        let (roots, webs) = (deep.roots(), &self.webs);
        for at in weavers::spawns(&self.shape, now, &seen, count(weaver), &roots, webs) {
            mobs::spawn(weaver, vec3(at));
        }
        let (prowler, snatcher) = (self.prowler, self.snatcher);
        for at in prowlers::spawns(&self.shape, now, &seen, count(prowler), &roots) {
            mobs::spawn(prowler, vec3(at));
        }
        for at in snatchers::spawns(&self.shape, now, &seen, count(snatcher), is_air) {
            mobs::spawn(snatcher, vec3(at));
        }
        self.serpent_comes(now, &seen);
    }

    /// The Veil Serpent: one appears when the shaft calls for it, and one asleep far from every
    /// player is put back where it comes to one (`serpents::spawn`, `serpents::relocate`).
    fn serpent_comes(&mut self, now: u64, seen: &[Seen]) {
        let is_air = |[x, y, z]: [i32; 3]| world::get_block(BlockPos { x, y, z }) == AIR;
        let site = self.shape.site;
        let veil = (common::VEIL_TOP + common::VEIL_BOTTOM) as f32 / 2.0;
        let middle = vec3([site.x as f32 + 0.5, veil, site.z as f32 + 0.5]);
        // the ones dead or removed are forgotten
        self.serpents
            .retain(|&(id, _)| mobs::position(mob_id(id)).is_some());
        let in_shaft = mobs::count(self.serpent, middle, REACH as f32);
        let before = self.serpent_day;
        let (shape, ring) = (&self.shape, &self.ring);
        if let Some(feet) = serpents::spawn(
            shape,
            ring,
            now,
            seen,
            in_shaft,
            &mut self.serpent_day,
            is_air,
        ) {
            match mobs::spawn(self.serpent, vec3(feet)) {
                Some(id) => self.serpents.push((id_of(id), Serpent::default())),
                // its chunk not loaded yet: the shaft calls again at the next look
                None => self.serpent_day = before,
            }
        }
        for slot in 0..self.serpents.len() {
            let id = self.serpents[slot].0;
            let Some(at) = mobs::position(mob_id(id)) else {
                continue;
            };
            let at = [at.x, at.y, at.z];
            let Some(feet) = serpents::relocate(&self.shape, &self.ring, now, at, seen, is_air)
            else {
                continue;
            };
            if let Some(new) = mobs::spawn(self.serpent, vec3(feet)) {
                mobs::remove(mob_id(id));
                self.serpents[slot] = (id_of(new), Serpent::default());
            }
        }
    }

    /// Every look (`THINK_TICKS`): the players the serpent holds are held, then set down on safe
    /// ground over the Veil (`serpents::set_down`); a player it trusts who falls fast into the
    /// Veil is caught (`serpents::falls_through`), once a day.
    fn watch_falls(&mut self, now: u64) {
        let (players, seen) = players_seen();
        let probe = self.deep.ground();
        let shape = &self.shape;
        self.catches.retain(|&(player, catch)| {
            if !players.contains(&player) {
                return false;
            }
            if let Some(feet) = catch.held(now) {
                players::teleport(player, vec3(feet));
                return true;
            }
            let Some(feet) = serpents::set_down(shape, catch.hold, &probe) else {
                // no ground loaded: held a while more, then let go
                let held = catch
                    .held(now.saturating_sub(2 * serpents::HOLD_TICKS))
                    .is_some();
                if held {
                    let [x, y, z] = catch.hold;
                    players::teleport(player, vec3([x, y - PLAYER_HALF_HEIGHT, z]));
                }
                return held;
            };
            players::teleport(player, vec3(feet));
            client::play_sound("mob/abyss_serpent/cry2", vec3(catch.under()), 1.0);
            client::action_bar_lang(player, &client::lang("abyss.serpent.caught", &[]));
            false
        });
        for (&player, seen) in players.iter().zip(&seen) {
            let before = self
                .falls
                .iter()
                .find(|(known, _, at)| *known == player && *at + THINK_TICKS == now)
                .map(|&(_, at, _)| at);
            let Some(before) = before else {
                continue;
            };
            if !seen.prey
                || self.catches.iter().any(|(held, _)| *held == player)
                || !serpents::falls_through(&self.shape, before, seen.at)
            {
                continue;
            }
            let Some((_, trust)) = self.trust.iter_mut().find(|(known, _)| *known == player) else {
                continue;
            };
            if trust.may_catch(now) {
                trust.catch(now);
                self.catch(player, seen.at, now);
            }
        }
        self.falls = players
            .iter()
            .zip(&seen)
            .map(|(&player, seen)| (player, seen.at, now))
            .collect();
    }

    /// `player`, its centre at `at`, caught at `now`: held there, the serpent under it, swum
    /// there if one is near, else risen there out of the fog (the others removed).
    fn catch(&mut self, player: PlayerId, at: P3, now: u64) {
        let catch = Catch {
            hold: at,
            since: now,
        };
        if let Some(feet) = catch.held(now) {
            players::teleport(player, vec3(feet));
        }
        let under = catch.under();
        let near = self.serpents.iter().any(|&(id, _)| {
            mobs::position(mob_id(id)).is_some_and(|p| {
                let [x, y, z] = under;
                (p.x - x).hypot(p.y - y).hypot(p.z - z) <= serpents::CATCH_NEAR
            })
        });
        if !near {
            let feet = [under[0], under[1] - serpents::HALF_HEIGHT, under[2]];
            if let Some(id) = mobs::spawn(self.serpent, vec3(feet)) {
                for (old, _) in self.serpents.drain(..) {
                    mobs::remove(mob_id(old));
                }
                self.serpents.push((id_of(id), Serpent::default()));
            }
        }
        client::play_sound("mob/abyss_serpent/cry1", vec3(under), 1.0);
        self.catches.push((player, catch));
    }

    /// A right click on the serpent: a lantern fruit in hand feeds it, and the fifth makes it
    /// trust the player; one that trusts the player already says so, and eats no more.
    fn feed_serpent(&mut self, player: PlayerId, mob: MobId) {
        if self
            .trust
            .iter()
            .any(|(known, trust)| *known == player && trust.trusted())
        {
            client::action_bar_lang(player, &client::lang("abyss.serpent.trusted", &[]));
            return;
        }
        if players::held(player) != Some(self.fruit)
            || players::take_item(player, self.fruit, 1) == 0
        {
            return;
        }
        let trust = match self.trust.iter_mut().find(|(known, _)| *known == player) {
            Some((_, trust)) => trust,
            None => {
                self.trust.push((player, Trust::default()));
                &mut self.trust.last_mut().expect("pushed above").1
            }
        };
        let fed = trust.feed().unwrap_or(serpents::FEEDS);
        if let Some(at) = mobs::position(mob) {
            client::play_sound("mob/abyss_serpent/cry1", at, 0.8);
        }
        let text = if fed < serpents::FEEDS {
            let (fed, needed) = (fed.to_string(), serpents::FEEDS.to_string());
            client::lang("abyss.serpent.fed", &[&fed, &needed])
        } else {
            client::lang("abyss.serpent.trusts", &[])
        };
        client::action_bar_lang(player, &text);
    }

    /// Whether `player` holds a light in either hand: an item whose block gives light (a
    /// torch, a glowcap, living amber), or a lantern fruit.
    fn holds_light(&self, player: PlayerId) -> bool {
        [players::held(player), players::off_hand(player)]
            .into_iter()
            .flatten()
            .any(|item| item == self.fruit || content::item_light(item) > 0)
    }

    /// What the snatchers do to the players they hold (`snatchers::think`): a grab hurts, with
    /// a cry; a drag moves the player, still, so that no fall adds up.
    fn hold(&self, grabs: &[Grab], players: &[PlayerId]) {
        for grab in grabs {
            let Some(&player) = players.get(grab.player as usize) else {
                continue;
            };
            if grab.hurt > 0 {
                if let Some(health) = players::health(player) {
                    players::set_health(player, health.saturating_sub(grab.hurt));
                }
                if let Some(at) = players::position(player) {
                    client::play_sound("mob/abyss_snatcher/cry1", at, 0.9);
                }
            }
            if let Some(to) = grab.to {
                players::teleport(player, vec3(to));
            }
        }
    }

    /// The tortoises of `views` that lay their egg of the day: on the grass beside each, while
    /// fewer than `EGG_CAP` eggs lie around it.
    fn lay_eggs(&mut self, now: u64, views: &[View]) {
        let deep = self.deep;
        for view in views {
            let Some((_, t)) = self.tortoises.iter_mut().find(|(id, _)| *id == view.id) else {
                continue;
            };
            if !tortoises::lays(t, view.id, now) {
                continue;
            }
            let Some(spot) = tortoises::egg_spot(view.at, &deep.grass()) else {
                continue;
            };
            let eggs = count_around(
                spot,
                tortoises::EGG_RADIUS,
                deep.tortoise_egg,
                tortoises::EGG_CAP,
            );
            if eggs < tortoises::EGG_CAP {
                let [x, y, z] = spot;
                world::set_block(BlockPos { x, y, z }, deep.tortoise_egg);
            }
        }
    }

    /// The cells of web the weavers of `views` lay at `now` (`weavers::weave`).
    fn weave(&mut self, now: u64, views: &[View], players: &[Seen]) {
        let deep = self.deep;
        let webs = &mut self.webs;
        let laid = weavers::weave(now, &mut self.weavers, views, players, webs, |c| {
            deep.spot(c)
        });
        for [x, y, z] in laid {
            world::set_block(BlockPos { x, y, z }, deep.web);
        }
    }

    /// A right click on a tortoise: its garden's crop, once a world day, or a line saying
    /// nothing is ripe yet.
    fn harvest(&mut self, player: PlayerId, mob: MobId) {
        let id = id_of(mob);
        let Some(at) = mobs::position(mob) else {
            return;
        };
        let slot = match self.tortoises.iter().position(|(known, _)| *known == id) {
            Some(slot) => slot,
            None => {
                self.tortoises.push((id, Tortoise::new([at.x, at.y, at.z])));
                self.tortoises.len() - 1
            }
        };
        let Some(crop) = tortoises::harvest(&mut self.tortoises[slot].1, id, world::now()) else {
            client::action_bar_lang(player, &client::lang("abyss.tortoise.unripe", &[]));
            return;
        };
        client::play_sound("mob/abyss_tortoise/cry1", at, 0.6);
        for (item, count) in [
            (self.deep.glowcap, crop.glowcaps),
            (self.deep.blossom, crop.blossoms),
            (self.fruit, crop.fruits),
        ] {
            if count > 0 {
                players::give_item(player, item, count);
            }
        }
    }
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.locate_place("abyss");
        // the falls into the Veil are watched every think; the rest, every look
        reg.every(THINK_TICKS as u32);
        reg.on_blocks();
        // its right clicks are the pack's: feeding it, riding it once tamed
        let (swift, parasol) = (mob("abyss_swift"), mob("abyss_parasol"));
        let (wyvern, matriarch) = (mob("abyss_wyvern"), mob("abyss_matriarch"));
        let (tortoise, weaver) = (mob("abyss_tortoise"), mob("abyss_weaver"));
        let (prowler, snatcher) = (mob("abyss_prowler"), mob("abyss_snatcher"));
        let serpent = mob("abyss_serpent");
        for kind in [
            swift, parasol, wyvern, matriarch, tortoise, weaver, prowler, snatcher, serpent,
        ] {
            reg.think(kind);
        }
        // a tortoise's right click is its harvest
        reg.on_use_mob(wyvern);
        reg.on_use_mob(tortoise);
        // the serpent's, its feeding
        reg.on_use_mob(serpent);
        reg.command("summon", SUMMON_USAGE);
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &reserved(),
        );
        let shape = Shape::for_life(site, &terrain::surface_height);
        Self {
            shown: Vec::new(),
            ring: serpents::ring(&shape),
            shape,
            swift,
            parasol,
            wyvern,
            matriarch,
            egg: block("abyss_wyvern_egg"),
            swifts: Vec::new(),
            parasols: Vec::new(),
            wyverns: Vec::new(),
            matriarchs: Vec::new(),
            hatched_wyverns: Vec::new(),
            hatched_matriarchs: Vec::new(),
            wyvern_days: Vec::new(),
            matriarch_days: Vec::new(),
            fruit: item("abyss_lantern_fruit"),
            fed: Vec::new(),
            tortoise,
            weaver,
            tortoises: Vec::new(),
            weavers: Vec::new(),
            webs: Vec::new(),
            prowler,
            snatcher,
            prowlers: Vec::new(),
            snatchers: Vec::new(),
            serpent,
            serpents: Vec::new(),
            trust: Vec::new(),
            serpent_day: None,
            falls: Vec::new(),
            catches: Vec::new(),
            deep: Deep {
                plants: [block("tall_grass"), block("fern")],
                grass: block("grass"),
                root: block("abyss_root"),
                soft: [
                    "water",
                    "tall_grass",
                    "fern",
                    "reed",
                    "abyss_glowcap",
                    "abyss_blossom",
                    "abyss_plume",
                    "abyss_lantern_fruit_pod",
                    "abyss_tortoise_egg",
                ]
                .map(block),
                tortoise_egg: block("abyss_tortoise_egg"),
                web: block("abyss_web"),
                glowcap: item("abyss_glowcap"),
                blossom: item("abyss_blossom"),
            },
            creatures: CREATURES.iter().map(|&name| (name, mob(name))).collect(),
        }
    }

    /// Shows the titles of the bands, and peoples the shaft around the players.
    fn tick(&mut self, now: u64) {
        if now.is_multiple_of(u64::from(LOOK_TICKS)) {
            self.show_titles();
            self.people(now);
        }
        self.watch_falls(now);
    }

    /// What the swifts, the parasols, the wyverns or la Vieille do (`common::life`): a
    /// creature told `Remove` leaves the world. The hatched ones (`mobs::hatched`) are kept
    /// from the wild life's `think`s and its memories, and live by the `think_hatched`s.
    fn think(&mut self, kind: MobKind, awake: &[MobView]) -> Vec<(MobId, Intent)> {
        let now = world::now();
        // a tamed wyvern is out of the life of the precipice: it waits for its owner
        let (tamed, awake): (Vec<&MobView>, Vec<&MobView>) = awake
            .iter()
            .partition(|mob| kind == self.wyvern && mobs::owner(mob.id).is_some());
        let views: Vec<View> = awake
            .iter()
            .map(|mob| View {
                id: id_of(mob.id),
                at: [mob.position.x, mob.position.y, mob.position.z],
                health: mob.health,
            })
            .collect();
        let egg = |id: u128| mobs::hatched(mob_id(id)).map(|p| [p.x, p.y, p.z]);
        let (views, hatched) = life::split(&views, egg);
        let (players, seen) = players_seen();
        let orders = if kind == self.swift {
            let mut orders = swifts::think(&self.shape, now, &mut self.swifts, &views);
            orders.extend(swifts::think_hatched(now, &hatched));
            orders
        } else if kind == self.parasol {
            let mut orders = parasols::think(&self.shape, now, &mut self.parasols, &views, &seen);
            orders.extend(parasols::think_hatched(now, &hatched));
            orders
        } else if kind == self.wyvern || kind == self.matriarch {
            let matriarch = kind == self.matriarch;
            let (memory, hatched_memory) = if matriarch {
                (&mut self.matriarchs, &mut self.hatched_matriarchs)
            } else {
                (&mut self.wyverns, &mut self.hatched_wyverns)
            };
            let mut orders =
                wyverns::think(&self.shape, now, matriarch, memory, &views, &seen, &players);
            orders.extend(wyverns::think_hatched(
                now,
                matriarch,
                hatched_memory,
                &hatched,
                &seen,
            ));
            orders
        } else if kind == self.tortoise {
            let orders = tortoises::think(now, &mut self.tortoises, &views);
            self.lay_eggs(now, &views);
            orders
        } else if kind == self.weaver {
            let orders = weavers::think(now, &mut self.weavers, &views, &seen, &players);
            self.weave(now, &views, &seen);
            orders
        } else if kind == self.prowler {
            let looks: Vec<P3> = players
                .iter()
                .map(|&p| players::look(p).map_or([0.0; 3], |l| [l.x, l.y, l.z]))
                .collect();
            let probe = self.deep.ground();
            let seen = (&seen[..], &looks[..], &players[..]);
            prowlers::think(now, &mut self.prowlers, &views, seen, &probe)
        } else if kind == self.snatcher {
            let lit: Vec<bool> = players.iter().map(|&p| self.holds_light(p)).collect();
            let deep = self.deep;
            let world = (&seen[..], &lit[..], &players[..]);
            let (orders, grabs) =
                snatchers::think(&self.shape, now, &mut self.snatchers, &views, world, |c| {
                    deep.passed(c)
                });
            self.hold(&grabs, &players);
            orders
        } else if kind == self.serpent {
            let catches: Vec<P3> = self.catches.iter().map(|(_, c)| c.under()).collect();
            let world = (&seen[..], &catches[..]);
            let orders = serpents::think(
                &self.shape,
                &self.ring,
                now,
                &mut self.serpents,
                &views,
                world,
            );
            // one removed astray: the shaft calls for another at once
            if orders.iter().any(|(_, order)| *order == Order::Remove) {
                self.serpent_day = None;
            }
            orders
        } else {
            return Vec::new();
        };
        let waiting = tamed.iter().map(|mob| (mob.id, Intent::Stand));
        orders
            .into_iter()
            .filter_map(|(id, order)| {
                let intent = match order {
                    Order::Keep => Intent::Keep,
                    Order::Stand => Intent::Stand,
                    Order::Wander => Intent::Wander,
                    Order::WalkTo(at) => Intent::WalkTo(vec3(at)),
                    Order::FlyTo(at) => Intent::FlyTo(vec3(at)),
                    Order::Attack(n) => Intent::Attack(*players.get(n as usize)?),
                    Order::Remove => {
                        mobs::remove(mob_id(id));
                        return None;
                    }
                };
                Some((mob_id(id), intent))
            })
            .chain(waiting)
            .collect()
    }

    /// A right click on a tortoise harvests its garden (`Abyss::harvest`). One on a wyvern:
    /// tamed, it seats the player (its owner ahead, anyone behind); wild, a lantern fruit in
    /// hand feeds it, and the `TAME_FEEDS`th tames it for the player.
    fn use_mob(&mut self, event: MobUseEvent) {
        if event.kind == self.tortoise {
            return self.harvest(event.player, event.mob);
        }
        if event.kind == self.serpent {
            return self.feed_serpent(event.player, event.mob);
        }
        if event.kind != self.wyvern {
            return;
        }
        let (player, mob) = (event.player, event.mob);
        if mobs::owner(mob).is_some() {
            mobs::ride(mob, player);
            return;
        }
        if players::held(player) != Some(self.fruit)
            || players::take_item(player, self.fruit, 1) == 0
        {
            return;
        }
        let id = id_of(mob);
        let fed = match self.fed.iter_mut().find(|(fed, _)| *fed == id) {
            Some((_, count)) => count,
            None => {
                self.fed.push((id, 0));
                &mut self.fed.last_mut().expect("pushed above").1
            }
        };
        *fed += 1;
        let count = *fed;
        let at = mobs::position(mob);
        if count < TAME_FEEDS {
            if let Some(at) = at {
                client::play_sound("mob/abyss_wyvern/cry1", at, 0.6);
            }
            let (count, needed) = (count.to_string(), TAME_FEEDS.to_string());
            let text = client::lang("abyss.wyvern.fed", &[&count, &needed]);
            client::action_bar_lang(player, &text);
            return;
        }
        self.fed.retain(|(fed, _)| *fed != id);
        if mobs::tame(mob, Some(player)) {
            client::action_bar_lang(player, &client::lang("abyss.wyvern.tamed", &[]));
        }
    }

    /// An egg a player broke sends la Vieille, and the wyverns of the nests around, after it;
    /// a web, the weavers around.
    fn block_broken(&mut self, event: BlockEvent) {
        if event.block == self.deep.web {
            let BlockPos { x, y, z } = event.pos;
            weavers::web_broken(&mut self.weavers, [x, y, z], event.player, world::now());
        }
        if event.block == self.egg {
            let BlockPos { x, y, z } = event.pos;
            wyverns::egg_broken(
                &self.shape,
                &mut self.wyverns,
                &mut self.matriarchs,
                [x, y, z],
                event.player,
                world::now(),
            );
        }
    }

    /// `/summon <creature> <x> <y> <z>`: one of the pack's creatures, its feet at the point.
    fn command(
        &mut self,
        _name: &str,
        args: &[String],
        _player: PlayerId,
    ) -> Result<String, String> {
        let [name, x, y, z] = args else {
            return Err(SUMMON_USAGE.to_string());
        };
        let Some(&(name, kind)) = self.creatures.iter().find(|(known, _)| known == name) else {
            return Err(format!(
                "{name} is no creature of the Abyss: {}",
                CREATURES.join(", ")
            ));
        };
        let number = |word: &String| word.parse::<f32>().map_err(|_| SUMMON_USAGE.to_string());
        let at = Vec3 {
            x: number(x)?,
            y: number(y)?,
            z: number(z)?,
        };
        mobs::spawn(kind, at)
            .map(|_| format!("Summoned {name}"))
            .ok_or_else(|| format!("No {name} can appear there"))
    }

    /// The centre of the shaft, just over the lip.
    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        let site = self.shape.site;
        (place == "abyss").then_some(BlockPos {
            x: site.x,
            y: LOCATE_Y,
            z: site.z,
        })
    }

    fn save(&self) -> Vec<u8> {
        let swifts = self
            .swifts
            .iter()
            .map(|&(id, swift)| SavedSwift {
                id: halves(id),
                colony: swift.colony,
                phase: swift.phase,
            })
            .collect();
        let parasols = self
            .parasols
            .iter()
            .map(|&(id, parasol)| SavedParasol {
                id: halves(id),
                height: parasol.height,
                day: parasol.day,
            })
            .collect();
        let first = Saved {
            shown: self.shown.clone(),
            swifts,
            parasols,
            wyverns: self.wyverns.iter().map(SavedWyvern::new).collect(),
            matriarchs: self.matriarchs.iter().map(SavedWyvern::new).collect(),
            wyvern_days: self.wyvern_days.clone(),
            matriarch_days: self.matriarch_days.clone(),
        };
        let tortoises = self
            .tortoises
            .iter()
            .map(|&(id, t)| SavedTortoise {
                id: halves(id),
                home: t.home,
                harvested: t.harvested,
                laid: t.laid,
            })
            .collect();
        let weavers = self
            .weavers
            .iter()
            .map(|&(id, w)| SavedWeaver {
                id: halves(id),
                home: w.home,
                web: w.web.map(|web| (web.flat as u8, web.hub)),
                health: w.health,
                anger: w.anger,
            })
            .collect();
        let webs = self
            .webs
            .iter()
            .map(|web| (web.flat as u8, web.hub))
            .collect();
        let webs = SavedWebs {
            deep: SavedDeep {
                first,
                tortoises,
                weavers,
            },
            webs,
        };
        state::to_bytes(&SavedSerpents {
            webs,
            serpents: self.serpents.iter().map(|&(id, _)| halves(id)).collect(),
            day: self.serpent_day,
            trust: self
                .trust
                .iter()
                .map(|&(player, t)| (player, t.fed, t.caught))
                .collect(),
        })
    }

    /// A state that does not decode, such as one saved before the creatures, leaves the
    /// default: the titles are shown again, and the creatures are remembered anew. One saved
    /// before the creatures under the Veil is read without them, one saved before the webs were
    /// kept in mind without the webs, one saved before the serpent without what it knows (a
    /// warning in the log for each layout tried).
    fn load(&mut self, bytes: &[u8]) {
        let id = |(hi, lo)| id_of(MobId { hi, lo });
        let webs = match state::from_bytes::<SavedSerpents>(bytes) {
            Some(saved) => {
                self.serpents = saved
                    .serpents
                    .iter()
                    .map(|&halves| (id(halves), Serpent::default()))
                    .collect();
                self.serpent_day = saved.day;
                self.trust = saved
                    .trust
                    .iter()
                    .map(|&(player, fed, caught)| (player, Trust { fed, caught }))
                    .collect();
                Some(saved.webs)
            }
            None => state::from_bytes::<SavedWebs>(bytes),
        };
        let deep = match webs {
            Some(saved) => {
                self.webs = saved
                    .webs
                    .iter()
                    .map(|&(flat, hub)| Web {
                        flat: usize::from(flat),
                        hub,
                    })
                    .collect();
                Some(saved.deep)
            }
            None => state::from_bytes::<SavedDeep>(bytes),
        };
        let saved = match deep {
            Some(deep) => {
                self.tortoises = deep
                    .tortoises
                    .iter()
                    .map(|t| {
                        let tortoise = Tortoise {
                            home: t.home,
                            harvested: t.harvested,
                            laid: t.laid,
                        };
                        (id(t.id), tortoise)
                    })
                    .collect();
                self.weavers = deep
                    .weavers
                    .iter()
                    .map(|w| {
                        let weaver = Weaver {
                            home: w.home,
                            web: w.web.map(|(flat, hub)| Web {
                                flat: usize::from(flat),
                                hub,
                            }),
                            search: None,
                            health: w.health,
                            anger: w.anger,
                        };
                        (id(w.id), weaver)
                    })
                    .collect();
                deep.first
            }
            None => match state::from_bytes::<Saved>(bytes) {
                Some(saved) => saved,
                None => return,
            },
        };
        self.shown = saved.shown;
        self.swifts = saved
            .swifts
            .into_iter()
            .map(|s| {
                let swift = Swift {
                    colony: s.colony,
                    phase: s.phase,
                };
                (id(s.id), swift)
            })
            .collect();
        self.parasols = saved
            .parasols
            .into_iter()
            .map(|p| {
                let parasol = Parasol {
                    height: p.height,
                    day: p.day,
                };
                (id(p.id), parasol)
            })
            .collect();
        self.wyverns = saved.wyverns.iter().map(SavedWyvern::wyvern).collect();
        self.matriarchs = saved.matriarchs.iter().map(SavedWyvern::wyvern).collect();
        self.wyvern_days = saved.wyvern_days;
        self.matriarch_days = saved.matriarch_days;
    }
}

rustcraft_modapi::gameplay!(Abyss);
