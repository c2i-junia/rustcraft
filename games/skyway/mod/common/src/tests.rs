use super::modules::{
    build, ANCHOR, BRAZIER, CAP, CHUTE, EXPERT_BLOCK, LAMP, LANTERN, POST, RING, STEM,
};
use super::physics::*;
use super::*;
use std::path::PathBuf;

fn maps_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../maps")
}

/// Every module of the classic course: its section, its map's name and the module.
fn all_modules() -> Vec<(usize, String, Module)> {
    (0..SECTIONS)
        .flat_map(|section| {
            (0..VARIANTS[section]).map(move |variant| {
                let name = module_name(section, variant);
                (section, name, build(section, variant))
            })
        })
        .collect()
}

/// Every module of the advanced route: its stage, its map's name and the module.
fn advanced_modules() -> Vec<(usize, String, Module)> {
    (0..advanced::STAGES.len())
        .map(|stage| (stage, advanced::module_name(stage), advanced::build(stage)))
        .collect()
}

/// Every module of both routes, by its map's name.
fn every_module() -> Vec<(String, Module)> {
    all_modules()
        .into_iter()
        .chain(advanced_modules())
        .map(|(_, name, module)| (name, module))
        .collect()
}

/// Whether the cell `at` of `map` holds a block with a hitbox, for a body or a ray: all of the
/// course's but the lanterns (a hitbox too, but small and by the anchors) count.
fn solid(map: &Map, at: [i32; 3]) -> bool {
    map.get(at).is_some()
}

/// The cell holding the point `(x, y, z)`.
fn cell(x: f32, y: f32, z: f32) -> [i32; 3] {
    [x.floor() as i32, y.floor() as i32, z.floor() as i32]
}

/// Whether a body whose feet are at `(x, y)` on the row `z` meets a block of `map`: its box,
/// a little narrower than it is, over the cells it covers.
fn body_hits(map: &Map, x: f32, y: f32, z: i32) -> bool {
    let half = BODY_WIDTH / 2.0 - 0.05;
    let xs = [(x - half).floor() as i32, (x + half).floor() as i32];
    let ys = [(y + 0.05).floor() as i32, (y + 1.75).floor() as i32];
    (xs[0]..=xs[1]).any(|cx| (ys[0]..=ys[1]).any(|cy| solid(map, [cx, cy, z])))
}

/// The cells along the segment from `a` to `b`, sampled every tenth of a block.
fn segment(a: [f32; 3], b: [f32; 3]) -> Vec<[i32; 3]> {
    let length = (0..3).map(|i| (b[i] - a[i]).powi(2)).sum::<f32>().sqrt();
    let steps = (length * 10.0).ceil().max(1.0) as i32;
    (0..=steps)
        .map(|step| {
            let t = step as f32 / steps as f32;
            cell(
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            )
        })
        .collect()
}

