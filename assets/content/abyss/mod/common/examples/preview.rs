//! Pictures of the abyss, drawn natively to look at its shape without the game, one pixel per
//! block: top-down slices, vertical sections through the centre and through le Doigt (the great
//! needle) toward the centre, its top close up, the wall unrolled (the
//! angle across, at a block a pixel at the outline, y down), each river from above and in a
//! section along the ray it falls from; the traces: the lip from above with its Bornes and each
//! Borne close up, the arch in a section along it through le Doigt and from above, and sections
//! across the Vire down its length; a bracket staircase seen from the void; le Doigt's top from
//! above, its nest and the lantern fruits under its giant's crown; sections of leaning trees;
//! the Lagoon on the floor from above (as seen from under the Veil) and in sections, and each
//! cradle under a gallery's mouth close up; the needles' gardens under the Veil: a needle with
//! terraces and an island, each in a section through its axis beside an elevation, and the
//! shaft sliced at y -150 and -200; each river's stair of basins seen from the void, from above
//! and in a section across a tier; the roots: each root bridge seen from the side (along its
//! chord) and from above, the needle with the most wrapping roots in an elevation and unrolled,
//! and each aerial root seen from the void; written as PNG files to `$ABYSS_PREVIEW` (default
//! `target/mods/abyss/preview/`). It asserts nothing.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use common::{
    arch, basins, bornes, column, cradles, islands, leaning_trees, needles, outline, rivers,
    root_bridges, roots, staircases, terraces, vire, vire_floor, wall_radius, Cell, Material,
    RootKind, Shape, Site, Stone, DOIGT_TOP, FLOOR_Y, VEIL_BOTTOM, VEIL_TOP, WATER_TOP,
};

/// The engine's ground, flat, under which `Keep` and `Dam` are rock.
const GROUND: i32 = 76;
const SITE: Site = Site {
    x: 0,
    z: 0,
    phases: [1.0, 2.0],
    turn: 0.3,
};
/// Le Doigt's top, the lip, the wall above the Veil, its top and bottom, the four levels of
/// cradles of the Hanging Woods under it, over the Lagoon's grass, and in its water.
const SLICES: [i32; 13] = [
    100, 78, 60, 30, 0, -30, -60, -105, -145, -185, -225, -250, -254,
];
/// Through the centre, in degrees from +x.
const SECTIONS: [f32; 5] = [0.0, 36.0, 72.0, 108.0, 144.0];
const WIDTH: usize = 680;
const TOP: i32 = 125;
const BOTTOM: i32 = -259;
/// The wall unrolled: pixels across (a block a pixel at radius 200), and how far in and out of
/// the outline its face is looked for.
const UNROLLED: usize = 1257;
const FACE_IN: f32 = 50.0;
const FACE_OUT: f32 = 40.0;

fn colour(cell: Cell, y: i32) -> [u8; 3] {
    match cell {
        Cell::Put(m) => material(m),
        Cell::Air => [235, 240, 248],
        // over the engine's ground there is only its air, which a face leaves alone
        _ if y > GROUND => [170, 205, 240],
        Cell::Keep => [96, 92, 88],
        Cell::Dam | Cell::Pruned => [150, 105, 85],
        Cell::Face(m) | Cell::Fill(m) => material(m),
    }
}

fn material(material: Material) -> [u8; 3] {
    match material {
        Material::Limestone => [214, 206, 180],
        Material::Stone(stone) => match stone {
            Stone::Limestone => [222, 214, 186],
            Stone::WhiteTerracotta => [206, 178, 160],
            Stone::LightGrayTerracotta => [140, 112, 102],
            Stone::OrangeTerracotta => [162, 84, 38],
            Stone::BrownTerracotta => [78, 52, 36],
            Stone::Slate => [62, 64, 72],
        },
        Material::Moss => [90, 120, 46],
        Material::Grass => [92, 160, 64],
        Material::Dirt => [134, 96, 67],
        Material::OakLeaves => [50, 130, 40],
        Material::Rootstone => [110, 72, 48],
        Material::Root => [150, 100, 60],
        Material::Leaves => [40, 110, 50],
        Material::Liana => [20, 200, 120],
        Material::HangingRoots => [170, 140, 100],
        Material::Amber => [240, 170, 40],
        Material::Water => [50, 90, 210],
        Material::Falls => [150, 200, 255],
        Material::OakLog => [100, 75, 45],
        Material::JungleLog => [70, 50, 25],
        Material::JungleLeaves => [20, 90, 30],
        Material::HewnStone => [196, 188, 168],
        Material::PolishedBasalt => [72, 72, 82],
        Material::Basalt => [52, 50, 58],
        Material::Lantern => [255, 214, 90],
        Material::Glyph => [255, 150, 20],
        Material::Chain => [30, 30, 36],
        Material::Bracket => [200, 120, 60],
        Material::CliffBeard => [140, 160, 120],
        Material::Plume => [250, 250, 240],
        Material::LeaningLog => [196, 196, 186],
        Material::LeaningLeaves => [150, 180, 140],
        Material::LanternFruit => [255, 240, 120],
        Material::Nest => [180, 150, 70],
        Material::WyvernEgg => [255, 60, 200],
        Material::Travertine => [226, 218, 196],
        Material::Glowcap => [95, 224, 214],
        Material::Reed => [120, 150, 70],
        Material::TallGrass | Material::Fern => [70, 130, 60],
        Material::Blossom => [236, 170, 196],
        Material::Gloomrock => [44, 48, 58],
        Material::CrystalTeal | Material::ClusterTeal => [60, 230, 220],
        Material::CrystalAmber | Material::ClusterAmber => [255, 170, 50],
        Material::CrystalViolet | Material::ClusterViolet => [170, 100, 255],
        Material::GravityCrystal(_) => [255, 255, 255],
        Material::UmbralLog => [40, 40, 28],
        Material::UmbralLeaves => [22, 70, 38],
        Material::Underturf => [30, 80, 44],
        Material::HangingGrass | Material::HangingFern => [50, 120, 70],
        Material::Glowmoss => [60, 200, 150],
        Material::LakeLight => [200, 255, 245],
        Material::Waymark => [255, 236, 170],
    }
}

