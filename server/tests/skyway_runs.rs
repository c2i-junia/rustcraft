//! The reference runs of The Skyway (`docs/rfcs/skyway.md`, lot 3): one scripted run per module
//! of the pack and per line, replayed through the game's own movement simulation.
//!
//! Each module (`games/skyway/maps/<module>.ron`) is laid alone in an empty world, its
//! zipline strung, and a runner with the kit of its section is put on its `start` mark, standing,
//! looking east along the course. The inputs of `games/skyway/runs/<module>.ron` are then
//! played one by one through `simulate_player_actions`, as the server plays a client's, until the
//! runner's feet are in the zone of the module's checkpoint: the run's time is the number of
//! inputs it took. A run that falls under the fall line of its section, or runs out of inputs
//! first, fails. A step may name a block the runner must touch at its end (`on`): the expert
//! runs touch purple at their key points. Each module's expert run must be faster than its normal
//! run.
//!
//! The modules of the advanced route (`maps/adv-<nn>-<name>.ron`) are run the same way; their
//! runs name the loadout of their stage (`kit`), worn in place of a section's, and the pieces of
//! it the run cannot do without (`needs`): the run is replayed again without each, and must fail.
//! Their expert run is there only where the module has a purple line.
//!
//! The times go to `common`, which derives the medals from them: the test writes
//! `games/skyway/mod/common/src/runs.rs` under `UPDATE_RUNS=1`, and otherwise checks that
//! it would write the same, so that a run, a module or the physics changed without its times
//! fails here. `SKYWAY_TRACE=<module>` (e.g. `piste-0`) prints each input of that module's runs,
//! to write or mend one; `SKYWAY_ONLY=<module>` replays that module alone and writes nothing.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use bevy::math::{IVec3, Quat, Vec3};
use bevy::prelude::Transform;
use serde::Deserialize;
use server::SavedMap;
use shared::content::{content, install, Content};
use shared::messages::{NetworkAction, PlayerFrameInput};

use shared::players::blocks::CallerType;
use shared::players::game_mode::GameMode;
use shared::players::simulation::simulate_player_actions;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::zipline::Zipline;
use shared::world::{BlockId, ChunkMap, ItemId, ItemStack};

/// The length of an input of a run, in ms: a client at about 60 frames a second, as the movement
/// tests of `shared` step.
const RUN_TICK_MS: u64 = 16;
/// The sections, by the name of their modules' maps, and the variants of each.
const SECTIONS: [&str; 4] = ["piste", "cheminee", "iles", "vol"];
const VARIANTS: usize = 3;
/// How far under the lowest block of its section a runner's feet go before it fell
/// (`common::FALL_MARGIN`).
const FALL_MARGIN: f32 = 4.0;
/// Where a module is laid: its lowest corner.
const ORIGIN: IVec3 = IVec3::new(0, 64, 0);

/// The runs of a module, as `runs/<module>.ron` writes them: for a module of the advanced route,
/// the loadout of its stage and the pieces it needs; its expert run only where it has a purple
/// line.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunsFile {
    #[serde(default)]
    kit: Option<Vec<String>>,
    #[serde(default)]
    needs: Vec<String>,
    normal: Vec<Step>,
    #[serde(default)]
    expert: Vec<Step>,
    /// By the number of a rest, how a runner standing on it gets to the checkpoint, where the
    /// normal run flies over it too fast for its inputs to do.
    #[serde(default)]
    from_rest: BTreeMap<usize, Vec<Step>>,
}

/// A step of a run: `ticks` inputs with `keys` held (letters, spaces ignored: `W` forward, `S`
/// back, `A` left, `D` right, `R` sprint, `J` jump, `C` sneak, `L` slide or roll, `U` use, `V`
/// the key of the accessory), looking `look` from this step on (yaw and pitch in degrees: yaw 0
/// east along the course, 90 toward +z, the side of the expert lines; pitch up), holding the hotbar slot `slot` from this step on, and, at its
/// end, touching a block named `on`.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Step {
    ticks: u32,
    #[serde(default)]
    keys: String,
    #[serde(default)]
    look: Option<(f32, f32)>,
    #[serde(default)]
    slot: Option<u32>,
    #[serde(default)]
    on: Option<String>,
}

/// The two lines of a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Normal,
    Expert,
}

