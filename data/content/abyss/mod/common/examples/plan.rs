//! The key points of the abyss of a real world, printed, to place the cameras of `places.txt`
//! and the points the server's tests look at: its rivers' curtains, the Vire's start and its
//! floor at y 43, the Belvédère's tip, the south lip, le Doigt and the other needles, the
//! wyverns' nests, the arch, the bracket staircases, the leaning trees, the swifts' colonies, the ledges of the Hanging Woods with their bridges and their galleries' mouths, and which
//! columns near the centre are open from the sky to the lake. The engine's ground comes from a
//! file the server's ignored test `the_ground_around_the_abyss` writes:
//!
//! ```text
//! just build-mods abyss
//! ABYSS_SEED=42 ABYSS_GROUND=/tmp/ground cargo test -p server --test abyss_pack -- --ignored the_ground_around_the_abyss
//! CARGO_TARGET_DIR=target/mods/abyss cargo run --manifest-path data/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release --example plan -- /tmp/ground
//! ```
//!
//! The file is little-endian `i32`s: the seed, the centre's x and z, `half`, then the ground of
//! the `(2 half + 1)²` columns around the centre, x major. Positions are printed from the
//! centre, as `places.txt` writes them, angles in degrees from +x toward +z.

use std::f32::consts::{FRAC_PI_2, TAU};

use common::{
    arch, column, galleries, ledges, needles, nests, outline, rivers, staircases, vire, vire_floor,
    wall_radius, Cell, Material, Shape, DOIGT_TOP,
};

/// How far into the wall a gallery's mouth is looked for, beside its ledge's ray.
const WALL_SEARCH: i32 = 12;