fn centre(at: [i32; 3]) -> [f32; 3] {
    [at[0] as f32 + 0.5, at[1] as f32 + 0.5, at[2] as f32 + 0.5]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// Where a glide starts and ends, the centres of the body: off the east edge of its launch
/// block (or over the cap of a launch, at the top of its bounce, less a margin), to over the
/// near edge of its landing.
fn glide_line(module: &Module, from: [i32; 3], to: [i32; 3]) -> ([f32; 3], [f32; 3]) {
    let launched = module
        .feats
        .iter()
        .any(|(_, feat)| matches!(feat, Feat::Launch { cap } if *cap == from));
    let start = if launched {
        let feet = from[1] as f32 + 1.0 + BOUNCE_HEIGHT - 2.0;
        [from[0] as f32 + 0.5, feet + 0.9, from[2] as f32 + 0.5]
    } else {
        [
            from[0] as f32 + 1.0,
            from[1] as f32 + 1.9,
            from[2] as f32 + 0.5,
        ]
    };
    let end = [to[0] as f32, to[1] as f32 + 1.9, to[2] as f32 + 0.5];
    (start, end)
}

/// The height of the centre of a body along the straight line from `a` to `b` at `x`.
fn line_at(a: [f32; 3], b: [f32; 3], x: f32) -> (f32, f32) {
    let t = ((x - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
    (a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)
}

#[test]
fn the_saved_maps_are_those_the_crate_builds() {
    let update = std::env::var_os("UPDATE_MAPS").is_some();
    for (name, module) in every_module() {
        let path = maps_dir().join(format!("{name}.ron"));
        let text = module.map.to_ron();
        if update {
            std::fs::write(&path, &text).unwrap();
        }
        let saved = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            saved == text,
            "{name}.ron is not the one built: UPDATE_MAPS=1 writes it"
        );
    }
}

#[test]
fn each_module_starts_open_and_ends_on_its_checkpoint() {
    let mut titles = Vec::new();
    for (section, name, module) in all_modules() {
        assert!(
            module.title.starts_with(SECTION_NAMES[section]),
            "{name}: {}",
            module.title
        );
        titles.push(module.title);
        let variant = name[name.len() - 1..].parse::<usize>().unwrap();
        assert_eq!(module.title, modules::TITLES[section][variant], "{name}");
        starts_open_and_ends(&name, &module, COLOURS[section], section + 1 == FINISH);
        assert!(module.map.palette.contains(&EXPERT_BLOCK), "{name}");
        // both lines ask for something
        for line in [Line::Normal, Line::Expert] {
            assert!(
                module.feats.iter().any(|(on, _)| *on == line),
                "{name}: {line:?}"
            );
        }
    }
    titles.sort();
    titles.dedup();
    assert_eq!(titles.len(), 12, "a name each");
    for (stage, name, module) in advanced_modules() {
        let colour = advanced::STAGES[stage].colour;
        let last = stage + 1 == advanced::STAGES.len();
        assert_eq!(
            module.title,
            format!("adv-{}", advanced::STAGES[stage].name)
        );
        starts_open_and_ends(&name, &module, colour, last);
        // the normal line asks for something, and the expert line too where there is one
        assert!(
            module.feats.iter().any(|(on, _)| *on == Line::Normal),
            "{name}"
        );
        let purple = module.map.palette.contains(&EXPERT_BLOCK);
        let expert = module.feats.iter().any(|(on, _)| *on == Line::Expert);
        assert_eq!(purple, expert, "{name}: a purple line asks for something");
    }
}

#[test]
fn each_module_has_a_rest_on_open_floor_between_its_start_and_its_checkpoint() {
    let courses = [Course::advanced()]
        .into_iter()
        .chain((0..LAYOUTS).map(Course::of_layout));
    for course in courses {
        for section in 0..course.finish() {
            let name = &course.modules[section].name;
            let rests = course.rests(section);
            assert!(!rests.is_empty(), "{name}: no rest");
            let mut west = course.checkpoint(section);
            for (index, rest) in rests.iter().enumerate() {
                // its own zone: past the one before, short of the next checkpoint
                let gap = rest.centre[0] - west.centre[0];
                assert!(gap > west.half + rest.half + 2, "{name}: rest {index}");
                west = *rest;
                let top = rest.top();
                assert_eq!(course.rest_at(top, section), Some(index), "{name}");
                assert_eq!(course.rest_respawn(section, index), top, "{name}");
                assert_eq!(course.checkpoint_at(top), None, "{name}");
                assert!(!course.fallen(top, section), "{name}");
            }
            let end = course.checkpoint(section + 1);
            assert!(end.centre[0] - west.centre[0] > end.half + west.half + 2);
        }
        assert!(course.rests(course.finish()).is_empty());
    }
    for (name, module) in every_module() {
        let marks = &module.map.marks;
        for (mark, &[x, y, z]) in marks.iter().filter(|(mark, _)| mark.starts_with("rest_")) {
            for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
                let floor = module.map.get([x + dx, y - 1, z + dz]);
                assert_eq!(floor, Some(REST), "{name}: {mark}");
            }
            for up in 0..2 {
                assert_eq!(module.map.get([x, y + up, z]), None, "{name}: {mark}");
            }
        }
    }
}

/// The checks of every module: it starts open on its centre row, ends on its checkpoint (the
/// finish when `last`) at its east face, its marks in its box, in `colour`.
fn starts_open_and_ends(name: &str, module: &Module, colour: &str, last: bool) {
    {
        let map = &module.map;
        assert_eq!(map.size[2], WIDTH, "{name}");
        let [sx, sy, sz] = map.at("start");
        assert_eq!(sx, 0, "{name}: the start on the west face");
        assert_eq!(sz, MID, "{name}: on the centre row");
        // room for a body where it comes in, on a floor
        assert_eq!(map.get([sx, sy, sz]), None, "{name}");
        assert_eq!(map.get([sx, sy + 1, sz]), None, "{name}");
        assert!(map.get([sx, sy - 1, sz]).is_some(), "{name}");
        let [x, y, z] = map.at("checkpoint");
        let (pad, half) = if last {
            (GOLD, FINISH_HALF)
        } else {
            (CHECKPOINT, CHECKPOINT_HALF)
        };
        for dx in -half..=half {
            for dz in -half..=half {
                assert_eq!(map.get([x + dx, y - 1, z + dz]), Some(pad), "{name}");
                for up in 0..3 {
                    assert_eq!(map.get([x + dx, y + up, z + dz]), None, "{name}: room");
                }
            }
        }
        // the east face of the box is the checkpoint's edge: the next module starts past it
        assert_eq!(x + half, map.size[0] - 1, "{name}");
        for (mark, at) in &map.marks {
            assert!(map.index(*at).is_some(), "{name}: {mark} in its box");
        }
        // its own colour, and no checkpoint block but its own
        assert!(map.palette.contains(&colour), "{name}");
        let checkpoints = map
            .cells
            .iter()
            .filter(|&&cell| cell > 0 && map.palette[cell as usize - 1] == CHECKPOINT)
            .count();
        let expected = if last { 0 } else { 9 };
        assert_eq!(checkpoints, expected, "{name}");
    }
}

/// Checks the move `feat` of `module` against the physics, and that its blocks are there.
fn check(name: &str, module: &Module, line: Line, feat: &Feat) {
    let map = &module.map;
    let colour = |block: Option<&str>| block.is_some_and(|b| b != CHUTE);
    match *feat {
        Feat::Gap {
            from,
            gap,
            rise,
            jump,
        } => {
            let [x, y, z] = from;
            assert!(colour(map.get(from)), "{name}: the edge {from:?}");
            // empty columns, from the bottom up over the body
            for cx in x + 1..=x + gap {
                for cy in 0..=y + rise + 3 {
                    assert_eq!(map.get([cx, cy, z]), None, "{name}: {feat:?} at {cx},{cy}");
                }
            }
            let landing = [x + gap + 1, y + rise, z];
            assert!(map.get(landing).is_some(), "{name}: {feat:?} lands");
            for up in 1..=2 {
                assert_eq!(map.get([landing[0], landing[1] + up, z]), None, "{name}");
            }
            let speed = jump_speed(jump);
            if rise == 2 {
                assert!(
                    jumps_into_mantle(speed, gap, rise),
                    "{name}: {feat:?} reaches the wall"
                );
                assert!(gap > 0);
            } else {
                assert!(rise <= 1, "{name}: {feat:?}");
                assert!(
                    gap <= clears(speed, rise),
                    "{name}: {feat:?} is cleared ({})",
                    clears(speed, rise)
                );
                let weaker = match jump {
                    Jump::Sprint => None,
                    Jump::Long => Some(Jump::Sprint),
                    Jump::Downhill { .. } => Some(Jump::Long),
                };
                if let Some(weaker) = weaker {
                    assert!(
                        gap > clears(jump_speed(weaker), rise),
                        "{name}: {feat:?} also cleared by {weaker:?}"
                    );
                }
            }
        }
        Feat::Mantle { at, rise } => {
            let [x, y, z] = at;
            // higher than a jump, within a mantle's reach over its top
            assert!(rise as f32 > jump_apex(), "{name}: {feat:?}");
            assert!(
                rise as f32 <= jump_apex() + MANTLE_MAX_RISE - MANTLE_MARGIN,
                "{name}: {feat:?}"
            );
            for up in 0..rise {
                assert!(map.get([x, y + up, z]).is_some(), "{name}: {feat:?}");
            }
            assert_eq!(map.get([x, y + rise, z]), None, "{name}: room on top");
            assert_eq!(map.get([x, y + rise + 1, z]), None, "{name}: room on top");
            assert_eq!(map.get([x - 1, y, z]), None, "{name}: room before");
            assert!(
                map.get([x - 1, y - 1, z]).is_some(),
                "{name}: a floor before"
            );
        }
        Feat::Drop { from, drop } => {
            let [x, y, z] = from;
            assert!(map.get(from).is_some(), "{name}: {feat:?}");
            assert!(
                drop as f32 > SAFE_FALL + 0.5,
                "{name}: {feat:?} is a hard landing"
            );
            assert!(map.get([x + 1, y - drop, z]).is_some(), "{name}: {feat:?}");
            for cy in y - drop + 1..=y + 2 {
                assert_eq!(map.get([x + 1, cy, z]), None, "{name}: {feat:?} at {cy}");
            }
        }
        Feat::Chimney {
            floor,
            ref ledges,
            top,
        } => {
            let [x, y, z] = floor;
            assert!(map.get(floor).is_some(), "{name}: its floor");
            // two wide between its walls, walled on its sides, open over its floor
            for cy in y + 3..top {
                assert_eq!(
                    map.get([x - 1, cy, z]),
                    Some(modules::CHIMNEY_WALL),
                    "{name}"
                );
                assert_eq!(
                    map.get([x + 2, cy, z]),
                    Some(modules::CHIMNEY_WALL),
                    "{name}"
                );
                assert_eq!(
                    map.get([x, cy, z - 2]),
                    Some(modules::CHIMNEY_WALL),
                    "{name}"
                );
            }
            assert_eq!(map.get([x - 1, y + 1, z]), None, "{name}: its door");
            assert!(map.get([x + 2, top, z]).is_some(), "{name}: its exit");
            assert_eq!(map.get([x + 2, top + 1, z]), None, "{name}: its exit");
            let mut levels = vec![y];
            for (k, &ledge) in ledges.iter().enumerate() {
                let side = if k % 2 == 0 { x + 1 } else { x };
                assert!(map.get([side, ledge, z]).is_some(), "{name}: ledge {ledge}");
                levels.push(ledge);
            }
            levels.push(top);
            // each step asks for a kick, and two kicks and a mantle make it
            for pair in levels.windows(2) {
                let step = (pair[1] - pair[0]) as f32;
                assert!(step > jump_apex() + MANTLE_MAX_RISE, "{name}: {levels:?}");
                assert!(step <= chimney_step(), "{name}: {levels:?}");
            }
        }
        Feat::Flue { floor, top } => {
            let [x, y, z] = floor;
            assert!(map.get(floor).is_some(), "{name}: its floor");
            // two wide between its walls, walled on its sides, empty inside up to its exit
            for cy in y + 3..top {
                for (cx, cz) in [(x - 1, z), (x + 2, z), (x, z - 2), (x, z + 2)] {
                    assert_eq!(map.get([cx, cy, cz]), Some(modules::CHIMNEY_WALL), "{name}");
                }
            }
            for cy in y + 1..top + 2 {
                for cx in [x, x + 1] {
                    for cz in z - 1..=z + 1 {
                        assert_eq!(map.get([cx, cy, cz]), None, "{name}: {feat:?} at {cy}");
                    }
                }
            }
            assert_eq!(map.get([x - 1, y + 1, z]), None, "{name}: its door");
            assert!(map.get([x + 2, top, z]).is_some(), "{name}: its exit");
            assert_eq!(map.get([x + 2, top + 1, z]), None, "{name}: its exit");
            // too tall for the kicks of a jump, within what the axes climb on a whole stamina
            assert!((top - y) as f32 > chimney_step(), "{name}: {feat:?}");
            assert!(top - y <= EXPERT_CLIMB, "{name}: {feat:?}");
            // on the classic route the flue is the expert line's; a stage of the advanced
            // route may teach it on its normal line
            assert!(
                line == Line::Expert || name.starts_with("adv-"),
                "{name}: a flue is for the axes' kicks"
            );
        }
        Feat::Climb { foot, height } => {
            let [x, y, z] = foot;
            assert_eq!(map.get(foot), None, "{name}: {feat:?} room");
            assert!(map.get([x, y - 1, z]).is_some(), "{name}: {feat:?} stands");
            for up in 0..height {
                assert!(map.get([x + 1, y + up, z]).is_some(), "{name}: {feat:?}");
            }
            assert_eq!(map.get([x + 1, y + height, z]), None, "{name}: on top");
            // more than a mantle, within the stamina: a normal line's with room to spare
            assert!(height as f32 > jump_apex() + MANTLE_MAX_RISE, "{name}");
            let most = match line {
                Line::Normal => SAFE_CLIMB,
                Line::Expert => EXPERT_CLIMB,
            };
            assert!(height <= most, "{name}: {feat:?}");
            assert!((EXPERT_CLIMB as f32) < CLIMB_STAMINA);
        }
        Feat::Swing { from, anchor, to } => {
            let [x, y, z] = from;
            assert!(map.get(from).is_some() && map.get([x + 1, y, z]).is_none());
            assert_eq!(map.get(anchor), Some(ANCHOR), "{name}: {feat:?}");
            for side in [-1, 1] {
                let at = [anchor[0], anchor[1], anchor[2] + side];
                assert_eq!(map.get(at), Some(LANTERN), "{name}: lit");
            }
            assert!(map.get(to).is_some() && map.get([to[0] - 1, to[1], z]).is_none());
            // too far to jump
            assert!(to[0] - x - 1 > long_jump_gap(), "{name}: {feat:?}");
            // a swing that goes on to another hook lands where the last one takes it
            let goes_on = module
                .feats
                .iter()
                .any(|(_, f)| matches!(f, Feat::Rehook { from, .. } if *from == anchor));
            // in reach from the eyes at the edge, the ray free
            let eyes = [x as f32 + 1.0, y as f32 + 1.0 + EYES, z as f32 + 0.5];
            let hook = centre(anchor);
            assert!(distance(eyes, hook) <= ANCHOR_REACH, "{name}: {feat:?}");
            for at in segment(eyes, hook) {
                assert!(at == anchor || !solid(map, at), "{name}: {at:?} in the way");
            }
            assert!(anchor[1] - y >= 4, "{name}: {feat:?} pulls up");
            // the swing back up to the height it left at reaches over the landing, not higher
            let body = [eyes[0], y as f32 + 1.9, eyes[2]];
            let mirror = 2.0 * hook[0] - body[0];
            if !goes_on {
                assert!(to[0] as f32 <= mirror, "{name}: {feat:?} lands ({mirror})");
                assert!(to[1] <= y, "{name}: {feat:?} never climbs");
            }
            // the arc is free of blocks
            let rope = distance(body, [hook[0], hook[1], body[2]]);
            let start = (body[1] - hook[1]).atan2(body[0] - hook[0]);
            // the mirror of the start across the vertical under the hook
            let end = -std::f32::consts::PI - start;
            let steps = 64;
            for step in 0..=steps {
                let angle = start + (end - start) * step as f32 / steps as f32;
                let bx = hook[0] + rope * angle.cos();
                let by = hook[1] + rope * angle.sin();
                // over the landing: its top is reached past its edge
                if bx + BODY_WIDTH / 2.0 > to[0] as f32 {
                    break;
                }
                // jumped off: the body past the edge it left
                if bx - BODY_WIDTH / 2.0 < (x + 1) as f32 {
                    continue;
                }
                assert!(by - 0.9 > 0.0, "{name}: {feat:?} over the bottom");
                assert!(!body_hits(map, bx, by - 0.9, z), "{name}: {feat:?} at {bx}");
            }
        }
        Feat::ZipHook {
            top,
            bottom,
            anchor,
            to,
        } => {
            assert_eq!(map.get(anchor), Some(ANCHOR), "{name}: {feat:?}");
            for side in [-1, 1] {
                let at = [anchor[0], anchor[1], anchor[2] + side];
                assert_eq!(map.get(at), Some(LANTERN), "{name}: lit");
            }
            assert!(
                module.feats.iter().any(|(_, f)| matches!(f,
                    Feat::Zip { top: t, bottom: b } if *t == top && *b == bottom)),
                "{name}: {feat:?} off a zipline"
            );
            // from some point of the cable's hanging part, the eyes of its rider reach the
            // anchor, ahead and up, the ray free, and the swing back up reaches over the landing
            let tie = |post: [i32; 3]| {
                [
                    post[0] as f32 + 0.5,
                    post[1] as f32 + ZIPLINE_TIE,
                    post[2] as f32 + 0.5,
                ]
            };
            let (a, b) = (tie(top), tie(bottom));
            let length = distance(a, b);
            let hook = centre(anchor);
            let from = (0..=(length * 4.0) as i32).any(|step| {
                let along = (step as f32 / 4.0).clamp(1.0, length - 1.0) / length;
                let eyes = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * along);
                let eyes = [eyes[0], eyes[1] - 2.1 + EYES, eyes[2]];
                distance(eyes, hook) <= ANCHOR_REACH
                    && hook[0] > eyes[0] + 4.0
                    && hook[1] > eyes[1] + 4.0
                    && (to[0] as f32) <= 2.0 * hook[0] - eyes[0]
                    && (to[1] as f32) < eyes[1] - EYES
                    && segment(eyes, hook)
                        .into_iter()
                        .all(|at| at == anchor || !solid(map, at))
            });
            assert!(from, "{name}: {feat:?} from no point of the cable");
            assert!(map.get(to).is_some() && map.get([to[0] - 1, to[1], to[2]]).is_none());
        }
        Feat::Rehook { from, anchor } => {
            for hook in [from, anchor] {
                assert_eq!(map.get(hook), Some(ANCHOR), "{name}: {feat:?}");
                for side in [-1, 1] {
                    let at = [hook[0], hook[1], hook[2] + side];
                    assert_eq!(map.get(at), Some(LANTERN), "{name}: lit");
                }
            }
            assert_eq!(from[2], anchor[2], "{name}: {feat:?} on its line");
            assert!(anchor[0] > from[0] + 4, "{name}: {feat:?} further on");
            // within the reach of a player swinging on the first, which carries it up to a rope
            // of a few blocks toward the second, in sight of it
            let (a, b) = (centre(from), centre(anchor));
            assert!(distance(a, b) <= ANCHOR_REACH + 6.0, "{name}: {feat:?}");
            let near = |at: [i32; 3], hook: [i32; 3]| (0..3).all(|i| (at[i] - hook[i]).abs() <= 2);
            for at in segment(a, b) {
                assert!(
                    near(at, from) || near(at, anchor) || !solid(map, at),
                    "{name}: {feat:?} {at:?} in the way"
                );
            }
        }
        Feat::Vault { from, lip } => {
            let [x, y, z] = from;
            assert!(map.get(from).is_some(), "{name}: {feat:?}");
            assert_eq!(map.get(lip), Some(ANCHOR), "{name}: {feat:?}");
            for side in [-1, 1] {
                assert_eq!(
                    map.get([lip[0], lip[1] + 1, lip[2] + side]),
                    Some(LAMP),
                    "{name}"
                );
            }
            // room on top of the lip, and too high for a mantle
            for up in 1..=2 {
                assert_eq!(map.get([lip[0], lip[1] + up, lip[2]]), None, "{name}: room");
            }
            let rise = (lip[1] - y) as f32;
            assert!(rise > jump_apex() + MANTLE_MAX_RISE, "{name}: {feat:?}");
            // in reach from the eyes at the edge, the ray to its west face free
            let eyes = [x as f32 + 1.0, y as f32 + 1.0 + EYES, z as f32 + 0.5];
            let face = [
                lip[0] as f32 - 0.01,
                lip[1] as f32 + 0.5,
                lip[2] as f32 + 0.5,
            ];
            assert!(distance(eyes, face) <= ANCHOR_REACH, "{name}: {feat:?}");
            for at in segment(eyes, face) {
                assert!(!solid(map, at), "{name}: {at:?} in the way");
            }
        }
        Feat::Catch { from, cap, anchor } => {
            assert!(map.get(from).is_some(), "{name}: {feat:?}");
            assert_eq!(map.get(cap), Some(CAP), "{name}");
            assert_eq!(map.get(anchor), Some(ANCHOR), "{name}: {feat:?}");
            for side in [-1, 1] {
                let at = [anchor[0], anchor[1], anchor[2] + side];
                assert_eq!(map.get(at), Some(LANTERN), "{name}: lit");
            }
            // the top of the bounce of a drop from `from`, a block lower, its eyes within reach
            // of the anchor, under it
            let fallen = (from[1] - cap[1]) as f32;
            assert!(fallen >= 2.0, "{name}: {feat:?}");
            let feet = (cap[1] + 1) as f32 + bounce(fallen) - 1.0;
            let eyes = [cap[0] as f32 + 0.5, feet + EYES, cap[2] as f32 + 0.5];
            let hook = centre(anchor);
            assert!(distance(eyes, hook) <= ANCHOR_REACH, "{name}: {feat:?}");
            assert!(hook[1] > eyes[1] + 1.0, "{name}: {feat:?} above the top");
            for cy in cap[1] + 1..=feet as i32 + 2 {
                assert_eq!(map.get([cap[0], cy, cap[2]]), None, "{name}: {feat:?}");
            }
            for at in segment(eyes, hook) {
                assert!(at == anchor || !solid(map, at), "{name}: {at:?} in the way");
            }
        }
        Feat::Bounce { from, cap, to } => {
            let [x, y, z] = from;
            assert!(map.get(from).is_some(), "{name}: {feat:?}");
            for dx in -1..=1 {
                for dz in -1..=1 {
                    assert_eq!(map.get([cap[0] + dx, cap[1], cap[2] + dz]), Some(CAP));
                }
            }
            let fallen = (y - cap[1]) as f32;
            assert!(fallen >= 2.0, "{name}: {feat:?}");
            let top = (cap[1] + 1) as f32 + bounce(fallen);
            assert!(
                top >= (to[1] + 1) as f32 + BOUNCE_MARGIN,
                "{name}: {feat:?} reaches {top}"
            );
            assert!((1..=6).contains(&(cap[0] - x)), "{name}: {feat:?}");
            assert!((1..=7).contains(&(to[0] - cap[0])), "{name}: {feat:?}");
            assert!(map.get(to).is_some(), "{name}: {feat:?}");
            for up in 1..=2 {
                assert_eq!(map.get([to[0], to[1] + up, z]), None, "{name}");
            }
            // nothing over the cap up to the landing
            for cy in cap[1] + 1..=to[1] + 2 {
                assert_eq!(map.get([cap[0], cy, cap[2]]), None, "{name}: {feat:?}");
            }
        }
        Feat::Launch { cap } => {
            assert_eq!(map.get(cap), Some(CAP), "{name}");
            for cy in cap[1] + 1..=cap[1] + BOUNCE_HEIGHT as i32 {
                assert_eq!(map.get([cap[0], cy, cap[2]]), None, "{name}: {feat:?}");
            }
        }
        Feat::Zip { top, bottom } => {
            assert_eq!(map.get(top), Some(POST), "{name}");
            assert_eq!(map.get(bottom), Some(POST), "{name}");
            let tie = |post: [i32; 3]| {
                [
                    post[0] as f32 + 0.5,
                    post[1] as f32 + ZIPLINE_TIE,
                    post[2] as f32 + 0.5,
                ]
            };
            let (a, b) = (tie(top), tie(bottom));
            let length = distance(a, b);
            assert!((3.0..=ZIPLINE_REACH - 2.0).contains(&length), "{length}");
            let slope = ((a[1] - b[1]) / length).asin().to_degrees();
            assert!((6.0..=30.0).contains(&slope), "{name}: {slope}°");
            assert!(bottom[0] > top[0]);
            // in sight, and a rider's body hangs free under it once off the posts
            for at in segment(a, b) {
                assert!(
                    at == top || at == bottom || !solid(map, at),
                    "{name}: {at:?}"
                );
            }
            let steps = (length * 4.0) as i32;
            for step in 0..=steps {
                let along = length * step as f32 / steps as f32;
                if along < 1.5 || along > length - 1.5 {
                    continue;
                }
                let t = along / length;
                let x = a[0] + (b[0] - a[0]) * t;
                let hands = a[1] + (b[1] - a[1]) * t;
                assert!(
                    !body_hits(map, x, hands - 0.3 - 1.8, top[2]),
                    "{name}: a rider at {x} hits"
                );
            }
            // a player standing on the islet of the top post catches the cable with a press of
            // use, as the Codex says, from under it: from some cell by the post's mast, the part
            // of the cable a body hangs from is over its head, within reach of its hands, and the
            // body hangs free there
            let mut foot = top[1];
            while map.get([top[0], foot - 1, top[2]]) == Some(POST) {
                foot -= 1;
            }
            let way = [0, 1, 2].map(|i| (b[i] - a[i]) / length);
            let at = |along: f32| [0, 1, 2].map(|i| a[i] + way[i] * along);
            let mut catches = Vec::new();
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let (cx, cz) = (top[0] + dx, top[2] + dz);
                    let standable = solid(map, [cx, foot - 1, cz])
                        && !solid(map, [cx, foot, cz])
                        && !solid(map, [cx, foot + 1, cz]);
                    if !standable {
                        continue;
                    }
                    let feet = [cx as f32 + 0.5, foot as f32, cz as f32 + 0.5];
                    let hands = [
                        feet[0],
                        feet[1] + BODY_HEIGHT + ZIP_HANDS_ABOVE_HEAD,
                        feet[2],
                    ];
                    let along = ([0, 1, 2]
                        .map(|i| (hands[i] - a[i]) * way[i])
                        .iter()
                        .sum::<f32>())
                    .clamp(ZIP_END_CLEAR, length - ZIP_END_CLEAR);
                    let cable = at(along);
                    let reach = distance(cable, hands);
                    let over_head = cable[1] - (feet[1] + BODY_HEIGHT);
                    let hanging = cable[1] - ZIP_HANDS_ABOVE_HEAD - BODY_HEIGHT;
                    let free = !body_hits(map, cable[0], hanging, top[2]);
                    catches.push(([cx, cz], reach, over_head, free));
                }
            }
            assert!(
                catches
                    .iter()
                    .any(|&(_, reach, over_head, free)| reach <= ZIP_GRAB - 0.2
                        && over_head > 0.0
                        && free),
                "{name}: the zipline is not caught from its islet: {catches:?}"
            );
            // the rider stops over the landing, a short drop above it; or over another cable,
            // a short drop under it, caught in the air; or the grapple goes on from there
            let stop = [bottom[0] - 1, bottom[1], bottom[2]];
            let under = module.feats.iter().any(|(_, f)| match *f {
                Feat::Zip { top: t, bottom: b } if t[0] < stop[0] && stop[0] < b[0] => {
                    let (ta, tb) = (tie(t), tie(b));
                    let at = stop[0] as f32 + 0.5;
                    let y = ta[1] + (tb[1] - ta[1]) * (at - ta[0]) / (tb[0] - ta[0]);
                    (1.0..=4.0).contains(&(tie(bottom)[1] - y))
                }
                Feat::ZipHook { bottom: b, .. } => b == bottom,
                _ => false,
            });
            assert!(
                under || (2..=5).any(|down| map.get([stop[0], stop[1] - down, stop[2]]).is_some()),
                "{name}: a landing under the end"
            );
        }
        Feat::Glide { from, to, flaps } => {
            let (a, b) = glide_line(module, from, to);
            let height = a[1] - b[1];
            let length = b[0] - a[0];
            assert!(height > 0.0 && length > 0.0, "{name}: {feat:?}");
            assert!(flaps <= FLAPS, "{name}: {feat:?}");
            if line == Line::Normal {
                assert_eq!(flaps, 0, "{name}: the normal line glides on its height");
            } else {
                assert!(flaps > 0, "{name}: the expert line flaps");
            }
            let reach = GLIDE_RATIO * (height + FLAP_HEIGHT * flaps as f32);
            assert!(length <= reach, "{name}: {feat:?} {length} > {reach}");
            // nothing in the way of the straight line
            for at in segment(a, b) {
                assert!(!solid(map, at), "{name}: {feat:?} hits {at:?}");
            }
            assert!(map.get(to).is_some(), "{name}: the landing");
        }
        Feat::Thermal { at, half } => {
            assert_eq!(map.get(at), Some(BRAZIER), "{name}");
            let mut over = 0;
            for (_, glide) in &module.feats {
                let Feat::Glide { from, to, .. } = *glide else {
                    continue;
                };
                let (a, b) = glide_line(module, from, to);
                let (body, z) = line_at(a, b, at[0] as f32 + 0.5);
                if (z - (at[2] as f32 + 0.5)).abs() > half as f32 + 0.5 {
                    continue;
                }
                let above = body - 0.9 - (at[1] + 1) as f32;
                assert!(
                    (THERMAL_LOW..=THERMAL_HIGH).contains(&above),
                    "{name}: {feat:?} {above} under the glide"
                );
                for cy in at[1] + 1..(body - 0.9) as i32 {
                    assert_eq!(map.get([at[0], cy, z as i32]), None, "{name}: the air");
                }
                over += 1;
            }
            assert!(over > 0, "{name}: {feat:?} under a glide");
        }
        Feat::Ring { centre: ring } => {
            let [x, y, z] = ring;
            // a halo lying flat: ember blocks on the edges of a square of five, open inside
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let edge = dx == -2 || dx == 2 || dz == -2 || dz == 2;
                    let at = [x + dx, y, z + dz];
                    assert_eq!(map.get(at), edge.then_some(RING), "{name}: {at:?}");
                }
            }
            let glides = module.feats.iter().filter_map(|(on, glide)| match *glide {
                Feat::Glide { from, to, .. } => Some((*on, glide_line(module, from, to))),
                _ => None,
            });
            let mut marked = false;
            for (on, (a, b)) in glides {
                // under the line of every glide over it, its feet a block over the halo at least
                // anywhere over it: the planned line is a glider's lowest, a real glide's higher
                for step in 0..=12 {
                    let sx = x as f32 - 2.0 + step as f32 * 0.5;
                    let (body, gz) = line_at(a, b, sx);
                    if (gz - (z as f32 + 0.5)).abs() <= 2.5 + BODY_WIDTH / 2.0 {
                        let clear = body - 0.9 - (y + 1) as f32;
                        assert!(
                            clear >= 1.0,
                            "{name}: {feat:?} {clear} under a glide at {sx}"
                        );
                    }
                }
                // on the best line: the normal glide over its middle, near enough to be seen
                let (body, gz) = line_at(a, b, x as f32 + 0.5);
                let over = body - 0.9 - (y + 1) as f32;
                marked |= on == Line::Normal
                    && (gz - (z as f32 + 0.5)).abs() <= 1.0
                    && (1.0..=8.0).contains(&over);
            }
            assert!(marked, "{name}: {feat:?} under the normal line");
            // over no brazier, whose thermal it would stop
            for dx in -2..=2 {
                for cy in 0..y {
                    for dz in -2..=2 {
                        assert_ne!(map.get([x + dx, cy, z + dz]), Some(BRAZIER), "{name}");
                    }
                }
            }
        }
    }
}

