//! The Abyss's gameplay, as the pack's `gameplay.wasm`: `/locate abyss` finds the shaft, a
//! player who enters a band of it is shown its title, once, and the life of the precipice lives
//! there: the swifts along the wall and the parasols out of the Veil at night
//! (`common::life`, whose orders this carries out).

use common::life::parasols::{self, Parasol};
use common::life::swifts::{self, Swift};
use common::life::{Order, Seen, View, P3};
use common::{Band, Box3, Shape};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The ticks between two looks at where the players are: for the titles of the bands and the
/// creatures that appear around them.
const LOOK_TICKS: u32 = 20;
/// The height `/locate abyss` answers: just over the lip.
const LOCATE_Y: i32 = 80;

/// The Abyss's state: the bands each player was shown the title of, and what each creature
/// remembers.
pub struct Abyss {
    /// For each player, the bands it entered: a bit per band (`band_bit`).
    shown: Vec<(PlayerId, u8)>,
    /// The shape of the shaft, the worldgen's, worked out in `init`, which reads the world's
    /// ground. Not saved: it is a function of the seed.
    shape: Shape,
    /// The kinds of the swift and the parasol, resolved in `init`.
    swift: MobKind,
    parasol: MobKind,
    /// What each swift and each parasol that `think` was told of remembers, by id.
    swifts: Vec<(u128, Swift)>,
    parasols: Vec<(u128, Parasol)>,
}

/// The state as it is saved: `Abyss`'s memories, the contract's records as plain numbers.
#[derive(Serialize, Deserialize)]
struct Saved {
    shown: Vec<(PlayerId, u8)>,
    swifts: Vec<SavedSwift>,
    parasols: Vec<SavedParasol>,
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

    /// Makes the swifts and the parasols that the players around call for appear.
    fn people(&self, now: u64) {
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
    }
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.locate_place("abyss");
        reg.every(LOOK_TICKS);
        let (swift, parasol) = (mob("abyss_swift"), mob("abyss_parasol"));
        reg.think(swift);
        reg.think(parasol);
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &reserved(),
        );
        Self {
            shown: Vec::new(),
            shape: Shape::new(site, &terrain::surface_height),
            swift,
            parasol,
            swifts: Vec::new(),
            parasols: Vec::new(),
        }
    }

    /// Shows the titles of the bands, and peoples the shaft around the players.
    fn tick(&mut self, now: u64) {
        self.show_titles();
        self.people(now);
    }

    /// What the swifts or the parasols do (`common::life`): a creature told `Remove` leaves
    /// the world.
    fn think(&mut self, kind: MobKind, awake: &[MobView]) -> Vec<(MobId, Intent)> {
        let now = world::now();
        let views: Vec<View> = awake
            .iter()
            .map(|mob| View {
                id: id_of(mob.id),
                at: [mob.position.x, mob.position.y, mob.position.z],
                health: mob.health,
            })
            .collect();
        let (players, seen) = players_seen();
        let orders = if kind == self.swift {
            swifts::think(&self.shape, now, &mut self.swifts, &views)
        } else if kind == self.parasol {
            parasols::think(&self.shape, now, &mut self.parasols, &views, &seen)
        } else {
            return Vec::new();
        };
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
            .collect()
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
    }
}

rustcraft_modapi::gameplay!(Abyss);
