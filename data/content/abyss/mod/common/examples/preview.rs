//! Pictures of the abyss, drawn natively to look at its shape without the game: top-down slices
//! and vertical sections through the centre, one pixel per block, and the Rim seen from above
//! on ramp 0 and on waterfall 0, four pixels per block, written as PNG files to
//! `$ABYSS_PREVIEW` (default `target/mods/abyss/preview/`). It asserts nothing.

use std::path::{Path, PathBuf};

use common::{column, fall_angle, ramp_angle, Cell, Material, Site};

/// The engine's ground, flat, under which `Keep` and `Dam` are rock.
const ENGINE_SURFACE: i32 = 76;
const SITE: Site = Site {
    x: 0,
    z: 0,
    phases: [1.0, 2.0],
    turn: 0.3,
};
/// The tops of the ledges are at -24, -64, ...; a gallery's air at -101 and -141, a bridge's
/// Root under its level's top; the foliage under the ledges of the first level at -34, their
/// lianas at -50; the amber of the domes of the third level's chambers about -96.
const SLICES: [i32; 16] = [
    71, 36, 0, -24, -27, -34, -50, -64, -96, -101, -105, -141, -150, -160, -224, -254,
];
/// Through the centre, from `turn`: 112.5 down fall 1 to its basin, 120 along a ledge.
const SECTIONS: [f32; 5] = [0.0, 22.5, 60.0, 112.5, 120.0];
const WIDTH: usize = 660;
const SECTION_TOP: i32 = 80;
const SECTION_BOTTOM: i32 = -259;
/// The views from above: blocks across, pixels a block, and how far out on the ray they centre.
const ZOOM_BLOCKS: i32 = 96;
const ZOOM: usize = 4;
const ZOOM_RADIUS: f32 = 180.0;

fn colour(cell: Cell, y: i32) -> [u8; 3] {
    match cell {
        Cell::Put(m) => material(m),
        Cell::Air => [235, 240, 248],
        // over the engine's ground there is only its air, which a face leaves alone
        _ if y > ENGINE_SURFACE => [170, 205, 240],
        Cell::Keep => [96, 92, 88],
        Cell::Dam => [150, 105, 85],
        Cell::Face(m) => material(m),
    }
}

fn material(material: Material) -> [u8; 3] {
    match material {
        Material::Limestone => [214, 206, 180],
        Material::Turf => [92, 160, 64],
        Material::Rootstone => [110, 72, 48],
        Material::Root => [150, 100, 60],
        Material::Leaves => [40, 110, 50],
        Material::Liana => [70, 140, 90],
        Material::HangingRoots => [170, 140, 100],
        Material::Amber => [240, 170, 40],
        Material::Water => [50, 90, 210],
    }
}

fn main() {
    let folder = PathBuf::from(
        std::env::var("ABYSS_PREVIEW").unwrap_or_else(|_| "target/mods/abyss/preview/".into()),
    );
    std::fs::create_dir_all(&folder).expect("create the preview folder");
    let half = WIDTH as i32 / 2;
    for y in SLICES {
        let mut pixels = Vec::with_capacity(WIDTH * WIDTH * 3);
        // north (-z) at the top
        for z in -half..half {
            for x in -half..half {
                pixels.extend(colour(column(&SITE, SITE.x + x, SITE.z + z).cell(y), y));
            }
        }
        write(
            &folder.join(format!("slice_y{y}.png")),
            WIDTH,
            WIDTH,
            &pixels,
        );
    }
    let height = (SECTION_TOP - SECTION_BOTTOM + 1) as usize;
    for degrees in SECTIONS {
        let angle = SITE.turn + degrees.to_radians();
        let columns: Vec<_> = (-half..half)
            .map(|t| {
                let (x, z) = (
                    (t as f32 * angle.cos()).round(),
                    (t as f32 * angle.sin()).round(),
                );
                column(&SITE, SITE.x + x as i32, SITE.z + z as i32)
            })
            .collect();
        let mut pixels = Vec::with_capacity(WIDTH * height * 3);
        for y in (SECTION_BOTTOM..=SECTION_TOP).rev() {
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
    for (name, angle) in [
        ("zoom_ramp_0", ramp_angle(&SITE, 0)),
        ("zoom_fall_0", fall_angle(&SITE, 0)),
    ] {
        let (cx, cz) = (
            SITE.x + (ZOOM_RADIUS * angle.cos()).round() as i32,
            SITE.z + (ZOOM_RADIUS * angle.sin()).round() as i32,
        );
        let side = ZOOM_BLOCKS as usize * ZOOM;
        let mut pixels = Vec::with_capacity(side * side * 3);
        for z in cz - ZOOM_BLOCKS / 2..cz + ZOOM_BLOCKS / 2 {
            let row: Vec<_> = (cx - ZOOM_BLOCKS / 2..cx + ZOOM_BLOCKS / 2)
                .map(|x| from_above(x, z))
                .collect();
            for _ in 0..ZOOM {
                for rgb in &row {
                    for _ in 0..ZOOM {
                        pixels.extend(rgb);
                    }
                }
            }
        }
        write(&folder.join(format!("{name}.png")), side, side, &pixels);
    }
    println!("preview: written to {}", folder.display());
}

/// The top cell of the column at or under the engine's ground, seen from above: its colour,
/// darker the lower it is (from the ground down to the lip), and darker still on the edge of a
/// drop so that each tread and each step stands out.
fn from_above(x: i32, z: i32) -> [u8; 3] {
    let top = |x, z| {
        let column = column(&SITE, x, z);
        (SECTION_BOTTOM..=ENGINE_SURFACE)
            .rev()
            .map(|y| (y, column.cell(y)))
            .find(|&(_, cell)| cell != Cell::Air)
            .unwrap_or((SECTION_BOTTOM, Cell::Air))
    };
    let (y, cell) = top(x, z);
    let light = (0.45
        + 0.55 * (y + 1).clamp(0, ENGINE_SURFACE + 1) as f32 / (ENGINE_SURFACE + 1) as f32)
        * if [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|&(dx, dz)| top(x + dx, z + dz).0 < y)
        {
            0.75
        } else {
            1.0
        };
    colour(cell, y).map(|c| (f32::from(c) * light) as u8)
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