/// A module laid alone, ready for a run.
struct Laid {
    name: String,
    /// Its section on the classic course; none on the advanced route.
    section: Option<usize>,
    /// The half side of its checkpoint: the finish's for the last module of a route.
    half: i32,
    /// Whether it has an expert line, in purple.
    purple: bool,
    world: ChunkMap,
    /// The feet on the `start` mark, and the centre column and height of the checkpoint's top.
    start: Vec3,
    checkpoint: Vec3,
    /// The feet on each of its rests, in their order.
    rests: Vec<Vec3>,
    /// The height under which the runner fell.
    fall_y: f32,
    /// The FNV-1a hash of the map's file, which `common` checks against the module it builds.
    hash: u64,
}

fn pack() -> PathBuf {
    shared::paths::source_games().join("skyway")
}

/// A folder of packs holding the game's content, installed in the process.
fn install_content() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = shared::paths::source_assets().join("content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    let (loaded, ..) = Content::load_packs(&base, None).unwrap();
    install(loaded);
    tmp
}

/// FNV-1a, 64 bits: `common::fingerprint`.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The modules of the advanced route, by the names of their maps, in their order.
fn advanced_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(pack().join("maps"))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().ok()?;
            let stem = name.strip_suffix(".ron")?;
            stem.starts_with("adv-").then(|| stem.to_string())
        })
        .collect();
    names.sort();
    names
}

/// Lays the module `name` of `section` alone in an empty world.
fn lay(section: usize, variant: usize) -> Laid {
    lay_named(&format!("{}-{variant}", SECTIONS[section]), Some(section))
}

/// Lays the module whose map is `name` alone in an empty world.
fn lay_named(name: &str, section: Option<usize>) -> Laid {
    let name = name.to_string();
    let text = std::fs::read_to_string(pack().join("maps").join(format!("{name}.ron"))).unwrap();
    let map = SavedMap::parse(&text).unwrap_or_else(|err| panic!("{name}: {err}"));
    let size = map.size;
    let mut world = ChunkMap::with_loaded_region(
        ORIGIN - IVec3::new(32, 40, 32),
        ORIGIN + size + IVec3::new(32, 48, 32),
    );
    for x in 0..size.x {
        for y in 0..size.y {
            for z in 0..size.z {
                let local = IVec3::new(x, y, z);
                if let Some(block) = map.cell(local) {
                    world.set_block(ORIGIN + local, block);
                }
            }
        }
    }
    let mark = |name: &str| map.marks.get(name).map(|&at| ORIGIN + at);
    for (mark_name, &top) in &map.marks {
        let Some(suffix) = mark_name.strip_prefix("zip_top") else {
            continue;
        };
        let bottom = mark(&format!("zip_bottom{suffix}")).expect("a bottom post");
        assert!(world
            .ziplines_mut()
            .insert(Zipline::new(ORIGIN + top, bottom)));
    }
    let cell = |at: IVec3| Vec3::new(at.x as f32 + 0.5, at.y as f32, at.z as f32 + 0.5);
    let finish = text.contains("\"gold_block\"");
    Laid {
        name,
        section,
        half: if finish { 2 } else { 1 },
        purple: text.contains("\"purple_concrete\""),
        world,
        start: cell(mark("start").expect("a start")),
        checkpoint: cell(mark("checkpoint").expect("a checkpoint")),
        rests: (1..)
            .map_while(|n| mark(&format!("rest_{n}")))
            .map(cell)
            .collect(),
        fall_y: ORIGIN.y as f32 - FALL_MARGIN,
        hash: fingerprint(&text),
    }
}

fn stack(item_id: ItemId) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb: 1,
    }
}