fn main() {
    let folder = PathBuf::from(
        std::env::var("ABYSS_PREVIEW").unwrap_or_else(|_| "target/mods/abyss/preview/".into()),
    );
    std::fs::create_dir_all(&folder).expect("create the preview folder");
    let shape = Shape::new(SITE, &|_, _| GROUND);
    let half = WIDTH as i32 / 2;
    // the slices, each column worked out once for all of them; north (-z) at the top
    let mut slices = vec![Vec::with_capacity(WIDTH * WIDTH * 3); SLICES.len()];
    for z in -half..half {
        for x in -half..half {
            let column = column(&shape, SITE.x + x, SITE.z + z, GROUND);
            for (pixels, &y) in slices.iter_mut().zip(&SLICES) {
                pixels.extend(colour(column.cell(y), y));
            }
        }
    }
    for (pixels, y) in slices.iter().zip(SLICES) {
        write(
            &folder.join(format!("slice_y{y}.png")),
            WIDTH,
            WIDTH,
            pixels,
        );
    }
    let height = (TOP - BOTTOM + 1) as usize;
    for degrees in SECTIONS {
        let angle = degrees.to_radians();
        let columns: Vec<_> = (-half..half)
            .map(|t| {
                let (x, z) = (
                    (t as f32 * angle.cos()).round() as i32,
                    (t as f32 * angle.sin()).round() as i32,
                );
                column(&shape, SITE.x + x, SITE.z + z, GROUND)
            })
            .collect();
        let mut pixels = Vec::with_capacity(WIDTH * height * 3);
        for y in (BOTTOM..=TOP).rev() {
            for column in &columns {
                pixels.extend(colour(column.cell(y), y));
            }
        }
        write(
            &folder.join(format!("section_{degrees}.png")),
            WIDTH,
            height,
            &pixels,
        );
    }
    doigt(&shape, &folder);
    for (i, river) in rivers(&shape).iter().enumerate() {
        river_plan(&shape, river, &folder.join(format!("river_{i}_plan.png")));
        river_section(
            &shape,
            river,
            &folder.join(format!("river_{i}_section.png")),
        );
    }
    unrolled(&shape, &folder.join("wall_unrolled.png"));
    lip_plan(&shape, &folder.join("traces_lip_plan.png"));
    bornes_close(&shape, &folder.join("traces_bornes.png"));
    arch_views(&shape, &folder);
    vire_sections(&shape, &folder.join("traces_vire_sections.png"));
    staircase_view(&shape, &folder.join("brackets_staircase.png"));
    doigt_top(&shape, &folder.join("doigt_top_plan.png"));
    leaning_sections(&shape, &folder.join("leaning_sections.png"));
    lagoon_views(&shape, &folder);
    cradle_views(&shape, &folder.join("cradles.png"));
    garden_views(&shape, &folder);
    basin_views(&shape, &folder);
    root_views(&shape, &folder);
    println!("preview: written to {}", folder.display());
}

/// Le Doigt: a vertical section through its axis toward the centre of the shaft (its pool's
/// notch and cascade, on the right), each row through the axis at its height as the needle
/// leans, and its top close up, 4 pixels a block.
fn doigt(shape: &Shape, folder: &Path) {
    let n = needles(shape)
        .iter()
        .find(|n| n.top == DOIGT_TOP)
        .expect("le Doigt");
    let (dx, dz) = (SITE.x as f32 - n.x, SITE.z as f32 - n.z);
    let d = dx.hypot(dz);
    let (ux, uz) = (dx / d, dz / d);
    let at = |t: f32, y: i32| {
        let h = (n.top - y).max(0) as f32 / 100.0;
        let (ax, az) = (n.x + n.lean[0] * h, n.z + n.lean[1] * h);
        let (x, z) = ((ax + t * ux).round() as i32, (az + t * uz).round() as i32);
        column(shape, x, z, GROUND).cell(y)
    };
    let height = (TOP - BOTTOM + 1) as usize;
    let mut pixels = Vec::with_capacity(WIDTH * height * 3);
    for y in (BOTTOM..=TOP).rev() {
        for t in -half_width()..half_width() {
            pixels.extend(colour(at(t as f32, y), y));
        }
    }
    write(&folder.join("section_doigt.png"), WIDTH, height, &pixels);
    // its top, 48 blocks across and 40 high, 4 pixels a block
    const SCALE: usize = 4;
    let (across, rows) = (48, 40);
    let mut pixels = Vec::with_capacity(across as usize * SCALE * rows as usize * SCALE * 3);
    for row in 0..rows {
        let y = n.top + 16 - row;
        let line: Vec<u8> = (0..across)
            .flat_map(|t| colour(at((t - across / 2) as f32, y), y).repeat(SCALE))
            .collect();
        for _ in 0..SCALE {
            pixels.extend(&line);
        }
    }
    write(
        &folder.join("section_doigt_top.png"),
        across as usize * SCALE,
        rows as usize * SCALE,
        &pixels,
    );
}

/// A river from above, 3 pixels a block: in each column, the first cell under the sky that is
/// not air, darker the deeper it is (the lake far down is dark blue), from 30 inside its curtain
/// out past its end; north (-z) at the top.
fn river_plan(shape: &Shape, river: &common::River, path: &Path) {
    const SCALE: usize = 3;
    let (cos, sin) = (river.angle.cos(), river.angle.sin());
    let reach = (river.length + 70.0) as i32;
    let (from, to) = (river.curtain - 30.0, river.curtain + reach as f32);
    // the box of the river's reach around its ray, out as far as its meanders go
    let corners = [from, to].map(|t| (t * cos, t * sin));
    let side = 60.0;
    let (lo_x, hi_x) = (
        corners[0].0.min(corners[1].0) - side,
        corners[0].0.max(corners[1].0) + side,
    );
    let (lo_z, hi_z) = (
        corners[0].1.min(corners[1].1) - side,
        corners[0].1.max(corners[1].1) + side,
    );
    let (w, h) = ((hi_x - lo_x) as usize, (hi_z - lo_z) as usize);
    let mut rows = Vec::with_capacity(w * h * SCALE * SCALE * 3);
    for j in 0..h {
        let z = SITE.z + lo_z as i32 + j as i32;
        let line: Vec<u8> = (0..w)
            .flat_map(|i| {
                let x = SITE.x + lo_x as i32 + i as i32;
                let c = column(shape, x, z, GROUND);
                let rgb = (BOTTOM..=GROUND + 4)
                    .rev()
                    .map(|y| (y, c.cell(y)))
                    .find(|&(y, cell)| match cell {
                        Cell::Air => false,
                        Cell::Keep | Cell::Dam => y <= GROUND,
                        _ => true,
                    })
                    .map_or([0, 0, 0], |(y, cell)| {
                        let light = (1.0 - (GROUND - y) as f32 / 200.0).clamp(0.3, 1.0);
                        colour(cell, y).map(|c| (f32::from(c) * light) as u8)
                    });
                rgb.repeat(SCALE)
            })
            .collect();
        for _ in 0..SCALE {
            rows.extend(&line);
        }
    }
    write(path, w * SCALE, h * SCALE, &rows);
}

