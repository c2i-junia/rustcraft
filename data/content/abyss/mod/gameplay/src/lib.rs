//! The Abyss's gameplay, as the pack's `gameplay.wasm`: `/locate abyss` finds the shaft, and a
//! player who enters a band of it is shown its title, once.

use common::{Band, Site};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The ticks between two looks at where the players are, for the titles of the bands.
const TITLE_TICKS: u32 = 20;
/// The height `/locate abyss` answers: the top of the mouth's tiers.
const LOCATE_Y: i32 = 72;

/// The Abyss's state: the bands each player was shown the title of.
#[derive(Default)]
pub struct Abyss {
    /// For each player, the bands it entered: a bit per band (`band_bit`).
    shown: Vec<(PlayerId, u8)>,
    /// The site of the shaft, worked out once the world's ground can be read. Not saved: it is
    /// a function of the seed.
    site: Option<Site>,
}

impl Abyss {
    /// The site of the shaft. Worked out at the first call, not in `init`: the ground the mod
    /// reads is the world's only once the server set its seed, after `init`.
    fn site(&mut self) -> Site {
        *self.site.get_or_insert_with(|| {
            common::site(
                terrain::seed(),
                terrain::surface_height,
                terrain::sea_level(),
                &[],
            )
        })
    }
}

/// The bit of `band` in the bands a player entered.
fn band_bit(band: Band) -> u8 {
    match band {
        Band::Rim => 1,
        Band::HangingWoods => 2,
    }
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.locate_place("abyss");
        reg.every(TITLE_TICKS);
        Self::default()
    }

    /// Shows each player who entered a band for the first time the title of that band.
    fn tick(&mut self, _now: u64) {
        let site = self.site();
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

    /// The centre of the shaft, at the top of the mouth's tiers.
    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        let site = self.site();
        (place == "abyss").then_some(BlockPos {
            x: site.x,
            y: LOCATE_Y,
            z: site.z,
        })
    }

    fn save(&self) -> Vec<u8> {
        state::to_bytes(&self.shown)
    }

    /// A state that does not decode, such as the old pack's, leaves the default.
    fn load(&mut self, bytes: &[u8]) {
        if let Some(shown) = state::from_bytes(bytes) {
            self.shown = shown;
        }
    }
}

rustcraft_modapi::gameplay!(Abyss);