/// A runner on the start of `laid` lent the loadout of its section, as the Skyway's
/// `common::loadout` lends it, its accessory slots locked: its kit (`common::kit`), the ice axes
/// in a passive slot, the grapple in the active slot, the wings on the back, then the
/// accessories of the body (`common::body`), whose moves the lines take, in the passive slots
/// the axes leave; in adventure, the ether runes forbidden, its hand empty, no harness buckle.
/// On the advanced route, the loadout `kit` of its stage instead.
fn runner(laid: &Laid, kit: Option<&[String]>) -> (Player, u32) {
    let centre = laid.start + Vec3::Y * (PLAYER_HEIGHT / 2.0 + 1e-3);
    let mut player = Player::new(1, "runner".into(), centre, Transform::default());
    player.game_mode = GameMode::Adventure;
    player.forbidden_moves.blinking = true;
    player.on_ground = true;
    if let Some(kit) = kit {
        let loadout: Vec<ItemId> = kit
            .iter()
            .map(|name| {
                content()
                    .item_named(name)
                    .unwrap_or_else(|| panic!("no item {name}"))
            })
            .collect();
        player
            .inventory
            .lock_accessories(&loadout)
            .unwrap_or_else(|err| panic!("{}: the loadout {kit:?}: {err:?}", laid.name));
        return (player, 0);
    }
    let section = laid.section.expect("a section of the classic course");
    let kit = [
        (1, ItemId::IceAxe),
        (2, ItemId::ChainGrapple),
        (3, ItemId::Elytra),
    ];
    let kit = kit.into_iter().filter(|&(from, _)| section >= from);
    let body = [
        ItemId::GripGloves,
        ItemId::SlideGreaves,
        ItemId::CramponSoles,
        ItemId::KneePads,
    ];
    let body = &body[..if section >= 1 { 3 } else { 4 }];
    let loadout: Vec<ItemId> = kit
        .map(|(_, item)| item)
        .chain(body.iter().copied())
        .collect();
    player
        .inventory
        .lock_accessories(&loadout)
        .expect("the loadout of the section");
    (player, 0)
}

/// The camera looking `yaw` degrees from east toward +z and `pitch` degrees up.
fn camera((yaw, pitch): (f32, f32)) -> Transform {
    let turn = -(90.0 + yaw).to_radians();
    Transform::from_rotation(
        Quat::from_rotation_y(turn) * Quat::from_rotation_x(pitch.to_radians()),
    )
}

fn actions(keys: &str) -> Vec<NetworkAction> {
    keys.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            'W' => NetworkAction::MoveForward,
            'S' => NetworkAction::MoveBackward,
            'A' => NetworkAction::MoveLeft,
            'D' => NetworkAction::MoveRight,
            'R' => NetworkAction::Sprint,
            'J' => NetworkAction::JumpOrFlyUp,
            'C' => NetworkAction::SneakOrFlyDown,
            'L' => NetworkAction::SlideOrRoll,
            'U' => NetworkAction::RightClick,
            'V' => NetworkAction::UseAccessory,
            other => panic!("no key {other:?}: W S A D R J C L U V"),
        })
        .collect()
}

/// Whether the feet `at` are in the zone of the checkpoint whose top centre is `top`
/// (`common::Pad::zone_holds`).
fn in_zone(at: Vec3, top: Vec3, half: i32) -> bool {
    let reach = half as f32 + 0.5 + 0.4 - 0.1;
    (at.x - top.x).abs() <= reach
        && (at.z - top.z).abs() <= reach
        && at.y >= top.y - 0.25
        && at.y <= top.y + 3.0
}

/// The blocks the body of `player` touches, its box grown by 0.1.
fn touched(player: &Player, world: &ChunkMap) -> Vec<BlockId> {
    let half = Vec3::new(player.width / 2.0, PLAYER_HEIGHT / 2.0, player.width / 2.0) + 0.1;
    let (low, high) = (
        (player.position - half).floor().as_ivec3(),
        (player.position + half).floor().as_ivec3(),
    );
    let mut names = Vec::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                if let Some(block) = world.get_block(IVec3::new(x, y, z)) {
                    names.push(block.id);
                }
            }
        }
    }
    names
}

fn trace(player: &Player, tick: u32, step: usize) -> String {
    let feet = player.position - Vec3::Y * (PLAYER_HEIGHT / 2.0);
    let f = &player.footwork;
    let mut flags = String::new();
    for (on, name) in [
        (player.on_ground, "ground"),
        (player.is_sprinting, "sprint"),
        (f.sliding, "slide"),
        (f.mantle.is_some(), "mantle"),
        (f.cling.is_some(), "cling"),
        (f.rope.is_some(), "rope"),
        (f.zip.is_some(), "zip"),
        (player.is_gliding, "glide"),
    ] {
        if on {
            flags.push(' ');
            flags.push_str(name);
        }
    }
    if let Some(rope) = f.rope {
        let _ = write!(
            flags,
            " len {:.2} lift {:?} at ({:.1} {:.1})",
            rope.length,
            rope.lift_to,
            rope.anchor.x - ORIGIN.x as f32,
            rope.anchor.y - ORIGIN.y as f32
        );
    }
    format!(
        "{tick:5} s{step:<3} {:7.2} {:6.2} {:6.2}  v {:6.2} {:6.2} {:6.2}  k{} f{} st{}{flags}",
        feet.x - ORIGIN.x as f32,
        feet.y - ORIGIN.y as f32,
        feet.z - ORIGIN.z as f32,
        player.velocity.x,
        player.velocity.y,
        player.velocity.z,
        f.kicks,
        f.flaps,
        f.climb_spent_ms,
    )
}