/// A river in a section along the ray it falls from, 2 pixels a block: from 30 inside its
/// curtain out 70 blocks, from over the lip down to the lake; the shaft on the left.
fn river_section(shape: &Shape, river: &common::River, path: &Path) {
    const SCALE: usize = 2;
    let (from, across) = (river.curtain - 30.0, 100);
    let columns: Vec<_> = (0..across)
        .map(|t| {
            let t = from + t as f32;
            let (x, z) = (
                SITE.x + (t * river.angle.cos()).round() as i32,
                SITE.z + (t * river.angle.sin()).round() as i32,
            );
            column(shape, x, z, GROUND)
        })
        .collect();
    let (top, bottom) = (GROUND + 12, WATER_TOP - 4);
    let mut pixels = Vec::new();
    for y in (bottom..=top).rev() {
        let line: Vec<u8> = columns
            .iter()
            .flat_map(|c| colour(c.cell(y), y).repeat(SCALE))
            .collect();
        for _ in 0..SCALE {
            pixels.extend(&line);
        }
    }
    write(
        path,
        across * SCALE,
        (top - bottom + 1) as usize * SCALE,
        &pixels,
    );
}

fn half_width() -> i32 {
    WIDTH as i32 / 2
}

/// The wall unrolled, seen from the middle of the shaft: at each angle (from +x, turning to +z)
/// and y, the first cell that is not air going out from 50 in of the outline, darker the
/// farther out it is from the outline + 2; the sky over the ground, black where there is none
/// within 40 out of the outline.
fn unrolled(shape: &Shape, path: &Path) {
    let height = (TOP - BOTTOM + 1) as usize;
    let mut pixels = vec![0u8; UNROLLED * height * 3];
    for i in 0..UNROLLED {
        let angle = i as f32 * TAU / UNROLLED as f32;
        let reference = outline(shape, angle) + 2.0;
        let mut ray: Vec<(f32, common::Column)> = Vec::new();
        let mut t = reference - 2.0 - FACE_IN;
        while t < reference + FACE_OUT {
            let (x, z) = (
                SITE.x + (t * angle.cos()).round() as i32,
                SITE.z + (t * angle.sin()).round() as i32,
            );
            ray.push((t, column(shape, x, z, GROUND)));
            t += 0.5;
        }
        for (row, y) in (BOTTOM..=TOP).rev().enumerate() {
            let rgb = if y > GROUND {
                [170, 205, 240]
            } else {
                ray.iter()
                    .map(|(t, c)| (t, c.cell(y)))
                    .find(|(_, cell)| *cell != Cell::Air)
                    .map_or([0, 0, 0], |(t, cell)| {
                        let light = (1.0 - (t - reference) / 24.0).clamp(0.35, 1.25);
                        colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                    })
            };
            let at = (row * UNROLLED + i) * 3;
            pixels[at..at + 3].copy_from_slice(&rgb);
        }
    }
    write(path, UNROLLED, height, &pixels);
}

/// A cell seen from above: the first under `from` that is not air, darker the deeper it is
/// under `GROUND`, down to `to` (black under it).
fn from_above(c: &common::Column, from: i32, to: i32) -> [u8; 3] {
    (to..=from)
        .rev()
        .map(|y| (y, c.cell(y)))
        .find(|&(y, cell)| match cell {
            Cell::Air => false,
            Cell::Keep | Cell::Dam => y <= GROUND,
            _ => true,
        })
        .map_or([0, 0, 0], |(y, cell)| {
            let light = (1.0 - (GROUND - y) as f32 / 120.0).clamp(0.3, 1.15);
            colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
        })
}

/// Scales an image of `w` by `h` pixels up by `scale`.
fn scaled(rgb: &[u8], w: usize, scale: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgb.len() * scale * scale);
    for row in rgb.chunks(w * 3) {
        let line: Vec<u8> = row.chunks(3).flat_map(|p| p.repeat(scale)).collect();
        for _ in 0..scale {
            out.extend(&line);
        }
    }
    out
}

/// The lip from above, 2 pixels a block, out from 150 to the region's edge: its first 30 blocks
/// under the ground (the shaft black under them), each Borne on it in a yellow ring of radius 8;
/// north (-z) at the top.
fn lip_plan(shape: &Shape, path: &Path) {
    let half = WIDTH as i32 / 2;
    let ringed = |x: i32, z: i32| {
        bornes(shape).iter().any(|b| {
            let (dx, dz) = (x as f32 - b.x as f32 - 0.5, z as f32 - b.z as f32 - 0.5);
            (7.5..8.5).contains(&dx.hypot(dz))
        })
    };
    let mut rgb = Vec::with_capacity(WIDTH * WIDTH * 3);
    for z in -half..half {
        for x in -half..half {
            let (wx, wz) = (SITE.x + x, SITE.z + z);
            let r = ((x * x + z * z) as f32).sqrt();
            rgb.extend(if ringed(wx, wz) {
                [255, 230, 0]
            } else if r < 150.0 {
                [0, 0, 0]
            } else {
                from_above(&column(shape, wx, wz, GROUND), GROUND + 14, GROUND - 30)
            });
        }
    }
    write(path, WIDTH * 2, WIDTH * 2, &scaled(&rgb, WIDTH, 2));
}

/// Each Borne close up, side by side: from above (32 blocks across) over a section through it
/// across its ray (32 across, from 8 under the ground to 19 over it), 6 pixels a block.
fn bornes_close(shape: &Shape, path: &Path) {
    const SCALE: usize = 6;
    const ACROSS: i32 = 32;
    let (rows_plan, rows_side) = (ACROSS, 28);
    let w = ACROSS as usize * bornes(shape).len();
    let mut rgb = vec![0u8; w * (rows_plan + rows_side) as usize * 3];
    for (i, b) in bornes(shape).iter().enumerate() {
        let (cx, cz) = (b.x as f32 + 0.5, b.z as f32 + 0.5);
        let angle = (cz - SITE.z as f32).atan2(cx - SITE.x as f32);
        let (ax, az) = (-angle.sin(), angle.cos());
        let mut put = |row: i32, col: i32, p: [u8; 3]| {
            let at = (row as usize * w + i * ACROSS as usize + col as usize) * 3;
            rgb[at..at + 3].copy_from_slice(&p);
        };
        for row in 0..rows_plan {
            for col in 0..ACROSS {
                let (x, z) = (b.x - ACROSS / 2 + col, b.z - ACROSS / 2 + row);
                put(
                    row,
                    col,
                    from_above(&column(shape, x, z, GROUND), GROUND + 16, GROUND - 30),
                );
            }
        }
        for col in 0..ACROSS {
            let t = (col - ACROSS / 2) as f32;
            let (x, z) = ((cx + t * ax).floor() as i32, (cz + t * az).floor() as i32);
            let c = column(shape, x, z, GROUND);
            for row in 0..rows_side {
                let y = GROUND + 19 - row;
                put(rows_plan + row, col, colour(c.cell(y), y));
            }
        }
    }
    let h = (rows_plan + rows_side) as usize;
    write(path, w * SCALE, h * SCALE, &scaled(&rgb, w, SCALE));
}

