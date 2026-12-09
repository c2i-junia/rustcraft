//! The advanced route of The Skyway (`Route::Advanced`, `docs/design/skyway.md`): thirteen
//! sections, one module each, laid for good in a lane of their own north of the classic course,
//! twelve checkpoints and the gold finish. Each section is a **stage** ([`STAGES`]) that lends its
//! own gear, locked in the accessory slots as the classic course's kit, and asks for the moves of
//! that gear: the body, then one accessory after the other, the last ones mixing them.
//!
//! The modules are built as the classic ones (`modules::Build`), each a saved map of the pack
//! (`maps/adv-<nn>-<name>.ron`, written by the tests under `UPDATE_MAPS=1`), each with its
//! reference run (`runs/adv-<nn>-<name>.ron`), which names the stage's loadout and the pieces it
//! cannot do without (`server/tests/skyway_runs.rs` replays it without each of them and expects
//! a fall). An expert line in purple is there when the stage has a shortcut worth it.

use super::modules::{Build, Module};
use super::Reference;

/// A section of the advanced route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    /// Its name, in its module's map (`adv-<nn>-<name>`) and in the keys of its texts
    /// (`skyway.section.adv.<name>`, `skyway.gear.adv.<name>`).
    pub name: &'static str,
    /// The block of its normal line.
    pub colour: &'static str,
    /// What a runner is lent from its start to its checkpoint, by the names of the content: the
    /// active, the back, then the passives (four at most).
    pub loadout: &'static [&'static str],
    /// The pieces of the loadout its line cannot be run without.
    pub needs: &'static [&'static str],
    /// The key of the line under its title: what it lends.
    pub gear: &'static str,
}

mod couronne;
mod crochets;
mod envol;
mod fusees;
mod haies;
mod lumiere;
mod paroi;
mod plongee;
mod rafales;
mod ressorts;
mod ruee;
mod soufflet;
mod tyroliennes;

/// The accessories of the body, worn on every stage but those that lend a passive in place of
/// one of them.
const GLOVES: &str = "grip_gloves";
const GREAVES: &str = "slide_greaves";
const CRAMPONS: &str = "crampon_soles";
const KNEES: &str = "knee_pads";

/// The stage `name` in `colour`, its loadout and needs those of its file.
const fn stage(
    name: &'static str,
    colour: &'static str,
    loadout: &'static [&'static str],
    needs: &'static [&'static str],
    gear: &'static str,
) -> Stage {
    Stage {
        name,
        colour,
        loadout,
        needs,
        gear,
    }
}

/// The stages, in the order of the route.
pub const STAGES: [Stage; 13] = [
    stage(
        "haies",
        "lime_wool",
        haies::LOADOUT,
        haies::NEEDS,
        "skyway.gear.adv.haies",
    ),
    stage(
        "ressorts",
        "yellow_wool",
        ressorts::LOADOUT,
        ressorts::NEEDS,
        "skyway.gear.adv.ressorts",
    ),
    stage(
        "rafales",
        "cyan_wool",
        rafales::LOADOUT,
        rafales::NEEDS,
        "skyway.gear.adv.rafales",
    ),
    stage(
        "ruee",
        "orange_wool",
        ruee::LOADOUT,
        ruee::NEEDS,
        "skyway.gear.adv.ruee",
    ),
    stage(
        "crochets",
        "red_wool",
        crochets::LOADOUT,
        crochets::NEEDS,
        "skyway.gear.adv.crochets",
    ),
    stage(
        "paroi",
        "white_wool",
        paroi::LOADOUT,
        paroi::NEEDS,
        "skyway.gear.adv.paroi",
    ),
    stage(
        "fusees",
        "pink_wool",
        fusees::LOADOUT,
        fusees::NEEDS,
        "skyway.gear.adv.fusees",
    ),
    stage(
        "soufflet",
        "light_gray_wool",
        soufflet::LOADOUT,
        soufflet::NEEDS,
        "skyway.gear.adv.soufflet",
    ),
    stage(
        "plongee",
        "blue_wool",
        plongee::LOADOUT,
        plongee::NEEDS,
        "skyway.gear.adv.plongee",
    ),
    stage(
        "lumiere",
        "gray_wool",
        lumiere::LOADOUT,
        lumiere::NEEDS,
        "skyway.gear.adv.lumiere",
    ),
    stage(
        "tyroliennes",
        "brown_wool",
        tyroliennes::LOADOUT,
        tyroliennes::NEEDS,
        "skyway.gear.adv.tyroliennes",
    ),
    stage(
        "envol",
        "magenta_wool",
        envol::LOADOUT,
        envol::NEEDS,
        "skyway.gear.adv.envol",
    ),
    stage(
        "couronne",
        "green_wool",
        couronne::LOADOUT,
        couronne::NEEDS,
        "skyway.gear.adv.couronne",
    ),
];