/// Plays `steps` on `laid`: the inputs the runner took to reach the checkpoint, or why it did
/// not.
fn replay(
    laid: &mut Laid,
    kit: Option<&[String]>,
    line: Line,
    steps: &[Step],
    tracing: bool,
) -> Result<u32, String> {
    let (mut player, mut slot) = runner(laid, kit);
    let mut look = (0.0, 0.0);
    let mut tick = 0;
    let mut jump_held = false;
    let half = laid.half;
    for (index, step) in steps.iter().enumerate() {
        look = step.look.unwrap_or(look);
        slot = step.slot.unwrap_or(slot);
        let held = actions(&step.keys);
        for _ in 0..step.ticks {
            tick += 1;
            let mut input = PlayerFrameInput {
                time_ms: u64::from(tick) * RUN_TICK_MS,
                delta_ms: RUN_TICK_MS,
                inputs: held.iter().cloned().collect(),
                camera: camera(look),
                hotbar_slot: slot,
                ..Default::default()
            };
            // the client sends the press of jump in the input where the key goes down
            let jump = held.contains(&NetworkAction::JumpOrFlyUp);
            if jump && !jump_held {
                input.inputs.insert(NetworkAction::Glide);
            }
            jump_held = jump;
            simulate_player_actions(&mut player, &mut laid.world, &input, CallerType::Server);
            if tracing {
                println!("{} {line:?} {}", laid.name, trace(&player, tick, index));
            }
            let feet = player.position - Vec3::Y * (PLAYER_HEIGHT / 2.0);
            if feet.y < laid.fall_y {
                return Err(format!(
                    "fell at input {tick}, step {index}: {}",
                    trace(&player, tick, index)
                ));
            }
            if in_zone(feet, laid.checkpoint, half) {
                return Ok(tick);
            }
        }
        if let Some(block) = &step.on {
            let id = content()
                .block_named(block)
                .expect("a block of the content");
            let touched = touched(&player, &laid.world);
            if !touched.contains(&id) {
                return Err(format!(
                    "touches no {block} at the end of step {index} but {touched:?}: {}",
                    trace(&player, tick, index)
                ));
            }
        }
    }
    Err(format!(
        "ran out of inputs: {}",
        trace(&player, tick, steps.len())
    ))
}

/// What `common/src/runs.rs` holds: the hash of each module's map and its runs' times, those of
/// the classic course by section and variant, then those of the advanced route.
fn runs_rs(
    times: &BTreeMap<(usize, usize), (u64, u32, u32)>,
    advanced: &[(u64, u32, u32)],
) -> String {
    let mut out = String::new();
    out.push_str(
        "//! The times of the reference runs of the modules, written by `server/tests/skyway_runs.rs`\n\
         //! (`UPDATE_RUNS=1`), which replays them: do not edit by hand.\n\n\
         use crate::Reference;\n\n",
    );
    let _ = writeln!(
        out,
        "/// The length of an input of a run, in ms.\npub const RUN_TICK_MS: u64 = {RUN_TICK_MS};\n"
    );
    out.push_str(
        "/// Each module's, by section and variant: the hash of its map and the inputs each line's\n\
         /// run took.\npub const REFERENCES: [[Reference; 3]; 4] = [\n",
    );
    for section in 0..SECTIONS.len() {
        out.push_str("    [\n");
        for variant in 0..VARIANTS {
            let (map, normal, expert) = times[&(section, variant)];
            let _ = writeln!(
                out,
                "        Reference {{\n            map: 0x{map:016x},\n            normal: {normal},\n            expert: {expert},\n        }},"
            );
        }
        out.push_str("    ],\n");
    }
    out.push_str("];\n");
    out.push_str(
        "\n/// Each module's of the advanced route, by stage: the hash of its map and the inputs each line's\n\
         /// run took (the normal run's again for a module with no expert line).\n",
    );
    let _ = writeln!(
        out,
        "pub const ADVANCED_REFERENCES: [Reference; {}] = [",
        advanced.len()
    );
    for (map, normal, expert) in advanced {
        let _ = writeln!(
            out,
            "    Reference {{\n        map: 0x{map:016x},\n        normal: {normal},\n        expert: {expert},\n    }},"
        );
    }
    out.push_str("];\n");
    out
}

