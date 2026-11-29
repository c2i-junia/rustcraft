//! The Abyss's gameplay, as the pack's `gameplay.wasm`. Its seals open when given keys
//! (`seals`), its Drizzle puts the torches out (`drizzle`), and its glass moths fly to the lamps
//! and dim them (`moth`). A player who enters a stratum is shown its title, once; `/locate abyss`
//! finds the shaft, and `/abyss` tells the state of the seals and of the moths.

mod drizzle;
mod moth;
mod seals;

use common::{Site, Stratum};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

pub use moth::{Moth, MOTH_SIGHT, NEST_MOTHS, NEST_RADIUS, SETTLE_THINKS};
pub use seals::KEYS_NEEDED;

/// How `/abyss` is written.
const USAGE: &str = "/abyss | /abyss moth";

/// The ticks between two looks at where the players are, for the titles of the strata.
const TITLE_TICKS: u32 = 20;

/// The Abyss's state: the keys each seal was given, the strata each player was shown the title
/// of, and what each glass moth remembers.
#[derive(Default)]
pub struct Abyss {
    /// The keys given to the mouth's seal and to the second one.
    pub keys: [u32; 2],
    /// For each player, the strata it entered: a bit per stratum (`stratum_bit`).
    pub strata: Vec<(PlayerId, u8)>,
    /// The glass moths that `think` was told of, and what each remembers.
    pub moths: Vec<(MobId, Moth)>,
    /// The site of the shaft, worked out once the world's ground can be read. Not saved: it is
    /// a function of the seed.
    site: Option<Site>,
}

/// The state as it is saved: `Abyss` with the contract's records as plain numbers.
#[derive(Serialize, Deserialize)]
struct Saved {
    keys: [u32; 2],
    strata: Vec<(PlayerId, u8)>,
    moths: Vec<SavedMoth>,
}

/// A moth of `Abyss::moths` as it is saved: its id's two halves, then its `Moth`.
#[derive(Serialize, Deserialize)]
struct SavedMoth {
    id: (u64, u64),
    light: Option<[i32; 3]>,
    settled: u32,
    flying: u32,
    dimmed: u32,
}

impl Abyss {
    /// The site of the shaft. Worked out at the first call, not in `init`: the ground the mod
    /// reads is the world's only once the server set its seed, after `init`.
    fn site(&mut self) -> Site {
        *self
            .site
            .get_or_insert_with(|| common::site(terrain::seed(), terrain::surface_height))
    }

    /// Shows each player who entered a stratum for the first time the title of that stratum.
    fn show_titles(&mut self) {
        let site = self.site();
        for player in players::all() {
            let Some(at) = players::position(player) else {
                continue;
            };
            let Some(stratum) = common::stratum(
                &site,
                at.x.floor() as i32,
                at.y.floor() as i32,
                at.z.floor() as i32,
            ) else {
                continue;
            };
            let bit = stratum_bit(stratum);
            let seen = match self.strata.iter_mut().find(|(id, _)| *id == player) {
                Some((_, seen)) => seen,
                None => {
                    self.strata.push((player, 0));
                    &mut self.strata.last_mut().expect("pushed above").1
                }
            };
            if *seen & bit == 0 {
                *seen |= bit;
                let (title, subtitle) = match stratum {
                    Stratum::Drizzle => ("The Drizzle", "Torches do not last here"),
                    Stratum::Glass => ("The Glass", "Something loves the light"),
                };
                client::show_title(player, title, subtitle);
            }
        }
    }
}

/// The bit of `stratum` in the strata a player entered.
fn stratum_bit(stratum: Stratum) -> u8 {
    match stratum {
        Stratum::Drizzle => 1,
        Stratum::Glass => 2,
    }
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.on_use(block("abyss_seal"));
        reg.on_random_tick(block("torch"));
        reg.on_random_tick(block("wall_torch"));
        reg.on_random_tick(block("abyss_moth_nest"));
        reg.every(TITLE_TICKS);
        reg.think(mob("glass_moth"));
        reg.command("abyss", USAGE);
        reg.locate_place("abyss");
        Self::default()
    }

    fn use_block(&mut self, event: UseEvent) {
        let site = self.site();
        seals::use_seal(&mut self.keys, &site, event);
    }

    fn random_ticks(&mut self, events: &[TickEvent]) {
        let site = self.site();
        let nest = block("abyss_moth_nest");
        for event in events {
            if event.block == nest {
                moth::tick_nest(event.pos);
            } else {
                drizzle::tick_torch(&site, event.pos);
            }
        }
    }

    fn tick(&mut self, _now: u64) {
        self.show_titles();
    }

    fn think(&mut self, _kind: MobKind, mobs: &[MobView]) -> Vec<(MobId, Intent)> {
        let site = self.site();
        moth::think(&site, &mut self.moths, mobs)
    }

    fn command(&mut self, _: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        match args {
            [] => {
                let dimmed: u32 = self.moths.iter().map(|(_, moth)| moth.dimmed).sum();
                Ok(format!(
                    "mouth: {}, second seal: {}; moths: {}, dimmed: {dimmed}",
                    seals::state(&self.keys, 0),
                    seals::state(&self.keys, 1),
                    self.moths.len(),
                ))
            }
            // A glass moth where the caller stands
            [word] if word == "moth" => {
                let at = players::position(player).ok_or("no such player")?;
                let feet = Vec3 {
                    y: at.y.floor(),
                    ..at
                };
                mobs::spawn(mob("glass_moth"), feet).ok_or("no moth could appear here")?;
                Ok("A glass moth appears".to_owned())
            }
            _ => Err(format!("Usage: {USAGE}")),
        }
    }

    /// The centre of the shaft, at the height of the surface block over its mouth.
    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        let site = self.site();
        (place == "abyss").then_some(BlockPos {
            x: site.x,
            y: site.top,
            z: site.z,
        })
    }

    fn save(&self) -> Vec<u8> {
        let moths = self
            .moths
            .iter()
            .map(|(id, moth)| SavedMoth {
                id: (id.hi, id.lo),
                light: moth.light.map(|at| [at.x, at.y, at.z]),
                settled: moth.settled,
                flying: moth.flying,
                dimmed: moth.dimmed,
            })
            .collect();
        state::to_bytes(&Saved {
            keys: self.keys,
            strata: self.strata.clone(),
            moths,
        })
    }

    fn load(&mut self, bytes: &[u8]) {
        let Some(saved) = state::from_bytes::<Saved>(bytes) else {
            return;
        };
        self.keys = saved.keys;
        self.strata = saved.strata;
        self.moths = saved
            .moths
            .into_iter()
            .map(|saved| {
                let (hi, lo) = saved.id;
                let moth = Moth {
                    light: saved.light.map(|[x, y, z]| BlockPos { x, y, z }),
                    settled: saved.settled,
                    flying: saved.flying,
                    dimmed: saved.dimmed,
                };
                (MobId { hi, lo }, moth)
            })
            .collect();
    }
}

rustcraft_modapi::gameplay!(Abyss);