/// The module of `stage`.
pub fn build(stage: usize) -> Module {
    let build: fn() -> Module = match STAGES[stage].name {
        "haies" => haies::build,
        "ressorts" => ressorts::build,
        "rafales" => rafales::build,
        "ruee" => ruee::build,
        "crochets" => crochets::build,
        "paroi" => paroi::build,
        "fusees" => fusees::build,
        "soufflet" => soufflet::build,
        "plongee" => plongee::build,
        "lumiere" => lumiere::build,
        "tyroliennes" => tyroliennes::build,
        "envol" => envol::build,
        _ => couronne::build,
    };
    build()
}

/// The index of the stage `name` in [`STAGES`].
const fn index_of(name: &str) -> usize {
    let mut i = 0;
    while i < STAGES.len() {
        if eq(STAGES[i].name, name) {
            return i;
        }
        i += 1;
    }
    panic!("a stage of the route")
}

const fn eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The name of the saved map of `stage`: `adv-01-haies` for the first.
pub fn module_name(stage: usize) -> String {
    format!("adv-{:02}-{}", stage + 1, STAGES[stage].name)
}

/// The stage after the checkpoint `index`: the last one from the finish on.
fn stage_of(index: usize) -> &'static Stage {
    &STAGES[index.min(STAGES.len() - 1)]
}

/// What a runner whose last checkpoint is `checkpoint` is lent: its stage's loadout.
pub fn loadout(checkpoint: usize) -> Vec<&'static str> {
    stage_of(checkpoint).loadout.to_vec()
}

/// The key of the title of the section after the checkpoint `index`.
pub fn section_key(index: usize) -> String {
    format!("skyway.section.adv.{}", stage_of(index).name)
}

/// The key of the line under that title.
pub fn gear_key(index: usize) -> &'static str {
    stage_of(index).gear
}

/// The reference times of the advanced route, in ms: along the normal lines, and along the best
/// line of each module, its expert line where it has one.
pub fn reference_ms() -> [u64; 2] {
    let mut inputs = [super::transition_inputs_of(STAGES.len()); 2];
    for run in super::ADVANCED_REFERENCES.iter().take(STAGES.len()) {
        inputs[0] += run.normal;
        inputs[1] += run.expert.min(run.normal);
    }
    inputs.map(|n| u64::from(n) * super::RUN_TICK_MS)
}

/// The reference run of `stage`.
pub fn reference(stage: usize) -> Reference {
    super::ADVANCED_REFERENCES[stage]
}

/// The builder of the stage `name`, in its colour, its runner coming in at `level`, the last
/// stage ending on the gold finish; `solid`, its floors filled down to the bottom.
fn start(name: &str, level: i32, solid: bool) -> Build {
    let stage = index_of(name);
    Build::of(
        STAGES[stage].colour,
        stage + 1 == STAGES.len(),
        level,
        solid,
    )
}

/// The same on a scratch map of `size`, for a stage longer or higher than the scratch map.
#[allow(dead_code)]
fn start_sized(name: &str, size: [i32; 3], level: i32, solid: bool) -> Build {
    let stage = index_of(name);
    Build::sized(
        size,
        STAGES[stage].colour,
        stage + 1 == STAGES.len(),
        level,
        solid,
    )
}