/// Plays the runs of `laid`: its normal and expert runs (the expert one only where it has a
/// purple line), and, on the advanced route, the normal run again without each piece it needs.
/// The hash of its map and the inputs of each run, the normal one's again for no expert line,
/// or nothing when a run failed, said in `failures`.
fn run_module(laid: &mut Laid, trace: Option<&str>, failures: &mut Vec<String>) -> (u64, u32, u32) {
    let path = pack().join("runs").join(format!("{}.ron", laid.name));
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    // `look: (90, 0)` rather than `look: Some((90, 0))`
    let runs: RunsFile = ron::from_str(&format!("#![enable(implicit_some)]\n{text}"))
        .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let tracing = trace == Some(laid.name.as_str());
    let kit = runs.kit.as_deref();
    assert_eq!(
        kit.is_some(),
        laid.section.is_none(),
        "{}: a kit on the advanced route only",
        laid.name
    );
    let mut ticks = [0; 2];
    let lines: Vec<(Line, &Vec<Step>)> = if laid.purple || laid.section.is_some() {
        vec![(Line::Normal, &runs.normal), (Line::Expert, &runs.expert)]
    } else {
        if !runs.expert.is_empty() {
            failures.push(format!("{}: an expert run but no purple line", laid.name));
        }
        vec![(Line::Normal, &runs.normal)]
    };
    for (index, (line, steps)) in lines.into_iter().enumerate() {
        if line == Line::Expert {
            let on_purple = steps
                .iter()
                .filter(|step| step.on.as_deref() == Some("purple_concrete"))
                .count();
            if on_purple < 2 {
                failures.push(format!(
                    "{} {line:?}: touches purple at {on_purple} steps, not at least 2",
                    laid.name
                ));
            }
        }
        match replay(laid, kit, line, steps, tracing) {
            Ok(took) => {
                println!(
                    "{} {line:?}: {took} inputs, {:.2} s",
                    laid.name,
                    (u64::from(took) * RUN_TICK_MS) as f32 / 1000.0
                );
                ticks[index] = took;
            }
            Err(err) => failures.push(format!("{} {line:?}: {err}", laid.name)),
        }
    }
    if ticks[1] == 0 && !laid.purple && laid.section.is_none() {
        ticks[1] = ticks[0];
    } else if ticks.iter().all(|&took| took > 0) && ticks[1] >= ticks[0] {
        // the expert line is the faster: purple always pays
        failures.push(format!(
            "{}: the expert run ({} inputs) is not faster than the normal run ({})",
            laid.name, ticks[1], ticks[0]
        ));
    }
    // without a piece it needs, the normal run fails
    if let Some(kit) = kit {
        for piece in &runs.needs {
            assert!(
                kit.contains(piece),
                "{}: needs {piece}, not lent",
                laid.name
            );
            let without: Vec<String> = kit.iter().filter(|p| *p != piece).cloned().collect();
            if let Ok(took) = replay(laid, Some(&without), Line::Normal, &runs.normal, false) {
                failures.push(format!(
                    "{}: the normal run reaches the checkpoint without {piece} ({took} inputs)",
                    laid.name
                ));
            }
        }
    }
    (laid.hash, ticks[0], ticks[1])
}

#[test]
fn every_module_is_run_through_on_both_lines_in_its_reference_time() {
    let _content = install_content();
    let only = std::env::var("SKYWAY_ONLY").ok();
    let trace = std::env::var("SKYWAY_TRACE").ok();
    let mut times = BTreeMap::new();
    let mut advanced = Vec::new();
    let mut failures = Vec::new();
    for section in 0..SECTIONS.len() {
        for variant in 0..VARIANTS {
            let mut laid = lay(section, variant);
            if only.as_ref().is_some_and(|only| *only != laid.name) {
                continue;
            }
            let run = run_module(&mut laid, trace.as_deref(), &mut failures);
            times.insert((section, variant), run);
        }
    }
    for name in advanced_names() {
        if only.as_ref().is_some_and(|only| *only != name) {
            continue;
        }
        let mut laid = lay_named(&name, None);
        advanced.push(run_module(&mut laid, trace.as_deref(), &mut failures));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    if only.is_some() {
        return;
    }
    let file = pack().join("mod/common/src/runs.rs");
    let written = runs_rs(&times, &advanced);
    if std::env::var_os("UPDATE_RUNS").is_some() {
        std::fs::write(&file, written).unwrap();
    } else {
        let on_disk = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            on_disk == written,
            "{} is not what the runs measure: run this test again with UPDATE_RUNS=1",
            file.display()
        );
    }
}