/// The arch: two sections along it (from 30 behind its wall end to 40 beyond le Doigt's axis,
/// from y -45 to 112, the wall on the left), through its middle and 1.5 to its left, through
/// chains; and from above; 2 pixels a block.
fn arch_views(shape: &Shape, folder: &Path) {
    let Some(a) = arch(shape) else {
        return;
    };
    let (fx, fz) = (a.from[0], a.from[1]);
    let (dx, dz) = (a.to[0] - fx, a.to[1] - fz);
    let len = dx.hypot(dz);
    let (ux, uz) = (dx / len, dz / len);
    let (top, bottom) = (112, -45);
    let mut rgb = Vec::new();
    let mut w = 0;
    for lat in [0.0, 1.5] {
        let along: Vec<_> = (-30..len as i32 + 40)
            .map(|s| {
                let (x, z) = (fx + s as f32 * ux - lat * uz, fz + s as f32 * uz + lat * ux);
                column(shape, x.round() as i32, z.round() as i32, GROUND)
            })
            .collect();
        for y in (bottom..=top).rev() {
            for c in &along {
                rgb.extend(colour(c.cell(y), y));
            }
        }
        // a black row between the two
        rgb.extend([0u8; 3].repeat(along.len()));
        w = along.len();
    }
    write(
        &folder.join("traces_arch_section.png"),
        w * 2,
        rgb.len() / 3 / w * 2,
        &scaled(&rgb, w, 2),
    );
    // from above: the box of the arch and 40 around it
    let (lo_x, hi_x) = (fx.min(a.to[0]) as i32 - 40, fx.max(a.to[0]) as i32 + 40);
    let (lo_z, hi_z) = (fz.min(a.to[1]) as i32 - 40, fz.max(a.to[1]) as i32 + 40);
    let mut rgb = Vec::new();
    for z in lo_z..hi_z {
        for x in lo_x..hi_x {
            rgb.extend(from_above(&column(shape, x, z, GROUND), top, bottom));
        }
    }
    let w = (hi_x - lo_x) as usize;
    write(
        &folder.join("traces_arch_plan.png"),
        w * 2,
        (hi_z - lo_z) as usize * 2,
        &scaled(&rgb, w, 2),
    );
}

/// Sections across the Vire at 10 arc blocks spread down its length, side by side, each along
/// the ray from 14 inside the wall at its floor to 22 out of it, from 10 under its floor to 17
/// over it (the shaft on the left), 5 pixels a block.
fn vire_sections(shape: &Shape, path: &Path) {
    const SCALE: usize = 5;
    const ACROSS: i32 = 36;
    const ROWS: i32 = 28;
    let v = vire(shape);
    let blocks = (0..)
        .take_while(|&k| vire_floor(shape, v.start + (k as f32 + 0.5) / 200.0).is_some())
        .count();
    let count = 10;
    let w = (ACROSS as usize + 1) * count;
    let mut rgb = vec![0u8; w * ROWS as usize * 3];
    for i in 0..count {
        let k = (blocks - 1) * i / (count - 1);
        let angle = v.start + (k as f32 + 0.5) / 200.0;
        let floor = vire_floor(shape, angle).expect("on the path");
        let face = wall_radius(shape, floor, angle);
        for col in 0..ACROSS {
            let t = face - 14.0 + col as f32;
            let (x, z) = (
                SITE.x + (t * angle.cos()).round() as i32,
                SITE.z + (t * angle.sin()).round() as i32,
            );
            let c = column(shape, x, z, GROUND);
            for row in 0..ROWS {
                let y = floor + 17 - row;
                let at = (row as usize * w + i * (ACROSS as usize + 1) + col as usize) * 3;
                rgb[at..at + 3].copy_from_slice(&colour(c.cell(y), y));
            }
        }
    }
    write(
        path,
        w * SCALE,
        ROWS as usize * SCALE,
        &scaled(&rgb, w, SCALE),
    );
}

/// The first bracket staircase seen from the void, the wall unrolled around its angle: 30 blocks
/// of arc either side, from the ground down to under the Veil's top; at each angle and y the
/// first cell that is not air going out from 30 in of the outline, darker the farther out; 4
/// pixels a block.
fn staircase_view(shape: &Shape, path: &Path) {
    const SCALE: usize = 4;
    const ARC: i32 = 30;
    let Some(s) = staircases(shape).first() else {
        return;
    };
    let radius = wall_radius(shape, s.shelves[0].y, s.angle);
    let (top, bottom) = (GROUND, VEIL_TOP - 6);
    let w = (2 * ARC + 1) as usize;
    let h = (top - bottom + 1) as usize;
    let mut rgb = vec![0u8; w * h * 3];
    for (i, arc) in (-ARC..=ARC).enumerate() {
        let angle = s.angle + arc as f32 / radius;
        let reference = outline(shape, angle);
        let ray: Vec<(f32, common::Column)> = (0..120)
            .map(|k| {
                let t = reference - 30.0 + k as f32 * 0.5;
                let (x, z) = (
                    SITE.x + (t * angle.cos()).round() as i32,
                    SITE.z + (t * angle.sin()).round() as i32,
                );
                (t, column(shape, x, z, GROUND))
            })
            .collect();
        for (row, y) in (bottom..=top).rev().enumerate() {
            let rgb_at = ray
                .iter()
                .map(|(t, c)| (t, c.cell(y)))
                .find(|(_, cell)| *cell != Cell::Air)
                .map_or([0, 0, 0], |(t, cell)| {
                    let light = (1.0 - (t - reference + 8.0) / 30.0).clamp(0.35, 1.25);
                    colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                });
            let at = (row * w + i) * 3;
            rgb[at..at + 3].copy_from_slice(&rgb_at);
        }
    }
    write(path, w * SCALE, h * SCALE, &scaled(&rgb, w, SCALE));
}

/// Le Doigt's top, 48 blocks across, 8 pixels a block, three views side by side: from above as
/// a flyer sees it (its giant's crown), from above under the crown (the pool, its bay and the
/// nest, its eggs magenta), and from under the crown looking up (the lantern fruits, yellow,
/// among the leaves); north (-z) at the top.
fn doigt_top(shape: &Shape, path: &Path) {
    const SCALE: usize = 8;
    const ACROSS: i32 = 48;
    let n = needles(shape)
        .iter()
        .find(|n| n.top == DOIGT_TOP)
        .expect("le Doigt");
    let (cx, cz) = (n.x.round() as i32, n.z.round() as i32);
    let w = (ACROSS as usize + 1) * 3;
    let mut rgb = vec![0u8; w * ACROSS as usize * 3];
    for row in 0..ACROSS {
        for col in 0..ACROSS {
            let (x, z) = (cx - ACROSS / 2 + col, cz - ACROSS / 2 + row);
            let c = column(shape, x, z, GROUND);
            let up = (n.top + 3..n.top + 40)
                .map(|y| (y, c.cell(y)))
                .find(|&(_, cell)| cell != Cell::Air)
                .map_or([0, 0, 0], |(y, cell)| colour(cell, y));
            let views = [
                from_above(&c, n.top + 40, n.top - 12),
                from_above(&c, n.top + 4, n.top - 12),
                up,
            ];
            for (i, p) in views.iter().enumerate() {
                let at = (row as usize * w + i * (ACROSS as usize + 1) + col as usize) * 3;
                rgb[at..at + 3].copy_from_slice(p);
            }
        }
    }
    write(
        path,
        w * SCALE,
        ACROSS as usize * SCALE,
        &scaled(&rgb, w, SCALE),
    );
}