#[test]
fn every_move_of_every_module_is_within_the_physics() {
    // the numbers the moves are checked with
    assert_eq!(sprint_gap(), 3);
    assert_eq!(long_jump_gap(), 4);
    assert!((jump_apex() - 1.25).abs() < 0.01);
    assert!((chimney_step() - 5.05).abs() < 0.02, "{}", chimney_step());
    for (name, module) in every_module() {
        for (line, feat) in &module.feats {
            check(&name, &module, *line, feat);
        }
    }
}

/// The moves of `module` on `line`.
fn on(module: &Module, line: Line) -> Vec<&Feat> {
    module
        .feats
        .iter()
        .filter(|(on, _)| *on == line)
        .map(|(_, feat)| feat)
        .collect()
}

#[test]
fn each_section_asks_for_its_moves() {
    for (section, name, module) in all_modules() {
        let normal = on(&module, Line::Normal);
        let expert = on(&module, Line::Expert);
        let all: Vec<&Feat> = module.feats.iter().map(|(_, feat)| feat).collect();
        let any = |feats: &[&Feat], test: &dyn Fn(&Feat) -> bool| feats.iter().any(|f| test(f));
        match section {
            0 => {
                let long = |f: &Feat| {
                    matches!(
                        f,
                        Feat::Gap {
                            jump: Jump::Long,
                            ..
                        }
                    )
                };
                assert!(any(&normal, &long), "{name}: a long jump");
                assert!(
                    any(&normal, &|f| matches!(f, Feat::Mantle { .. })),
                    "{name}"
                );
                assert!(any(&normal, &|f| matches!(f, Feat::Drop { .. })), "{name}");
                assert!(!expert.is_empty());
            }
            1 => {
                assert!(
                    any(&normal, &|f| matches!(f, Feat::Chimney { .. })),
                    "{name}"
                );
                assert!(any(&normal, &|f| matches!(f, Feat::Climb { .. })), "{name}");
                // the expert line kicks up a flue instead of part of the ice
                assert!(any(&expert, &|f| matches!(f, Feat::Flue { .. })), "{name}");
                assert!(any(&expert, &|f| matches!(f, Feat::Climb { .. })), "{name}");
                let ice = |line: &[&Feat]| -> i32 {
                    line.iter()
                        .map(|f| match f {
                            Feat::Climb { height, .. } => *height,
                            _ => 0,
                        })
                        .sum()
                };
                assert!(
                    ice(&expert) < ice(&normal),
                    "{name}: less ice on the expert line"
                );
                let rise = module.map.at("checkpoint")[1] - module.map.at("start")[1];
                assert!((28..=40).contains(&rise), "{name}: {rise}");
            }
            2 => {
                assert!(any(&normal, &|f| matches!(f, Feat::Swing { .. })), "{name}");
                assert!(
                    any(&all, &|f| matches!(
                        f,
                        Feat::Bounce { .. } | Feat::Catch { .. }
                    )),
                    "{name}"
                );
                assert!(
                    any(&expert, &|f| matches!(
                        f,
                        Feat::Swing { .. } | Feat::Catch { .. }
                    )),
                    "{name}"
                );
                // a swing goes on to another hook without a touch of the ground
                assert!(any(&all, &|f| matches!(f, Feat::Rehook { .. })), "{name}");
                let zips = all.iter().filter(|f| matches!(f, Feat::Zip { .. })).count();
                assert_eq!(zips, 1, "{name}");
                let map = &module.map;
                assert!(map.marks.contains_key("zip_top") && map.marks.contains_key("zip_bottom"));
            }
            _ => {
                assert!(any(&normal, &|f| matches!(f, Feat::Glide { .. })), "{name}");
                assert!(any(&expert, &|f| matches!(f, Feat::Glide { .. })), "{name}");
                assert!(any(&all, &|f| matches!(f, Feat::Thermal { .. })), "{name}");
                assert!(any(&all, &|f| matches!(f, Feat::Ring { .. })), "{name}");
            }
        }
        props_are_used(&name, &module);
    }
    for (_, name, module) in advanced_modules() {
        props_are_used(&name, &module);
    }
}

