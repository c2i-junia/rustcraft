//! Pictures of the drowned caves under the Lagoon, drawn natively one pixel per block (or more,
//! close up): the network from above (each column's highest open cell, shaded by its depth, the
//! bells' air in yellow; and with the waymarks in white), top-down slices at several heights, vertical sections through each eye
//! toward the cathedral, through the cathedral along two axes, and along the dry passage from the
//! last bell to the hall's door (its line unrolled); written as PNG files to `$ABYSS_PREVIEW`
//! (default `target/mods/abyss/preview-drowned/`). It asserts nothing.

use std::path::{Path, PathBuf};

use common::{
    column, drowned_layout, hall_door, window_centre, Cell, Material, Shape, Site, FLOOR_Y,
    SLAB_TOP, WATER_TOP,
};

const GROUND: i32 = 76;
const SITES: [Site; 6] = [
    Site {
        x: 0,
        z: 0,
        phases: [0.0, 0.0],
        turn: -1.0908,
    },
    Site {
        x: 0,
        z: 0,
        phases: [1.0, 2.0],
        turn: 0.3,
    },
    Site {
        x: 0,
        z: 0,
        phases: [0.84, 5.33],
        turn: 0.85,
    },
    Site {
        x: 0,
        z: 0,
        phases: [4.4, 1.2],
        turn: 2.6,
    },
    Site {
        x: 0,
        z: 0,
        phases: [2.9, 3.7],
        turn: 4.1,
    },
    Site {
        x: 0,
        z: 0,
        phases: [6.0, 0.4],
        turn: 5.5,
    },
];
const SLICES: [i32; 10] = [-252, -262, -268, -274, -280, -286, -300, -316, -330, -350];
const HALF: i32 = 300;
const TOP: i32 = WATER_TOP + 8;
const BOTTOM: i32 = SLAB_TOP - 6;

fn colour(cell: Cell) -> [u8; 3] {
    match cell {
        Cell::Air => [250, 246, 220],
        Cell::Keep => [28, 26, 26],
        Cell::Dam | Cell::Pruned => [150, 105, 85],
        Cell::Face(m) | Cell::Put(m) | Cell::Fill(m) => material(m),
    }
}

fn material(m: Material) -> [u8; 3] {
    match m {
        Material::Water => [40, 90, 200],
        Material::Gloomrock => [70, 76, 92],
        Material::Travertine => [226, 218, 196],
        Material::CrystalTeal | Material::ClusterTeal => [60, 240, 225],
        Material::CrystalAmber | Material::ClusterAmber => [255, 170, 40],
        Material::CrystalViolet | Material::ClusterViolet => [190, 100, 255],
        Material::Glowmoss => [90, 210, 120],
        Material::Waymark => [255, 236, 170],
        Material::Grass | Material::Moss => [92, 160, 64],
        Material::Dirt => [134, 96, 67],
        Material::Rootstone => [110, 72, 48],
        Material::Stone(_) => [120, 120, 130],
        Material::JungleLog | Material::OakLog => [100, 75, 45],
        Material::JungleLeaves | Material::OakLeaves | Material::Leaves => [40, 110, 50],
        _ => [200, 60, 160],
    }
}

fn main() {
    let folder = PathBuf::from(
        std::env::var("ABYSS_PREVIEW")
            .unwrap_or_else(|_| "target/mods/abyss/preview-drowned/".into()),
    );
    std::fs::create_dir_all(&folder).expect("create the preview folder");
    let only = std::env::var("DROWNED_SITES").ok();
    for (n, site) in SITES.into_iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.contains(&n.to_string())) {
            continue;
        }
        let made = std::time::Instant::now();
        let shape = Shape::new(site, &|_, _| GROUND);
        println!("site {n}: the shape in {:?}", made.elapsed());
        draw_site(&folder, &format!("s{n}"), &shape);
    }
}