/// The first four leaning trees, each in a section along the ray it stands on (from 26 inside
/// its root to 8 outside, from 6 under the ground to 22 over it, the shaft on the left) over
/// the tree from above (34 by 34 around the middle of its trunk); 6 pixels a block.
fn leaning_sections(shape: &Shape, path: &Path) {
    const SCALE: usize = 6;
    const ACROSS: i32 = 34;
    const ROWS: i32 = 29;
    let trees = &leaning_trees(shape)[..4.min(leaning_trees(shape).len())];
    let w = (ACROSS as usize + 1) * trees.len();
    let h = (ACROSS + 1 + ROWS) as usize;
    let mut rgb = vec![0u8; w * h * 3];
    for (i, t) in trees.iter().enumerate() {
        let [rx, _, rz] = t.root;
        let r = ((rx - SITE.x) as f32 + 0.5).hypot((rz - SITE.z) as f32 + 0.5);
        let mut put = |row: i32, col: i32, p: [u8; 3]| {
            let at = (row as usize * w + i * (ACROSS as usize + 1) + col as usize) * 3;
            rgb[at..at + 3].copy_from_slice(&p);
        };
        let (mx, mz) = ((rx as f32 + t.tip[0]) / 2.0, (rz as f32 + t.tip[2]) / 2.0);
        for row in 0..ACROSS {
            for col in 0..ACROSS {
                let (x, z) = (mx as i32 - ACROSS / 2 + col, mz as i32 - ACROSS / 2 + row);
                let c = column(shape, x, z, GROUND);
                put(row, col, from_above(&c, GROUND + 24, GROUND - 40));
            }
        }
        for col in 0..ACROSS {
            let d = r - 26.0 + col as f32;
            let (x, z) = (
                SITE.x + (d * t.angle.cos()).round() as i32,
                SITE.z + (d * t.angle.sin()).round() as i32,
            );
            let c = column(shape, x, z, GROUND);
            for row in 0..ROWS {
                let y = GROUND + 22 - row;
                put(ACROSS + 1 + row, col, colour(c.cell(y), y));
            }
        }
    }
    write(path, w * SCALE, h * SCALE, &scaled(&rgb, w, SCALE));
}

/// The Lagoon: from above as seen from under the Veil, a block a pixel, lighter the higher (the
/// plunge pool's grass the darkest), north (-z) at the top; and sections through the centre
/// along x and along z, from 6 under the floor to y -190, 2 pixels a block.
fn lagoon_views(shape: &Shape, folder: &Path) {
    let half = half_width();
    let mut rgb = Vec::with_capacity(WIDTH * WIDTH * 3);
    for z in -half..half {
        for x in -half..half {
            let c = column(shape, SITE.x + x, SITE.z + z, GROUND);
            let seen = (FLOOR_Y..VEIL_BOTTOM)
                .rev()
                .map(|y| (y, c.cell(y)))
                .find(|&(_, cell)| cell != Cell::Air);
            rgb.extend(seen.map_or([0, 0, 0], |(y, cell)| {
                let light = (0.55 + (y - FLOOR_Y) as f32 / 60.0).clamp(0.55, 1.4);
                colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
            }));
        }
    }
    write(&folder.join("lagoon_plan.png"), WIDTH, WIDTH, &rgb);
    let (top, bottom) = (-190, FLOOR_Y - 6);
    for (name, (ux, uz)) in [("x", (1, 0)), ("z", (0, 1))] {
        let columns: Vec<_> = (-half..half)
            .map(|t| column(shape, SITE.x + t * ux, SITE.z + t * uz, GROUND))
            .collect();
        let mut rgb = Vec::new();
        for y in (bottom..=top).rev() {
            for c in &columns {
                rgb.extend(colour(c.cell(y), y));
            }
        }
        write(
            &folder.join(format!("lagoon_section_{name}.png")),
            WIDTH * 2,
            (top - bottom + 1) as usize * 2,
            &scaled(&rgb, WIDTH, 2),
        );
    }
}

/// Each cradle close up, side by side: from above (30 blocks across, from 10 over its top down
/// to 16 under it, the wall at the top), over a section along its ledge's ray (from 22 in from
/// the wall to 8 into it, from 10 over its top to 20 under it, the shaft on the left), 6 pixels
/// a block.
fn cradle_views(shape: &Shape, path: &Path) {
    const SCALE: usize = 6;
    const ACROSS: i32 = 30;
    const ROWS: i32 = 31;
    let all = cradles(shape);
    let w = (ACROSS as usize + 1) * all.len();
    let h = (2 * ACROSS + 1) as usize;
    let mut rgb = vec![0u8; w * h * 3];
    for (i, c) in all.iter().enumerate() {
        let (cos, sin) = (c.angle.cos(), c.angle.sin());
        let wall = wall_radius(shape, c.y, c.angle);
        let mut put = |row: i32, col: i32, p: [u8; 3]| {
            let at = (row as usize * w + i * (ACROSS as usize + 1) + col as usize) * 3;
            rgb[at..at + 3].copy_from_slice(&p);
        };
        // from above: rows out from the wall, columns across the ray
        for row in 0..ACROSS {
            for col in 0..ACROSS {
                let (t, u) = (wall + 6.0 - row as f32, (col - ACROSS / 2) as f32);
                let (x, z) = (
                    SITE.x + (t * cos - u * sin).round() as i32,
                    SITE.z + (t * sin + u * cos).round() as i32,
                );
                let column = column(shape, x, z, GROUND);
                let seen = (c.y - 16..=c.y + 10)
                    .rev()
                    .map(|y| (y, column.cell(y)))
                    .find(|&(_, cell)| cell != Cell::Air);
                put(
                    row,
                    col,
                    seen.map_or([0, 0, 0], |(y, cell)| {
                        let light = (0.6 + (y - c.y + 16) as f32 / 30.0).clamp(0.6, 1.3);
                        colour(cell, y).map(|v| (f32::from(v) * light).min(255.0) as u8)
                    }),
                );
            }
        }
        // the section along the ray
        for col in 0..ACROSS {
            let t = wall - 22.0 + col as f32;
            let (x, z) = (
                SITE.x + (t * cos).round() as i32,
                SITE.z + (t * sin).round() as i32,
            );
            let column = column(shape, x, z, GROUND);
            for row in 0..ROWS {
                let y = c.y + 10 - row;
                put(ACROSS + row, col, colour(column.cell(y), y));
            }
        }
    }
    write(path, w * SCALE, h * SCALE, &scaled(&rgb, w, SCALE));
}