/// Every anchor of `module`'s map is one a move hooks, and every stem is under a cap.
fn props_are_used(name: &str, module: &Module) {
    let all: Vec<&Feat> = module.feats.iter().map(|(_, feat)| feat).collect();
    {
        let map = &module.map;
        for x in 0..map.size[0] {
            for y in 0..map.size[1] {
                for z in 0..map.size[2] {
                    let at = [x, y, z];
                    if map.get(at) == Some(ANCHOR) {
                        assert!(
                            all.iter().any(|f| match **f {
                                Feat::Swing { anchor, .. }
                                | Feat::Rehook { anchor, .. }
                                | Feat::Catch { anchor, .. }
                                | Feat::ZipHook { anchor, .. } => anchor == at,
                                Feat::Vault { lip, .. } =>
                                    lip[0] == x && lip[1] == y && (lip[2] - z).abs() <= 1,
                                _ => false,
                            }),
                            "{name}: an anchor of no swing at {at:?}"
                        );
                    }
                    if map.get([x, y, z]) == Some(STEM) {
                        assert!(
                            map.get([x, y + 1, z]).is_some(),
                            "{name}: a stem under a cap"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_course_of_the_months_leads_from_the_start_to_the_finish() {
    assert_eq!(LAYOUTS, 81);
    let mut volumes = [0; SECTIONS];
    for (section, _, module) in all_modules() {
        let [x, y, z] = module.map.size;
        volumes[section] = volumes[section].max(x * y * z);
    }
    // the gameplay clears a course in one tick of `fill` (131 072 cells a tick)
    assert!(volumes.iter().sum::<i32>() <= 131_072, "{volumes:?}");
    for layout in 0..LAYOUTS {
        let course = Course::of_layout(layout);
        assert_eq!(course.layout(), layout);
        assert_eq!(course.ghost_course(), format!("skyway-{layout:02}"));
        assert_eq!(course.modules.len(), SECTIONS);
        assert_eq!(course.checkpoint(0).centre, START);
        for (section, module) in course.modules.iter().enumerate() {
            let before = course.checkpoint(section);
            let after = course.checkpoint(section + 1);
            // each module just past the checkpoint before, its start on it, the next inside
            assert_eq!(module.corner[0], before.centre[0] + before.half + 1);
            assert_eq!(
                module.at("start"),
                Some([module.corner[0], before.centre[1] + 1, before.centre[2]])
            );
            assert!(module.contains(after.centre), "{layout}: {section}");
            assert_eq!(
                module.at("checkpoint"),
                Some([after.centre[0], after.centre[1] + 1, after.centre[2]])
            );
            for other in &course.modules[section + 1..] {
                assert!(other.corner[0] >= module.corner[0] + module.size[0]);
            }
            assert!(!module.contains(START));
            assert_eq!(module.name, module_name(section, course.variants[section]));
        }
        // the zipline of the islets
        let (top, bottom) = course.zipline().expect("the islets' zipline");
        assert!(course.modules[2].contains(top) && course.modules[2].contains(bottom));
        // the falls: under each section, back to its checkpoint, every mark over it
        for index in 0..CHECKPOINTS {
            let pad = course.checkpoint(index);
            let feet = course.respawn(index);
            assert_eq!(course.checkpoint_at(feet), Some(index), "{layout}: {index}");
            assert!(!course.fallen(feet, index));
            let fall = course.fall_y(index);
            let module = &course.modules[index.min(SECTIONS - 1)];
            assert!(module.corner[1] as f32 - fall >= FALL_MARGIN as f32);
            assert!(pad.centre[1] as f32 + 1.0 - fall >= FALL_MARGIN as f32);
            for at in module.marks.values() {
                assert!(at[1] as f32 > fall, "{at:?}");
            }
        }
        // the marks between two checkpoints are in no zone
        for module in &course.modules {
            for (name, at) in &module.marks {
                if name == "checkpoint" || name == "start" {
                    continue;
                }
                let feet = [at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5];
                assert_eq!(course.checkpoint_at(feet), None, "{name}");
            }
        }
    }
    assert!(START[0] - START_HALF > BOX_HALF + 1);
}

#[test]
fn the_default_course_is_the_first() {
    let course = Course::default();
    assert_eq!(course.variants, [0; SECTIONS]);
    assert_eq!(course.layout(), 0);
    assert_eq!(course.ghost_course(), "skyway-00");
    assert_eq!(Course::of_layout(80).variants, [2; SECTIONS]);
    assert_eq!(Course::of_layout(1).variants, [1, 0, 0, 0]);
    assert_eq!(Course::of_layout(3).variants, [0, 1, 0, 0]);
    assert_eq!(Course::of_layout(500).layout(), 80, "the last past them");
}

#[test]
fn the_month_picks_the_course() {
    let day = 86_400;
    assert_eq!(month_of(0), 0, "1970-01-01");
    assert_eq!(month_of(31 * day - 1), 0, "1970-01-31");
    assert_eq!(month_of(31 * day), 1, "1970-02-01");
    // 2026-12-02 and 2027-01-01, 2028-02-29
    assert_eq!(month_of(1_796_169_600), 56 * 12 + 11);
    assert_eq!(month_of(1_798_761_600), 57 * 12);
    assert_eq!(month_of(1_835_395_200), 58 * 12 + 1);
    // a month, a course, the same for every server; the months change it
    let months: Vec<usize> = (0..24).map(|m| layout_of_month(684 + m)).collect();
    assert_eq!(
        months,
        (0..24)
            .map(|m| layout_of_month(684 + m))
            .collect::<Vec<_>>()
    );
    let mut seen = months.clone();
    seen.sort();
    seen.dedup();
    assert!(seen.len() >= 16, "{months:?}");
    for pair in months.windows(2) {
        assert!(pair[0] < LAYOUTS);
        assert_ne!(pair[0], pair[1], "{months:?}");
    }
    assert_eq!(
        variants_of_month(684),
        Course::of_layout(layout_of_month(684)).variants
    );
}

#[test]
fn a_round_starts_on_the_months_course_unless_one_was_forced() {
    assert_eq!(round_layout(7, false, 7), 7);
    assert_eq!(round_layout(7, false, 42), 42, "a new month");
    assert_eq!(round_layout(7, true, 42), 7, "forced");
}

#[test]
fn the_checkpoints_their_zones_and_the_falls() {
    let course = Course::default();
    for index in 0..CHECKPOINTS {
        let pad = course.checkpoint(index);
        let feet = course.respawn(index);
        let [x, y, z] = feet;
        let edge = pad.half as f32 + 0.7;
        assert_eq!(course.checkpoint_at([x + edge, y + 1.2, z]), Some(index));
        assert_eq!(course.checkpoint_at([x + edge + 0.5, y, z]), None);
        assert_eq!(course.checkpoint_at([x, y + 4.0, z]), None);
        let fall = course.fall_y(index);
        assert!(course.fallen([x, fall - 0.1, z], index));
    }
}

#[test]
fn the_players_start_on_the_start_in_the_box_first() {
    let course = Course::default();
    for count in 1..=16 {
        let starts = course.start_positions(count);
        assert_eq!(starts.len(), count);
        for at in starts {
            assert_eq!(course.checkpoint_at(at), Some(0), "{count}: {at:?}");
            let [x, y, z] = at;
            assert_eq!(
                cell_at(x.floor() as i32, y as i32 - 1, z.floor() as i32),
                Some(GOLD)
            );
        }
    }
    let [x, y, z] = WAITING_SPAWN;
    assert_eq!(cell_at(x as i32, y as i32 - 1, z as i32), Some(GLASS));
    assert_eq!(cell_at(0, BOX_Y + 1, 0), None);
    assert_eq!(cell_at(BOX_HALF, BOX_Y + 1, 0), Some(GLASS), "a wall");
    assert_eq!(surface(0, 0), Some(BOX_Y));
    assert_eq!(surface(BOX_HALF, 0), Some(BOX_Y + BOX_WALL));
    assert_eq!(surface(START[0], START[2]), Some(START[1]));
    assert_eq!(surface(30, 0), None);
    let (min, max) = course.start_region();
    assert_eq!(cell_at(min[0], min[1], min[2]), Some(GOLD));
    assert_eq!(cell_at(max[0] + 1, max[1], max[2]), None);
}

/// The worldgen's cell (`super::cell`, shadowed here by the test's own).
fn cell_at(x: i32, y: i32, z: i32) -> Option<&'static str> {
    super::cell(x, y, z)
}

#[test]
fn the_kit_grows_at_each_checkpoint() {
    assert_eq!(kit(0), []);
    assert_eq!(kit(1), [Gear::IceAxes]);
    assert_eq!(kit(2), [Gear::IceAxes, Gear::Grapple]);
    assert_eq!(kit(3), Gear::ALL);
    assert_eq!(kit(FINISH), Gear::ALL, "kept to the finish");
    assert_eq!(given_at(0), None);
    assert_eq!(given_at(2), Some(Gear::Grapple));
    assert_eq!(given_at(FINISH), None);
    // The body beside the kit, four passive accessories at most: the axes take the knee pads'
    assert_eq!(
        loadout(0),
        ["grip_gloves", "slide_greaves", "crampon_soles", "knee_pads"]
    );
    assert_eq!(
        loadout(1),
        ["ice_axe", "grip_gloves", "slide_greaves", "crampon_soles"]
    );
    assert_eq!(
        loadout(FINISH),
        [
            "ice_axe",
            "chain_grapple",
            "elytra",
            "grip_gloves",
            "slide_greaves",
            "crampon_soles"
        ]
    );
    assert_eq!(section_key(1), "skyway.section.cheminee");
    assert_eq!(section_key(FINISH), "skyway.section.vol");
}

#[test]
fn each_module_keeps_the_map_its_runs_were_recorded_on() {
    for (section, name, module) in all_modules() {
        let variant = name.rsplit('-').next().unwrap().parse::<usize>().unwrap();
        assert_eq!(
            fingerprint(&module.map.to_ron()),
            REFERENCES[section][variant].map,
            "{name} changed since its reference runs: record them again \
             (games/skyway/runs/{name}.ron, then UPDATE_RUNS=1 on server/tests/skyway_runs.rs)"
        );
        // purple pays: the expert line is faster, by a second at least in the Cheminée
        let run = REFERENCES[section][variant];
        assert!(run.expert < run.normal, "{name}: {run:?}");
        if section == 1 {
            assert!(
                run.normal - run.expert >= 1000 / RUN_TICK_MS as u32,
                "{name}: {run:?}"
            );
        }
    }
}

#[test]
fn the_medals_of_every_course_come_from_its_runs() {
    // 3 blocks to the first module, 3.8 at each checkpoint, at 6.5 blocks/s
    assert_eq!(transition_inputs(), 29 + 3 * 37);
    for layout in 0..LAYOUTS {
        let course = Course::of_layout(layout);
        let [normal, best] = reference_ms(&course.variants);
        let times = course.medals.0;
        assert!(best <= normal, "{layout}");
        assert!(times.windows(2).all(|t| t[0] < t[1]), "{layout}: {times:?}");
        assert!(times.iter().all(|t| t % 500 == 0), "{layout}: {times:?}");
        assert!(
            times[0] >= best && times[0] < best + 500,
            "{layout}: {times:?}"
        );
        assert!(
            times[2] > normal,
            "silver is for the normal lines: {times:?}"
        );
        assert!((30_000..60_000).contains(&times[0]), "{layout}: {times:?}");
        assert!(2 * times[3] < TIME_LIMIT_SECS * 1000, "{layout}: {times:?}");
        assert_eq!(course.medals, medals(&course.variants));
    }
    let first = Course::default();
    let [normal, best] = reference_ms(&first.variants);
    let inputs = |line: fn(&Reference) -> u32| -> u32 {
        (0..SECTIONS).map(|s| line(&REFERENCES[s][0])).sum::<u32>() + transition_inputs()
    };
    assert_eq!(normal, u64::from(inputs(|r| r.normal)) * RUN_TICK_MS);
    assert!(best <= u64::from(inputs(|r| r.expert)) * RUN_TICK_MS);
}

#[test]
fn the_advanced_route_leads_from_its_start_to_the_finish_in_its_own_lane() {
    let course = Course::advanced();
    let stages = advanced::STAGES.len();
    assert_eq!(course.route, Route::Advanced);
    assert_eq!(course.finish(), stages);
    assert_eq!(course.modules.len(), stages);
    assert_eq!(course.ghost_course(), "skyway-advanced");
    assert_eq!(course.checkpoint(0).centre, ADVANCED_START);
    assert_eq!(
        Course::of(Route::Advanced, 7).ghost_course(),
        "skyway-advanced"
    );
    assert_eq!(Course::of(Route::Classic, 7).layout(), 7);
    for (section, module) in course.modules.iter().enumerate() {
        let before = course.checkpoint(section);
        let after = course.checkpoint(section + 1);
        assert_eq!(module.corner[0], before.centre[0] + before.half + 1);
        assert_eq!(
            module.at("start"),
            Some([module.corner[0], before.centre[1] + 1, before.centre[2]])
        );
        assert!(module.contains(after.centre), "{section}");
        for other in &course.modules[section + 1..] {
            assert!(other.corner[0] >= module.corner[0] + module.size[0]);
        }
        assert_eq!(module.name, advanced::module_name(section));
        // in a band of its own, apart from every classic course's
        let north = module.corner[2] + module.size[2];
        assert!(north < START[2] - MID, "{section}: {north}");
        assert!(
            module.corner[1] > 0,
            "{section}: over the bottom of the world"
        );
    }
    assert_eq!(course.checkpoint(stages).half, 2, "the finish");
    for index in 0..=stages {
        let feet = course.respawn(index);
        assert_eq!(course.checkpoint_at(feet), Some(index), "{index}");
        assert!(!course.fallen(feet, index));
        let module = &course.modules[index.min(stages - 1)];
        for at in module.marks.values() {
            assert!(at[1] as f32 > course.fall_y(index), "{at:?}");
        }
    }
    for module in &course.modules {
        for (name, at) in &module.marks {
            if name == "checkpoint" || name == "start" {
                continue;
            }
            let feet = [at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5];
            assert_eq!(course.checkpoint_at(feet), None, "{name}");
        }
    }
    // its start, laid by the worldgen as the classic one's
    for at in course.start_positions(16) {
        assert_eq!(course.checkpoint_at(at), Some(0), "{at:?}");
        let [x, y, z] = at;
        assert_eq!(
            cell_at(x.floor() as i32, y as i32 - 1, z.floor() as i32),
            Some(GOLD)
        );
    }
    assert_eq!(start_regions().len(), 2);
    assert_eq!(Route::of("advanced"), Route::Advanced);
    assert_eq!(Route::of("classic"), Route::Classic);
    assert_eq!(Route::of(""), Route::Classic);
}

#[test]
fn each_stage_lends_its_gear_and_its_run_names_it() {
    let course = Course::advanced();
    for (stage, name, _) in advanced_modules() {
        let it = advanced::STAGES[stage];
        assert_eq!(course.loadout(stage), it.loadout, "{name}");
        assert!(it.loadout.len() <= 6, "{name}");
        for piece in it.needs {
            assert!(it.loadout.contains(piece), "{name}: {piece}");
        }
        assert!(!it.needs.is_empty(), "{name}: a stage asks for its gear");
        assert_eq!(course.gear_key(stage), it.gear);
        assert_eq!(
            course.section_key(stage),
            format!("skyway.section.adv.{}", it.name)
        );
        // its reference run is run with that loadout, and without each piece it needs
        let path = maps_dir().join(format!("../runs/{name}.ron"));
        let run = std::fs::read_to_string(&path).unwrap_or_default();
        let list = |pieces: &[&str]| {
            let quoted: Vec<String> = pieces.iter().map(|p| format!("\"{p}\"")).collect();
            format!("[{}]", quoted.join(", "))
        };
        let kit = format!("kit: {},", list(it.loadout));
        let needs = format!("needs: {},", list(it.needs));
        assert!(run.contains(&kit), "{name}: its run has no `{kit}`");
        assert!(run.contains(&needs), "{name}: its run has no `{needs}`");
    }
    // kept to the finish
    let last = advanced::STAGES.len() - 1;
    assert_eq!(
        course.loadout(course.finish()),
        advanced::STAGES[last].loadout
    );
    let gear = course.gear();
    for stage in advanced::STAGES {
        for piece in stage.loadout {
            assert!(gear.contains(piece));
        }
    }
    assert_eq!(Course::default().gear(), {
        let mut all = loadout(FINISH);
        all.push("knee_pads");
        all.sort_unstable();
        all
    });
}

#[test]
fn the_advanced_route_keeps_the_maps_its_runs_were_recorded_on_and_its_medals_come_from_them() {
    assert_eq!(ADVANCED_REFERENCES.len(), advanced::STAGES.len());
    for (stage, name, module) in advanced_modules() {
        let run = ADVANCED_REFERENCES[stage];
        assert_eq!(
            fingerprint(&module.map.to_ron()),
            run.map,
            "{name} changed since its reference run: record it again \
             (games/skyway/runs/{name}.ron, then UPDATE_RUNS=1 on server/tests/skyway_runs.rs)"
        );
        if module.map.palette.contains(&EXPERT_BLOCK) {
            assert!(run.expert < run.normal, "{name}: purple pays: {run:?}");
        } else {
            assert_eq!(run.expert, run.normal, "{name}: {run:?}");
        }
    }
    let course = Course::advanced();
    let [normal, best] = advanced::reference_ms();
    let times = course.medals.0;
    assert!(best <= normal);
    assert!(times.windows(2).all(|t| t[0] < t[1]), "{times:?}");
    assert!(times.iter().all(|t| t % 500 == 0), "{times:?}");
    assert!(times[0] >= best && times[0] < best + 500, "{times:?}");
    assert!(times[2] > normal, "{times:?}");
    assert!(
        2 * times[3] < ADVANCED_TIME_LIMIT_SECS * 1000,
        "{times:?}: the time limit"
    );
    assert_eq!(Route::Advanced.time_limit_secs(), ADVANCED_TIME_LIMIT_SECS);
}