fn main() {
    let path = std::env::args().nth(1).expect("the ground file");
    let bytes = std::fs::read(&path).expect("read the ground file");
    let words: Vec<i32> = bytes
        .chunks_exact(4)
        .map(|w| i32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    let (seed, cx, cz, half) = (words[0], words[1], words[2], words[3]);
    let side = 2 * half + 1;
    let heights = &words[4..];
    assert_eq!(heights.len(), (side * side) as usize, "the ground's size");
    let ground = |x: i32, z: i32| {
        let (i, j) = (x - cx + half, z - cz + half);
        assert!(
            (0..side).contains(&i) && (0..side).contains(&j),
            "({x}, {z}) is out of the ground's file"
        );
        heights[(i * side + j) as usize]
    };
    // the phases and the turn are of the seed alone; the centre is the one `/locate` found
    let mut site = common::site(seed as u64, |_, _| 70, 62, &[]);
    (site.x, site.z) = (cx, cz);
    let shape = Shape::new(site, &ground);
    println!("seed {seed}, centre {cx} {cz}, {site:?}");
    let cell = |dx: i32, y: i32, dz: i32| {
        column(&shape, cx + dx, cz + dz, ground(cx + dx, cz + dz)).cell(y)
    };
    let point = |angle: f32, r: f32| {
        (
            (r * angle.cos()).round() as i32,
            (r * angle.sin()).round() as i32,
        )
    };

    for (i, river) in rivers(&shape).iter().enumerate() {
        let (x, z) = point(river.angle, river.curtain);
        let at_0 = (-6..=6)
            .flat_map(|d| [(x + d, z), (x, z + d)])
            .filter(|&(x, z)| cell(x, 0, z) == Cell::Put(Material::Cascade))
            .count();
        println!(
            "river {i}: angle {:.1}, width {:.1}, length {:.0}, level {}, curtain {:.1} at ({x}, {z}), {at_0} cascade cells near it at y 0",
            river.angle.to_degrees(),
            river.width,
            river.length,
            river.level,
            river.curtain,
        );
    }

    let v = vire(&shape);
    println!(
        "vire: start {:.2} ({:.1} deg), top {}",
        v.start,
        v.start.to_degrees(),
        v.top
    );
    // the first floor, and the floor at y 43: the hewn stone at the row, along the ray
    for floor in [v.top, 43] {
        let Some(angle) = (0..4000)
            .map(|k| v.start + (k as f32 + 0.5) / 400.0)
            .find(|&a| vire_floor(&shape, a) == Some(floor))
        else {
            println!("vire: no floor at y {floor}");
            continue;
        };
        let stones: Vec<(i32, i32)> = (150..300)
            .map(|r| point(angle, r as f32))
            .filter(|&(x, z)| cell(x, floor, z) == Cell::Put(Material::HewnStone))
            .collect();
        println!(
            "vire: floor {floor} at {:.1} deg, hewn stone at {stones:?}",
            angle.to_degrees()
        );
    }

    // the Belvédère: the angle where the lip stands farthest in from the outline
    let belvedere = (0..3600)
        .map(|k| k as f32 * TAU / 3600.0)
        .max_by(|&a, &b| {
            let jut = |a: f32| outline(&shape, a) - wall_radius(&shape, 70, a);
            jut(a).total_cmp(&jut(b))
        })
        .unwrap();
    for (name, angle) in [("belvedere", belvedere), ("south lip", FRAC_PI_2)] {
        // the innermost column along the ray whose ground block is there
        let tip = (40..340)
            .map(|r| point(angle, r as f32))
            .find(|&(x, z)| {
                let g = ground(cx + x, cz + z);
                !matches!(cell(x, g, z), Cell::Air)
            })
            .unwrap();
        println!(
            "{name}: {:.1} deg, outline {:.1}, wall at 70 {:.1}, tip {tip:?}, ground {}",
            angle.to_degrees(),
            outline(&shape, angle),
            wall_radius(&shape, 70, angle),
            ground(cx + tip.0, cz + tip.1)
        );
    }

    for n in needles(&shape) {
        let name = if n.top == DOIGT_TOP {
            "doigt"
        } else {
            "needle"
        };
        println!(
            "{name}: ({:.0}, {:.0}), r {:.0}, top {}, base {:.1}, lean {:?}, pool {}, {:?}",
            n.x - cx as f32,
            n.z - cz as f32,
            (n.x - cx as f32).hypot(n.z - cz as f32),
            n.top,
            n.base,
            n.lean,
            n.pool,
            n.tree
        );
    }
    for n in nests(&shape) {
        println!(
            "nest: floor ({}, {}, {}), matriarch {}",
            n.x - cx,
            n.y,
            n.z - cz,
            n.matriarch
        );
    }
    if let Some(a) = arch(&shape) {
        println!(
            "arch: from ({:.0}, {:.0}) to ({:.0}, {:.0}), deck {}, gap {:?}",
            a.from[0] - cx as f32,
            a.from[1] - cz as f32,
            a.to[0] - cx as f32,
            a.to[1] - cz as f32,
            a.deck,
            a.gap
        );
    }

    for (i, s) in staircases(&shape).iter().enumerate() {
        let (first, last) = (s.shelves[0], s.shelves[s.shelves.len() - 1]);
        println!(
            "staircase {i}: {:.1} deg, {} shelves, the first at ({:.0}, {}, {:.0}), the last at \
             ({:.0}, {}, {:.0})",
            s.angle.to_degrees().rem_euclid(360.0),
            s.shelves.len(),
            first.x - cx as f32,
            first.y,
            first.z - cz as f32,
            last.x - cx as f32,
            last.y,
            last.z - cz as f32,
        );
    }

    for (i, t) in common::leaning_trees(&shape).iter().enumerate() {
        let [x, y, z] = t.root;
        println!(
            "leaning tree {i}: {:.1} deg, root ({}, {y}, {}), tip ({:.0}, {:.0}, {:.0})",
            t.angle.to_degrees().rem_euclid(360.0),
            x - cx,
            z - cz,
            t.tip[0] - cx as f32,
            t.tip[1],
            t.tip[2] - cz as f32,
        );
    }

    for (i, [x, y, z]) in common::life::swifts::colonies(&shape).iter().enumerate() {
        println!(
            "swift colony {i}: ({:.0}, {y:.0}, {:.0})",
            x - cx as f32,
            z - cz as f32
        );
    }

    // the Hanging Woods: each ledge's tip on its ray, the root bridge of its level halfway to
    // the next ledge around (the first root along that ray under the ledge's top), and the
    // mouth of its gallery
    for (i, l) in ledges(&shape).iter().enumerate() {
        let wall = wall_radius(&shape, l.top, l.angle);
        let tip = point(l.angle, wall - l.reach as f32);
        let half = l.angle + 60f32.to_radians();
        let bridge = (40..300).map(|r| point(half, r as f32)).find_map(|(x, z)| {
            (l.top - 12..=l.top)
                .find(|&y| cell(x, y, z) == Cell::Put(Material::Root))
                .map(|y| (x, y, z))
        });
        // the air nearest the wall, 2 over the ledge's top, within 0.06 rad of its ray and 3
        // to `WALL_SEARCH` blocks into the rock: the gallery behind it
        let mouth = (-60..=60)
            .flat_map(|k| {
                let a = l.angle + k as f32 / 1000.0;
                let wall = wall_radius(&shape, l.top + 2, a);
                (3..WALL_SEARCH).map(move |d| (d, a, wall + d as f32))
            })
            .filter(|&(_, a, r)| {
                let (x, z) = point(a, r);
                cell(x, l.top + 2, z) == Cell::Air
            })
            .min_by_key(|&(d, ..)| d)
            .map(|(_, a, r)| {
                let (x, z) = point(a, r);
                (x, l.top + 2, z)
            });
        println!(
            "ledge {i}: level {}, top {}, {:.1} deg, wall {wall:.1}, reach {}, half width {}, tip \
             {tip:?}, bridge at {:.1} deg {bridge:?}, gallery mouth {mouth:?}",
            l.level,
            l.top,
            l.angle.to_degrees().rem_euclid(360.0),
            l.reach,
            l.half_width,
            half.to_degrees().rem_euclid(360.0),
        );
    }
    for g in galleries(&shape) {
        println!(
            "gallery of ledge {}: chamber ({}, {}, {})",
            g.ledge,
            g.end[0] - cx,
            g.end[1],
            g.end[2] - cz
        );
    }

    // the columns near the centre open from the sky to the lake on rootstone
    let open = |x: i32, z: i32| {
        [200, 60, 0, -64, -128, -251]
            .iter()
            .all(|&y| cell(x, y, z) == Cell::Air)
            && cell(x, -253, z) == Cell::Put(Material::Water)
            && cell(x, -256, z) == Cell::Put(Material::Rootstone)
    };
    println!(
        "centre column: open {}, at 200 60 0 -64 -128 -251 -253 -256: {:?}",
        open(0, 0),
        [200, 60, 0, -64, -128, -251, -253, -256].map(|y| cell(0, y, 0))
    );
    let near: Vec<(i32, i32)> = (-40..=40)
        .step_by(8)
        .flat_map(|x| (-40..=40).step_by(8).map(move |z| (x, z)))
        .filter(|&(x, z)| open(x, z))
        .collect();
    println!("open columns near the centre: {near:?}");
    // the lake at y -254, along the four directions: its first water out from the centre
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let first = (0..340).find(|&r| cell(dx * r, -254, dz * r) == Cell::Put(Material::Water));
        println!(
            "lake toward ({dx}, {dz}): first water at r {first:?}, at r 300 {:?}",
            cell(dx * 300, -254, dz * 300)
        );
    }
}
