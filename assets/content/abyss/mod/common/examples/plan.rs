//! The key points of the abyss of a real world, printed, to place the cameras of `places.txt`
//! and the points the server's tests look at: its rivers' curtains and the basins under them,
//! the Vire's start and its floor at y 43, the Belvédère's tip, the south lip, le Doigt and the
//! other needles, the wyverns' nests, the arch, the bracket staircases, the leaning trees, the
//! swifts' colonies, the Veil Serpent's ring, the Green Deep's basins, terraces, islands and
//! root bridges, the cradles under the galleries' mouths with their chambers, the Lagoon's
//! trees and water, and which columns near the centre are open from the sky to the plunge pool.
//! The engine's ground comes from a file the server's ignored test
//! `the_ground_around_the_abyss` writes:
//!
//! ```text
//! just build-mods abyss
//! ABYSS_SEED=42 ABYSS_GROUND=/tmp/ground cargo test -p server --test it -- --ignored abyss_pack::the_ground_around_the_abyss
//! CARGO_TARGET_DIR=target/mods/abyss cargo run --manifest-path assets/content/abyss/mod/Cargo.toml -p common --target x86_64-unknown-linux-gnu --release --example plan -- /tmp/ground
//! ```
//!
//! The file is little-endian `i32`s: the seed, the centre's x and z, `half`, then the ground of
//! the `(2 half + 1)²` columns around the centre, x major. Positions are printed from the
//! centre, as `places.txt` writes them, angles in degrees from +x toward +z.

use std::f32::consts::{FRAC_PI_2, TAU};