/// An input of a run: the keys held, the look and the hotbar slot.
type Held = (Vec<NetworkAction>, (f32, f32), u32);

/// The inputs of `steps`, one by one.
fn inputs(steps: &[Step]) -> Vec<Held> {
    let (mut look, mut slot) = ((0.0, 0.0), 0);
    let mut all = Vec::new();
    for step in steps {
        look = step.look.unwrap_or(look);
        slot = step.slot.unwrap_or(slot);
        let held = (actions(&step.keys), look, slot);
        all.extend((0..step.ticks).map(|_| held.clone()));
    }
    all
}

/// Plays `inputs` on `laid` from where `player` stands, until it reaches the checkpoint or falls:
/// whether it reached it, and after each input its feet and whether it was on the ground.
fn play<'a>(
    laid: &mut Laid,
    player: &mut Player,
    inputs: impl Iterator<Item = &'a Held>,
) -> (bool, Vec<(Vec3, bool)>) {
    let mut way = Vec::new();
    let mut jump_held = false;
    for (tick, (held, look, slot)) in (1..).zip(inputs) {
        let mut input = PlayerFrameInput {
            time_ms: tick * RUN_TICK_MS,
            delta_ms: RUN_TICK_MS,
            inputs: held.iter().cloned().collect(),
            camera: camera(*look),
            hotbar_slot: *slot,
            ..Default::default()
        };
        let jump = held.contains(&NetworkAction::JumpOrFlyUp);
        if jump && !jump_held {
            input.inputs.insert(NetworkAction::Glide);
        }
        jump_held = jump;
        simulate_player_actions(player, &mut laid.world, &input, CallerType::Server);
        let feet = player.position - Vec3::Y * (PLAYER_HEIGHT / 2.0);
        way.push((feet, player.on_ground));
        if in_zone(feet, laid.checkpoint, laid.half) {
            return (true, way);
        }
        if feet.y < laid.fall_y {
            break;
        }
    }
    (false, way)
}

/// Where a run treads the ground, from its first to its last step on each floor, in the blocks of
/// the module: what to read to move a rest.
fn floors(way: &[(Vec3, bool)]) -> String {
    let treads = way.chunk_by(|a, b| a.1 == b.1 && (a.0.y - b.0.y).abs() < 0.1);
    let long = treads.filter(|tread| tread[0].1 && tread.len() > 5);
    long.map(|tread| {
        let [from, to] = [tread[0].0, tread[tread.len() - 1].0].map(|at| at - ORIGIN.as_vec3());
        format!("{from:.1}..{to:.1}")
    })
    .collect::<Vec<_>>()
    .join(" ")
}

