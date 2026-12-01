//! Pictures of the abyss, drawn natively to look at its shape without the game, one pixel per
//! block: top-down slices, vertical sections through the centre and through le Doigt (the great
//! needle) toward the centre, its top close up, the wall unrolled (the
//! angle across, at a block a pixel at the outline, y down), and each river from above and in a
//! section along the ray it falls from, written as PNG files to
//! `$ABYSS_PREVIEW` (default `target/mods/abyss/preview/`). It asserts nothing.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use common::{
    column, needles, outline, rivers, Cell, Material, Shape, Site, Stone, DOIGT_TOP, LAKE_TOP,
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
/// ledges of the Hanging Woods under it, and the lake.
const SLICES: [i32; 12] = [100, 78, 60, 30, 0, -30, -60, -104, -144, -184, -224, -254];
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
        Cell::Dam => [150, 105, 85],
        Cell::Face(m) => material(m),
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
        Material::Cascade => [150, 200, 255],
        Material::OakLog => [100, 75, 45],
        Material::JungleLog => [70, 50, 25],
        Material::JungleLeaves => [20, 90, 30],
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
    let (top, bottom) = (GROUND + 12, LAKE_TOP - 4);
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