/// The needles' gardens: the needle with the most terraces, and each island, in a section
/// through its axis (at its terraces' middle height) along the ray of the middle of its widest
/// terrace (or its first, or the centre's ray for an island without), the terrace on the
/// right, beside an elevation seen from in front of that terrace looking back along the ray
/// (the first cell that is not air from 70 in front of the axis to 70 behind it, darker the
/// farther), from the Veil's bottom to the floor, 3 pixels a block; and the shaft sliced at y
/// -150 and -200, side by side, a block a pixel.
fn garden_views(shape: &Shape, folder: &Path) {
    const SCALE: usize = 3;
    const HALF: i32 = 70;
    let all = terraces(shape);
    // the needle with the most terraces, by the axis at their height
    let mut views: Vec<(String, f32, f32, f32)> = Vec::new();
    let busiest = (0..needles(shape).len())
        .max_by_key(|&k| all.iter().filter(|t| !t.island && t.of == k).count());
    if let Some(k) = busiest {
        let on: Vec<_> = all.iter().filter(|t| !t.island && t.of == k).collect();
        if let Some(widest) = on.iter().max_by(|a, b| a.span.total_cmp(&b.span)) {
            let x = on.iter().map(|t| t.x).sum::<f32>() / on.len() as f32;
            let z = on.iter().map(|t| t.z).sum::<f32>() / on.len() as f32;
            views.push((
                "garden_needle".into(),
                x,
                z,
                widest.from + widest.span / 2.0,
            ));
        }
    }
    for (i, n) in islands(shape).iter().enumerate() {
        let angle = (n.z - SITE.z as f32).atan2(n.x - SITE.x as f32);
        let facing = all
            .iter()
            .filter(|t| t.island && t.of == i)
            .map(|t| t.from + t.span / 2.0)
            .next()
            .unwrap_or(angle);
        views.push((format!("garden_island_{i}"), n.x, n.z, facing));
    }
    let (top, bottom) = (VEIL_BOTTOM, FLOOR_Y - 4);
    let h = (top - bottom + 1) as usize;
    for (name, cx, cz, facing) in views {
        // the section along the ray `f` of the terrace's middle (the terrace on the right), and
        // the elevation seen from in front of it, across `a`, looking back along `-f`
        let (fx, fz) = (facing.cos(), facing.sin());
        let (ax, az) = (-fz, fx);
        let w = (2 * HALF + 1) as usize;
        let stride = 2 * w + 1;
        let mut rgb = vec![0u8; stride * h * 3];
        let at = |x: f32, z: f32| column(shape, x.round() as i32, z.round() as i32, GROUND);
        for (i, t) in (-HALF..=HALF).enumerate() {
            let t = t as f32;
            let section = at(cx + t * fx, cz + t * fz);
            let ray: Vec<_> = (-HALF..=HALF)
                .rev()
                .map(|s| at(cx + t * ax + s as f32 * fx, cz + t * az + s as f32 * fz))
                .collect();
            for (row, y) in (bottom..=top).rev().enumerate() {
                let p = colour(section.cell(y), y);
                rgb[(row * stride + i) * 3..][..3].copy_from_slice(&p);
                let seen = ray
                    .iter()
                    .enumerate()
                    .map(|(k, c)| (k, c.cell(y)))
                    .find(|(_, cell)| *cell != Cell::Air);
                let p = seen.map_or([0, 0, 0], |(k, cell)| {
                    let light = (1.25 - k as f32 / (2 * HALF) as f32 * 0.8).clamp(0.35, 1.25);
                    colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                });
                rgb[(row * stride + w + 1 + i) * 3..][..3].copy_from_slice(&p);
            }
        }
        write(
            &folder.join(format!("{name}.png")),
            stride * SCALE,
            h * SCALE,
            &scaled(&rgb, stride, SCALE),
        );
    }
    // the slices
    let half = half_width();
    let ys = [-150, -200];
    let stride = WIDTH * 2 + 4;
    let mut rgb = vec![0u8; stride * WIDTH * 3];
    for (row, z) in (-half..half).enumerate() {
        for (col, x) in (-half..half).enumerate() {
            let c = column(shape, SITE.x + x, SITE.z + z, GROUND);
            for (k, &y) in ys.iter().enumerate() {
                let p = colour(c.cell(y), y);
                rgb[(row * stride + k * (WIDTH + 4) + col) * 3..][..3].copy_from_slice(&p);
            }
        }
    }
    write(&folder.join("garden_slices.png"), stride, WIDTH, &rgb);
}

/// A cell's colour in the basins' views: their water turquoise, their cascade white.
fn basin_colour(cell: Cell, y: i32) -> [u8; 3] {
    match cell {
        Cell::Put(Material::Water) => [64, 196, 196],
        Cell::Put(Material::Falls) => [246, 250, 255],
        _ => colour(cell, y),
    }
}

