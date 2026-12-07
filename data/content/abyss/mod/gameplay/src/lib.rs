//! The Abyss's gameplay, as the pack's `gameplay.wasm`: `/locate abyss` finds the shaft, a
//! player who enters a band of it is shown its title, once, and the life of the precipice lives
//! there: the swifts along the wall, the parasols out of the Veil at night, and the wyverns
//! and la Vieille on their nests, after whoever breaks one of their eggs (`common::life`, whose
//! orders this carries out). A wyvern fed `TAME_FEEDS` lantern fruits by a player is tamed for
//! them (`mobs::tame`): it then waits where it is, out of the life of the precipice, and carries
//! its owner, and anyone behind, as a flying mount of the engine (`mount: true`).
//!
//! A creature a player put with a spawn egg (`mobs::hatched`) is out of that life: it lives
//! around its egg point, anywhere in the world, and is never removed (the `think_hatched`s).
//! Its wyverns are fed and tamed as the wild ones.

use common::life::parasols::{self, Parasol};
use common::life::swifts::{self, Swift};
use common::life::wyverns::{self, State, Wyvern};
use common::life::{self, Order, Seen, View, P3};
use common::{Band, Box3, Shape, REACH};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The ticks between two looks at where the players are: for the titles of the bands and the
/// creatures that appear around them.
const LOOK_TICKS: u32 = 20;
/// The height `/locate abyss` answers: just over the lip.
const LOCATE_Y: i32 = 80;
/// The height around which the wyverns of the shaft are counted, within `REACH`.
const SHAFT_Y: f32 = 50.0;
/// The lantern fruits a wyvern eats before it is tamed for the player who fed it the last.
const TAME_FEEDS: u8 = 3;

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
    }
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.locate_place("abyss");
        reg.every(LOOK_TICKS);
        reg.on_blocks();
        // its right clicks are the pack's: feeding it, riding it once tamed
        let (swift, parasol) = (mob("abyss_swift"), mob("abyss_parasol"));
        let (wyvern, matriarch) = (mob("abyss_wyvern"), mob("abyss_matriarch"));
        for kind in [swift, parasol, wyvern, matriarch] {
            reg.think(kind);
        }
        reg.on_use_mob(wyvern);
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &reserved(),
        );
        Self {
            shown: Vec::new(),
            shape: Shape::for_life(site, &terrain::surface_height),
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
        }
    }

    /// Shows the titles of the bands, and peoples the shaft around the players.
    fn tick(&mut self, now: u64) {
        self.show_titles();
        self.people(now);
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

    /// A right click on a wyvern: tamed, it seats the player (its owner ahead, anyone behind);
    /// wild, a lantern fruit in hand feeds it, and the `TAME_FEEDS`th tames it for the player.
    fn use_mob(&mut self, event: MobUseEvent) {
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

    /// An egg a player broke sends la Vieille, and the wyverns of the nests around, after it.
    fn block_broken(&mut self, event: BlockEvent) {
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
        state::to_bytes(&Saved {
            shown: self.shown.clone(),
            swifts,
            parasols,
            wyverns: self.wyverns.iter().map(SavedWyvern::new).collect(),
            matriarchs: self.matriarchs.iter().map(SavedWyvern::new).collect(),
            wyvern_days: self.wyvern_days.clone(),
            matriarch_days: self.matriarch_days.clone(),
        })
    }

    /// A state that does not decode, such as one saved before the creatures, leaves the
    /// default: the titles are shown again, and the creatures are remembered anew.
    fn load(&mut self, bytes: &[u8]) {
        let Some(saved) = state::from_bytes::<Saved>(bytes) else {
            return;
        };
        let id = |(hi, lo)| id_of(MobId { hi, lo });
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
