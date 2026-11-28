//! A third build of the probe, whose state has another layout: the state of the others does
//! not decode in it, so a reload to it drops the state and the mod runs from `init`.

use probe_core::Probe;
use rustcraft_modapi::prelude::*;

struct ProbeV3(Probe<3>);

/// The state of this build: a `count` behind a field the others do not have.
#[derive(Serialize, Deserialize)]
struct State {
    version: u32,
    count: u32,
}

impl Gameplay for ProbeV3 {
    fn init(reg: &mut Registry) -> Self {
        Self(Probe::init(reg))
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        self.0.command(name, args, player)
    }

    fn save(&self) -> Vec<u8> {
        state::to_bytes(&State {
            version: 3,
            count: self.0.count,
        })
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes::<State>(bytes) {
            self.0.count = saved.count;
        }
    }
}

rustcraft_modapi::gameplay!(ProbeV3);