/// Each river's stair of basins: seen from the void (the wall unrolled around the curtain's
/// angle, as wide as the stair and 12 more either side, from over the first tier down to the
/// Lagoon; at each angle and y the first cell that is not air going out from 70 in of the wall,
/// darker the farther out), from above (the first cell under y -90 that is not air, darker the
/// deeper), both 3 pixels a block; and a section across its fourth tier, along the ray of its
/// centre (the void on the left, the wall on the right, the air dark), 6 pixels a block.
fn basin_views(shape: &Shape, folder: &Path) {
    const SCALE: usize = 3;
    let all = basins(shape);
    for (i, river) in rivers(shape).iter().enumerate() {
        let stair: Vec<_> = all.iter().filter(|b| b.river == i).collect();
        let Some(first) = stair.first() else {
            continue;
        };
        let radius = first.radius;
        let arc = stair
            .iter()
            .map(|b| {
                let off = (b.angle - river.angle + std::f32::consts::PI).rem_euclid(TAU)
                    - std::f32::consts::PI;
                (off * radius).abs() + b.along
            })
            .fold(0.0f32, f32::max)
            .ceil() as i32
            + 12;
        let (top, bottom) = (first.top + 12, FLOOR_Y - 2);
        let (w, h) = ((2 * arc + 1) as usize, (top - bottom + 1) as usize);
        let mut rgb = vec![0u8; w * h * 3];
        for (col, k) in (-arc..=arc).enumerate() {
            let angle = river.angle + k as f32 / radius;
            let wall = wall_radius(shape, -150, angle);
            let ray: Vec<(f32, common::Column)> = (0..200)
                .map(|j| {
                    let t = wall - 70.0 + j as f32 * 0.5;
                    let (x, z) = (
                        SITE.x + (t * angle.cos()).round() as i32,
                        SITE.z + (t * angle.sin()).round() as i32,
                    );
                    (t, column(shape, x, z, GROUND))
                })
                .collect();
            for (row, y) in (bottom..=top).rev().enumerate() {
                let p = ray
                    .iter()
                    .map(|(t, c)| (t, c.cell(y)))
                    .find(|(_, cell)| *cell != Cell::Air)
                    .map_or([0, 0, 0], |(t, cell)| {
                        let light = (1.2 - (t - wall + 70.0) / 90.0).clamp(0.35, 1.2);
                        basin_colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                    });
                rgb[(row * w + col) * 3..][..3].copy_from_slice(&p);
            }
        }
        write(
            &folder.join(format!("basins_{i}_elevation.png")),
            w * SCALE,
            h * SCALE,
            &scaled(&rgb, w, SCALE),
        );
        // from above, a square around the stair's middle
        let middle = stair
            .iter()
            .map(|b| (b.radius * b.angle.cos(), b.radius * b.angle.sin()))
            .fold((0.0, 0.0), |(x, z), (a, b)| (x + a, z + b));
        let (mx, mz) = (middle.0 / stair.len() as f32, middle.1 / stair.len() as f32);
        let half = arc.max(60);
        let side = (2 * half + 1) as usize;
        let mut rgb = vec![0u8; side * side * 3];
        for (row, z) in (-half..=half).enumerate() {
            for (col, x) in (-half..=half).enumerate() {
                let (x, z) = (SITE.x + mx as i32 + x, SITE.z + mz as i32 + z);
                let c = column(shape, x, z, GROUND);
                let p = (FLOOR_Y - 2..=VEIL_BOTTOM)
                    .rev()
                    .map(|y| (y, c.cell(y)))
                    .find(|&(_, cell)| cell != Cell::Air)
                    .map_or([0, 0, 0], |(y, cell)| {
                        let light = (1.15 - (VEIL_BOTTOM - y) as f32 / 260.0).clamp(0.3, 1.15);
                        basin_colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                    });
                rgb[(row * side + col) * 3..][..3].copy_from_slice(&p);
            }
        }
        write(
            &folder.join(format!("basins_{i}_plan.png")),
            side * SCALE,
            side * SCALE,
            &scaled(&rgb, side, SCALE),
        );
        // across the fourth tier, along the ray of its centre
        let Some(tier) = stair.iter().find(|b| b.tier == 3 && b.side == 0) else {
            continue;
        };
        const CLOSE: usize = 6;
        let (from, to) = (tier.radius - tier.out - 12.0, tier.radius + 14.0);
        let (top, bottom) = (tier.top + 14, tier.top - tier.depth as i32 - 22);
        let w = (to - from).ceil() as usize;
        let h = (top - bottom + 1) as usize;
        let mut rgb = vec![0u8; w * h * 3];
        for col in 0..w {
            let t = from + col as f32;
            let (x, z) = (
                SITE.x + (t * tier.angle.cos()).round() as i32,
                SITE.z + (t * tier.angle.sin()).round() as i32,
            );
            let c = column(shape, x, z, GROUND);
            for (row, y) in (bottom..=top).rev().enumerate() {
                let cell = c.cell(y);
                let p = if cell == Cell::Air {
                    [24, 28, 36]
                } else {
                    basin_colour(cell, y)
                };
                rgb[(row * w + col) * 3..][..3].copy_from_slice(&p);
            }
        }
        write(
            &folder.join(format!("basins_{i}_section.png")),
            w * CLOSE,
            h * CLOSE,
            &scaled(&rgb, w, CLOSE),
        );
    }
}

/// What a ray across the shaft meets first from `from`, `t` blocks along `(dx, dz)` up to
/// `depth`, at `y`: its colour, lit by how far it is (black for none).
fn first_seen<'a>(
    shape: &'a Shape,
    (fx, fz): (f32, f32),
    (dx, dz): (f32, f32),
    depth: usize,
    y: i32,
    columns: &mut std::collections::HashMap<(i32, i32), common::Column<'a>>,
) -> [u8; 3] {
    (0..depth)
        .find_map(|t| {
            let (x, z) = (
                (fx + t as f32 * dx).round() as i32,
                (fz + t as f32 * dz).round() as i32,
            );
            let c = columns
                .entry((x, z))
                .or_insert_with(|| column(shape, x, z, GROUND));
            let cell = c.cell(y);
            (cell != Cell::Air).then(|| {
                let light = (1.25 - t as f32 / depth as f32 * 0.9).clamp(0.3, 1.25);
                colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
            })
        })
        .unwrap_or([0, 0, 0])
}

/// An elevation: across `half` blocks either side of `(cx, cz)` along `(ax, az)`, from `top`
/// down to `bottom`, looking along `(dx, dz)` from `back` blocks behind the plane for `depth`
/// blocks, 3 pixels a block.
#[allow(clippy::too_many_arguments)]
fn elevation(
    shape: &Shape,
    path: &Path,
    (cx, cz): (f32, f32),
    (ax, az): (f32, f32),
    (dx, dz): (f32, f32),
    half: i32,
    (back, depth): (f32, usize),
    (top, bottom): (i32, i32),
) {
    const SCALE: usize = 3;
    let w = (2 * half + 1) as usize;
    let h = (top - bottom + 1) as usize;
    let mut rgb = vec![0u8; w * h * 3];
    let mut columns = std::collections::HashMap::new();
    for (col, t) in (-half..=half).enumerate() {
        let from = (
            cx + t as f32 * ax - back * dx,
            cz + t as f32 * az - back * dz,
        );
        for (row, y) in (bottom..=top).rev().enumerate() {
            let p = first_seen(shape, from, (dx, dz), depth, y, &mut columns);
            rgb[(row * w + col) * 3..][..3].copy_from_slice(&p);
        }
        if columns.len() > 200_000 {
            columns.clear();
        }
    }
    write(path, w * SCALE, h * SCALE, &scaled(&rgb, w, SCALE));
}

/// A plan: the first cell under `top` that is not air, darker the deeper, in a square of `half`
/// blocks around `(cx, cz)`, 3 pixels a block.
fn plan_from_above(shape: &Shape, path: &Path, (cx, cz): (f32, f32), half: i32, top: i32) {
    const SCALE: usize = 3;
    let side = (2 * half + 1) as usize;
    let mut rgb = vec![0u8; side * side * 3];
    for (row, z) in (-half..=half).enumerate() {
        for (col, x) in (-half..=half).enumerate() {
            let c = column(shape, cx as i32 + x, cz as i32 + z, GROUND);
            let p = (FLOOR_Y - 2..=top)
                .rev()
                .map(|y| (y, c.cell(y)))
                .find(|&(_, cell)| cell != Cell::Air)
                .map_or([0, 0, 0], |(y, cell)| {
                    let light = (1.2 - (top - y) as f32 / 200.0).clamp(0.3, 1.2);
                    colour(cell, y).map(|c| (f32::from(c) * light).min(255.0) as u8)
                });
            rgb[(row * side + col) * 3..][..3].copy_from_slice(&p);
        }
    }
    write(path, side * SCALE, side * SCALE, &scaled(&rgb, side, SCALE));
}