use common::{
    arch, basins, column, cradles, floor_ground, floor_trees, galleries, needles, nests, outline,
    rivers, staircases, vire, vire_floor, wall_radius, Cell, Material, Shape, DOIGT_TOP, WATER_TOP,
};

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
            .filter(|&(x, z)| cell(x, 0, z) == Cell::Put(Material::Falls))
            .count();
        println!(
            "river {i}: angle {:.1}, width {:.1}, length {:.0}, level {}, curtain {:.1} at ({x}, {z}), {at_0} cells of its fall near it at y 0",
            river.angle.to_degrees(),
            river.width,
            river.length,
            river.level,
            river.curtain,
        );
    }

    // the basins under each curtain: its stair, and where the curtain falls into its first pool
    for (i, river) in rivers(&shape).iter().enumerate() {
        let stair: Vec<_> = basins(&shape).iter().filter(|b| b.river == i).collect();
        let tiers: Vec<(usize, i32)> = stair
            .iter()
            .filter(|b| b.side == 0)
            .map(|b| (b.tier, b.top))
            .collect();
        let sides = stair.len() - tiers.len();
        let top = tiers.first().map_or(WATER_TOP, |t| t.1);
        // the column of the curtain's fall nearest its ray, a block thick inside its radius
        let (x, z) = point(river.angle, river.curtain - 1.0);
        let mut near: Vec<(i32, i32)> = (-3..=3)
            .flat_map(|dx| (-3..=3).map(move |dz| (x + dx, z + dz)))
            .collect();
        near.sort_by_key(|&(a, b)| ((a - x).pow(2) + (b - z).pow(2), a, b));
        let (x, z) = near
            .into_iter()
            .find(|&(x, z)| cell(x, top + 3, z) == Cell::Put(Material::Falls))
            .unwrap_or((x, z));
        let lowest = (top - 30..=top)
            .rev()
            .take_while(|&y| cell(x, y, z) == Cell::Put(Material::Water))
            .last();
        // the first tier's sheet, 4 under its water's top, nearest the curtain's point
        let mut near: Vec<(i32, i32)> = (-40..=40)
            .flat_map(|dx| (-40..=40).map(move |dz| (x + dx, z + dz)))
            .collect();
        near.sort_by_key(|&(a, b)| ((a - x).pow(2) + (b - z).pow(2), a, b));
        let sheet = near
            .into_iter()
            .find(|&(x, z)| cell(x, top - 4, z) == Cell::Put(Material::Falls));
        println!(
            "basins of river {i}: tiers (tier, top) {tiers:?}, {sides} side basins; the curtain \
             falls at ({x}, {z}): {:?} at {}, water from {top} down to {lowest:?}, {:?} under it; \
             its first tier's sheet at {sheet:?}, y {}",
            cell(x, top + 3, z),
            top + 3,
            lowest.map(|y| cell(x, y - 1, z)),
            top - 4,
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

    let ring = common::life::serpents::ring(&shape);
    let way = common::life::serpents::way(&shape);
    println!(
        "serpent ring: radius {:.0} (room {:.1}), swum {} the angle",
        ring.radius,
        ring.room,
        if way > 0.0 { "with" } else { "against" }
    );

    // the Green Deep: the basins of the stairs, the terraces on the needles and the islands,
    // the root bridges between the needles
    for b in basins(&shape) {
        let (x, z) = point(b.angle, b.radius);
        println!(
            "basin: river {}, tier {}, side {}, {:.1} deg, centre ({x}, {}, {z}), {:.0} along and \
             {:.0} out, {:.0} deep{}",
            b.river,
            b.tier,
            b.side,
            b.angle.to_degrees().rem_euclid(360.0),
            b.top,
            b.along,
            b.out,
            b.depth,
            if b.tree { ", a tree" } else { "" },
        );
    }
    for t in common::terraces(&shape) {
        println!(
            "terrace of {} {}: y {}, axis ({:.0}, {:.0}), facing {:.0} deg over {:.0} deg, {:.1} \
             out of the skin",
            if t.island { "island" } else { "needle" },
            t.of,
            t.y,
            t.x - cx as f32,
            t.z - cz as f32,
            (t.from + t.span / 2.0).to_degrees().rem_euclid(360.0),
            t.span.to_degrees(),
            t.reach,
        );
    }
    for n in common::islands(&shape) {
        println!(
            "island: ({:.0}, {:.0}), r {:.0}, top {}, base {:.1}",
            n.x - cx as f32,
            n.z - cz as f32,
            (n.x - cx as f32).hypot(n.z - cz as f32),
            n.top,
            n.base,
        );
    }
    for (i, b) in common::root_bridges(&shape).iter().enumerate() {
        let [[ax, ay, az], [bx, by, bz]] = b.ends;
        println!(
            "root bridge {i}: needles {:?}, from ({:.0}, {ay:.0}, {:.0}) to ({:.0}, {by:.0}, \
             {:.0}), span {:.0}, sag {:.1}, cradle {:?}",
            b.needles,
            ax - cx as f32,
            az - cz as f32,
            bx - cx as f32,
            bz - cz as f32,
            b.span,
            b.sag,
            b.cradle
                .map(|c| format!("({:.0}, {}, {:.0})", c.x - cx as f32, c.y, c.z - cz as f32)),
        );
    }

    // each cradle on the wall, where a ledge of the old Hanging Woods stood, the mouth of its
    // gallery over it and its chamber
    let galleries = galleries(&shape);
    for (c, g) in cradles(&shape).iter().zip(&galleries) {
        let ([mx, my, mz], [ex, ey, ez]) = (g.mouth, g.end);
        println!(
            "cradle {}: {:.1} deg, top {} at ({}, {}) on the wall, {:.1} along and {:.1} out, \
             {}, gallery from ({}, {my}, {}) to the chamber ({}, {ey}, {})",
            c.gallery,
            c.angle.to_degrees().rem_euclid(360.0),
            c.y,
            c.x - cx,
            c.z - cz,
            c.along,
            c.out,
            if c.tree { "an oak" } else { "glowcaps" },
            mx - cx,
            mz - cz,
            ex - cx,
            ez - cz,
        );
    }

    // the Lagoon: its trees, and how much of the floor inside the wall is water
    let trees = floor_trees(&shape);
    let (mut wet, mut floor) = (0, 0);
    for x in -300..=300 {
        for z in -300..=300 {
            let angle = (z as f32).atan2(x as f32);
            if ((x * x + z * z) as f32).sqrt() < wall_radius(&shape, -245, angle) {
                floor += 1;
                wet += usize::from(floor_ground(&shape, cx + x, cz + z) <= WATER_TOP);
            }
        }
    }
    println!(
        "lagoon: {} trees, water on {:.0} % of the floor",
        trees.len(),
        100.0 * wet as f32 / floor as f32
    );
    for t in trees.iter().take(8) {
        println!(
            "floor tree: {:?} at ({}, {}, {}), trunk {}, crown {:.1}",
            t.kind,
            t.x - cx,
            t.base,
            t.z - cz,
            t.trunk,
            t.crown
        );
    }

    // the columns near the centre open from the sky to the plunge pool
    let open = |x: i32, z: i32| {
        [200, 60, 0, -64, -128, -251]
            .iter()
            .all(|&y| cell(x, y, z) == Cell::Air)
            && cell(x, -253, z) == Cell::Put(Material::Water)
            && cell(x, -256, z) == Cell::Put(Material::Grass)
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
    // the Lagoon at y -254, along the four directions: its first water out from the centre
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let first = (0..340).find(|&r| cell(dx * r, -254, dz * r) == Cell::Put(Material::Water));
        println!(
            "lagoon toward ({dx}, {dz}): first water at r {first:?}, at r 300 {:?}",
            cell(dx * 300, -254, dz * 300)
        );
    }
}