fn draw_site(folder: &Path, name: &str, shape: &Shape) {
    let site = shape.site;
    let layout = drowned_layout(shape);
    println!(
        "{name}: eyes {:?}\n  cathedral {:?}, last bell {:?}\n  {} bell blobs, {} dead ends, rows {:?}",
        layout.eyes,
        layout.cathedral,
        layout.last_bell,
        layout.bells.len(),
        layout.dead_ends.len(),
        layout.rows
    );
    let side = (2 * HALF) as usize;
    // from above and the slices, each column worked out once
    let mut above = Vec::with_capacity(side * side * 3);
    // and the waymarks over it, dimmed
    let mut marks = Vec::with_capacity(side * side * 3);
    let mut slices = vec![Vec::with_capacity(side * side * 3); SLICES.len()];
    let (door, window) = (hall_door(&site), window_centre(&site));
    for z in -HALF..HALF {
        for x in -HALF..HALF {
            let (wx, wz) = (site.x + x, site.z + z);
            let c = column(shape, wx, wz, GROUND);
            for (pixels, &y) in slices.iter_mut().zip(&SLICES) {
                pixels.extend(colour(c.cell(y)));
            }
            let mut pixel = [20, 18, 18];
            let mut air = false;
            for y in (SLAB_TOP + 1..FLOOR_Y).rev() {
                match c.cell(y) {
                    Cell::Air => air = true,
                    Cell::Put(Material::Water) => {
                        let t = (FLOOR_Y - y) as f32 / (FLOOR_Y - SLAB_TOP) as f32;
                        pixel = [
                            (40.0 + 120.0 * (1.0 - t)) as u8,
                            (60.0 + 160.0 * (1.0 - t)) as u8,
                            (120.0 + 135.0 * (1.0 - t)) as u8,
                        ];
                        if air {
                            pixel = [250, 220, 90];
                        }
                        break;
                    }
                    _ if air => {
                        pixel = [250, 220, 90];
                        break;
                    }
                    _ => {}
                }
            }
            if air && pixel == [20, 18, 18] {
                pixel = [250, 220, 90];
            }
            if (wx, wz) == door || (wx - window.0).pow(2) + (wz - window.1).pow(2) == 44 * 44 {
                pixel = [255, 0, 0];
            }
            above.extend(pixel);
            let marked = (SLAB_TOP + 1..FLOOR_Y).any(|y| c.cell(y) == Cell::Put(Material::Waymark));
            marks.extend(if marked {
                [255, 255, 255]
            } else {
                pixel.map(|v| v / 3)
            });
        }
    }
    write(
        &folder.join(format!("{name}_waymarks.png")),
        side,
        side,
        &marks,
    );
    write(
        &folder.join(format!("{name}_above.png")),
        side,
        side,
        &above,
    );
    for (pixels, y) in slices.iter().zip(SLICES) {
        write(
            &folder.join(format!("{name}_slice_y{y}.png")),
            side,
            side,
            pixels,
        );
    }
    let (kc, kr) = layout.cathedral;
    // a section through each eye toward the cathedral, 2 pixels a block
    for (i, &(ex, ez, _)) in layout.eyes.iter().enumerate() {
        let (dx, dz) = (kc[0] - ex, kc[2] - ez);
        let long = dx.hypot(dz);
        let (ux, uz) = (dx / long, dz / long);
        let line: Vec<(f32, f32)> = (-40..(long as i32 + 20))
            .map(|t| (ex + ux * t as f32, ez + uz * t as f32))
            .collect();
        section(
            folder,
            &format!("{name}_eye{i}"),
            shape,
            &line,
            (TOP, -345),
            2,
        );
    }
    // the cathedral along x and z, 3 pixels a block
    for (k, (ux, uz)) in [(1.0, 0.0), (0.0, 1.0)].into_iter().enumerate() {
        let span = kr as i32 * 2;
        let line: Vec<(f32, f32)> = (-span..span)
            .map(|t| (kc[0] + ux * t as f32, kc[2] + uz * t as f32))
            .collect();
        section(
            folder,
            &format!("{name}_cathedral{k}"),
            shape,
            &line,
            (-280, -352),
            3,
        );
    }
    // the passage's line unrolled, from 30 blocks into the last bell, 3 pixels a block
    let (lc, _) = layout.last_bell;
    let mut points = vec![(lc[0], lc[2])];
    points.extend(layout.passage.iter().copied());
    let mut line = Vec::new();
    for w in points.windows(2) {
        let ((ax, az), (bx, bz)) = (w[0], w[1]);
        let n = (bx - ax).hypot(bz - az).ceil() as i32;
        for k in 0..n {
            let t = k as f32 / n as f32;
            line.push((ax + t * (bx - ax), az + t * (bz - az)));
        }
    }
    let (wx, wz) = (window.0 as f32, window.1 as f32);
    let (ex, ez) = *line.last().expect("a line");
    for k in 0..30 {
        line.push((
            ex + (wx - ex) * k as f32 / 47.0,
            ez + (wz - ez) * k as f32 / 47.0,
        ));
    }
    section(
        folder,
        &format!("{name}_passage"),
        shape,
        &line,
        (-345, BOTTOM),
        3,
    );
}

/// A vertical section along `line`, from `rows.0` down to `rows.1`, `scale` pixels a block.
fn section(
    folder: &Path,
    name: &str,
    shape: &Shape,
    line: &[(f32, f32)],
    (top, bottom): (i32, i32),
    scale: usize,
) {
    let height = (top - bottom + 1) as usize;
    let width = line.len();
    let columns: Vec<_> = line
        .iter()
        .map(|&(x, z)| column(shape, x.round() as i32, z.round() as i32, GROUND))
        .collect();
    let mut pixels = Vec::with_capacity(width * height * 3 * scale * scale);
    for y in (bottom..=top).rev() {
        let row: Vec<[u8; 3]> = columns.iter().map(|c| colour(c.cell(y))).collect();
        for _ in 0..scale {
            for p in &row {
                for _ in 0..scale {
                    pixels.extend(p);
                }
            }
        }
    }
    write(
        &folder.join(format!("{name}.png")),
        width * scale,
        height * scale,
        &pixels,
    );
}

fn write(path: &Path, width: usize, height: usize, rgb: &[u8]) {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in rgb.chunks(width * 3) {
        raw.push(0);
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
    header.extend([8, 2, 0, 0, 0]);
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

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