/// A fall that takes back to a rest never leaves a runner stuck there: the normal run goes over
/// each rest of its module, and from a standing start on it, with the loadout of the section, a
/// sprint forward then the rest of the run's inputs reach the checkpoint, or the inputs recorded
/// from that rest (`from_rest`) do.
#[test]
fn a_runner_back_on_a_rest_can_run_on_to_the_checkpoint() {
    let _content = install_content();
    let only = std::env::var("SKYWAY_ONLY").ok();
    let classic = (0..SECTIONS.len()).flat_map(|s| (0..VARIANTS).map(move |v| lay(s, v)));
    let advanced = advanced_names().into_iter().map(|n| lay_named(&n, None));
    let mut failures = Vec::new();
    for mut laid in classic.chain(advanced) {
        if only.as_ref().is_some_and(|only| *only != laid.name) {
            continue;
        }
        let path = pack().join("runs").join(format!("{}.ron", laid.name));
        let text = std::fs::read_to_string(&path).unwrap();
        let runs: RunsFile = ron::from_str(&format!("#![enable(implicit_some)]\n{text}")).unwrap();
        let kit = runs.kit.as_deref();
        let run = inputs(&runs.normal);
        let (mut player, _) = runner(&laid, kit);
        let (reached, way) = play(&mut laid, &mut player, run.iter());
        assert!(reached, "{}: the normal run", laid.name);
        assert!(!laid.rests.is_empty(), "{}: no rest", laid.name);
        let sprint: Held = (actions("W R"), (0.0, 0.0), 0);
        for (number, rest) in (1..).zip(laid.rests.clone()) {
            if !way.iter().any(|&(feet, _)| in_zone(feet, rest, 1)) {
                failures.push(format!(
                    "{}: the run misses the rest {}, it treads {}",
                    laid.name,
                    rest - ORIGIN.as_vec3(),
                    floors(&way)
                ));
                continue;
            }
            // where the run is on the same floor, past the middle of the rest, or past it where
            // its keys change: the runner gets there by a sprint, then goes on as the run did
            let joins: Vec<usize> = (0..way.len().min(run.len() - 1))
                .filter(|&tick| {
                    let (feet, on_ground) = way[tick];
                    let ahead = feet.x - rest.x;
                    let floor = on_ground && (feet.y - rest.y).abs() < 0.1 && ahead < 8.0;
                    ahead >= 0.0 && (floor || (ahead < 40.0 && run[tick] != run[tick + 1]))
                })
                .collect();
            let start = laid.start;
            if let Some(steps) = runs.from_rest.get(&number) {
                laid.start = rest;
                let (mut player, _) = runner(&laid, kit);
                let (reached, _) = play(&mut laid, &mut player, inputs(steps).iter());
                laid.start = start;
                if !reached {
                    failures.push(format!("{}: the run from the rest {number}", laid.name));
                }
                continue;
            }
            // a runner places itself on the rest to take its run-up
            let goes_on = [0.0, 0.03, 0.06, -0.5, 0.5].iter().any(|step| {
                laid.start = rest + Vec3::X * step;
                joins.iter().any(|&join| {
                    (0..200).any(|wait| {
                        let (mut player, _) = runner(&laid, kit);
                        let first = std::iter::repeat_n(&sprint, wait);
                        play(&mut laid, &mut player, first.chain(&run[join + 1..])).0
                    })
                })
            });
            laid.start = start;
            if !goes_on {
                failures.push(format!(
                    "{}: stuck on the rest {}, the run treads {}",
                    laid.name,
                    rest - ORIGIN.as_vec3(),
                    floors(&way)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The zipline of each Îles module is caught as the Codex says: a runner standing on the high
/// islet, under the cable at the islet's last column past the top post's mast, presses use once,
/// with its hand empty or a grapple in it (another than the one worn), and hangs from the cable.
#[test]
fn the_zipline_of_the_islets_is_caught_standing_under_it() {
    let _content = install_content();
    for variant in 0..VARIANTS {
        let mut laid = lay(2, variant);
        let top = laid
            .world
            .ziplines()
            .iter()
            .next()
            .map(|line| if line.a.y > line.b.y { line.a } else { line.b })
            .expect("a zipline");
        let mut foot = top;
        while laid.world.get_block(foot - IVec3::Y).map(|b| b.id) == Some(BlockId::ZiplinePost) {
            foot -= IVec3::Y;
        }
        let under = foot + IVec3::X;
        for slot in [1, 4] {
            let (mut player, _) = runner(&laid, None);
            // A grapple held, besides the one worn, in hand at slot 1
            player
                .inventory
                .inner
                .insert(1, stack(ItemId::ChainGrapple));
            player.position = Vec3::new(
                under.x as f32 + 0.5,
                under.y as f32 + PLAYER_HEIGHT / 2.0 + 1e-3,
                under.z as f32 + 0.5,
            );
            let input = |tick: u64, keys: &str| PlayerFrameInput {
                time_ms: tick * RUN_TICK_MS,
                delta_ms: RUN_TICK_MS,
                inputs: actions(keys).into_iter().collect(),
                camera: camera((0.0, 0.0)),
                hotbar_slot: slot,
                ..Default::default()
            };
            // standing still first, its feet on the islet
            for tick in 1..=10 {
                simulate_player_actions(
                    &mut player,
                    &mut laid.world,
                    &input(tick, ""),
                    CallerType::Server,
                );
            }
            assert!(player.on_ground, "{} slot {slot}: not standing", laid.name);
            simulate_player_actions(
                &mut player,
                &mut laid.world,
                &input(11, "U"),
                CallerType::Server,
            );
            assert!(
                player.footwork.zip.is_some(),
                "{} slot {slot}: the cable is not caught: {}",
                laid.name,
                trace(&player, 11, 0)
            );
        }
    }
}