/// The roots: each root bridge seen from the side, out of the centre looking in across its
/// chord (40 blocks in front of it to 80 behind), and from above; the needle with the most
/// wrapping roots seen from out of its outer face, and unrolled (at each angle around its axis
/// and y, the first cell that is not air going in from 12 out of its widest, a pixel a degree);
/// and each aerial root seen from the void, looking out across it.
fn root_views(shape: &Shape, folder: &Path) {
    let (cx, cz) = (SITE.x as f32, SITE.z as f32);
    let all = roots(shape);
    for (b, bridge) in root_bridges(shape).iter().enumerate() {
        let [e0, e1] = bridge.ends;
        let (mx, mz) = ((e0[0] + e1[0]) / 2.0, (e0[2] + e1[2]) / 2.0);
        let len = (e1[0] - e0[0]).hypot(e1[2] - e0[2]).max(1.0);
        let along = ((e1[0] - e0[0]) / len, (e1[2] - e0[2]) / len);
        // looking in toward the centre, across the chord
        let mut look = (-along.1, along.0);
        if look.0 * (mx - cx) + look.1 * (mz - cz) > 0.0 {
            look = (-look.0, -look.1);
        }
        let across = (-look.1, look.0);
        // as wide, as deep and as high as its main strand, and some
        let main = all
            .iter()
            .find(|r| {
                r.kind
                    == RootKind::Bridge {
                        bridge: b,
                        strand: None,
                    }
            })
            .expect("a main strand");
        let on = |b: &[f32; 4], (ux, uz): (f32, f32)| (b[0] - mx) * ux + (b[2] - mz) * uz;
        let range = |u| {
            main.line.iter().fold((f32::MAX, f32::MIN), |(lo, hi), b| {
                (lo.min(on(b, u) - b[3]), hi.max(on(b, u) + b[3]))
            })
        };
        let (wide, (near, far)) = (range(across), range(look));
        let half = wide.0.abs().max(wide.1.abs()) as i32 + 16;
        let (high, low) = main.line.iter().fold((f32::MIN, f32::MAX), |(hi, lo), b| {
            (hi.max(b[1] + b[3]), lo.min(b[1] - b[3]))
        });
        let back = -near + 20.0;
        elevation(
            shape,
            &folder.join(format!("roots_bridge_{b}_side.png")),
            (mx, mz),
            across,
            look,
            half,
            (back, (back + far + 20.0) as usize),
            ((high as i32 + 10).min(VEIL_BOTTOM + 2), low as i32 - 26),
        );
        plan_from_above(
            shape,
            &folder.join(format!("roots_bridge_{b}_plan.png")),
            (mx, mz),
            half,
            VEIL_BOTTOM - 1,
        );
        // its cradle close up, seen across the bridge from out of the centre
        if let Some(c) = bridge.cradle {
            let mut look = (-c.angle.sin(), c.angle.cos());
            if look.0 * (c.x - cx) + look.1 * (c.z - cz) > 0.0 {
                look = (-look.0, -look.1);
            }
            elevation(
                shape,
                &folder.join(format!("roots_bridge_{b}_cradle.png")),
                (c.x, c.z),
                (-look.1, look.0),
                look,
                28,
                (24.0, 48),
                (c.y + 18, c.y - 24),
            );
        }
    }
    // the needle with the most wrapping roots
    let wrapped = (0..needles(shape).len()).max_by_key(|&k| {
        all.iter()
            .filter(|r| matches!(r.kind, RootKind::Wrapping { needle, .. } if needle == k))
            .count()
    });
    if let Some(k) = wrapped {
        let n = &needles(shape)[k];
        // from out of the face its roots are on: the mean of their angles
        let (sx, sz) = all
            .iter()
            .filter(|r| matches!(r.kind, RootKind::Wrapping { needle, .. } if needle == k))
            .flat_map(|r| r.line.iter())
            .fold((0.0, 0.0), |(sx, sz), b| (sx + b[0] - n.x, sz + b[2] - n.z));
        let out = sx.hypot(sz).max(1e-3);
        let (ox, oz) = (sx / out, sz / out);
        let half = 60;
        elevation(
            shape,
            &folder.join("roots_needle_elevation.png"),
            (n.x, n.z),
            (-oz, ox),
            (-ox, -oz),
            half,
            (80.0, 160),
            (VEIL_BOTTOM + 2, FLOOR_Y - 2),
        );
        // unrolled, a pixel a degree, 3 pixels a block down
        const SCALE: usize = 3;
        let (top, bottom) = (VEIL_BOTTOM + 2, FLOOR_Y - 2);
        let (w, h) = (360usize, (top - bottom + 1) as usize);
        let mut rgb = vec![0u8; w * h * 3];
        let mut columns = std::collections::HashMap::new();
        for col in 0..w {
            let a = (col as f32).to_radians();
            for (row, y) in (bottom..=top).rev().enumerate() {
                // the axis leans: through it at this height
                let h = (n.top - y) as f32 / 100.0;
                let (ax, az) = (n.x + n.lean[0] * h, n.z + n.lean[1] * h);
                let from = (ax + 60.0 * a.cos(), az + 60.0 * a.sin());
                let p = first_seen(shape, from, (-a.cos(), -a.sin()), 60, y, &mut columns);
                rgb[(row * w + col) * 3..][..3].copy_from_slice(&p);
            }
        }
        write(
            &folder.join("roots_needle_unrolled.png"),
            w * SCALE,
            h * SCALE,
            &scaled(&rgb, w, SCALE),
        );
    }
    // the aerial roots, seen from the void
    for (k, root) in all
        .iter()
        .filter(|r| matches!(r.kind, RootKind::Aerial { prop: None, .. }))
        .enumerate()
    {
        let [x, _, z, _] = root.line[root.line.len() - 1];
        let d = (x - cx).hypot(z - cz).max(1.0);
        let out = ((x - cx) / d, (z - cz) / d);
        elevation(
            shape,
            &folder.join(format!("roots_aerial_{k}.png")),
            (x, z),
            (-out.1, out.0),
            out,
            40,
            (30.0, 80),
            (VEIL_BOTTOM + 2, FLOOR_Y - 2),
        );
    }
}

/// Writes an 8-bit RGB PNG, its image data in stored (uncompressed) deflate blocks.
fn write(path: &Path, width: usize, height: usize, rgb: &[u8]) {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in rgb.chunks(width * 3) {
        raw.push(0); // no filter
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<_> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend(adler32(&raw).to_be_bytes());

    let mut header = Vec::new();
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8 bits, RGB, deflate, no filter, no interlace
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &header), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        png.extend((data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend(crc.to_be_bytes());
    }
    std::fs::write(path, png).expect("write a preview");
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}
