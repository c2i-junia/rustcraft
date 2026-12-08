//! Pictures of the deep under the Lagoon, drawn natively to look at its shape without the game:
//! vertical sections through la Fenêtre's centre and through the centre column, la Dalle's
//! underside seen from below, the lake seen from above, la Fenêtre's rim close up (slices and a
//! section through a bay), sections through each pillar, and views in perspective (a ray cast
//! through the cells, lit by the lake from below, in a green haze): the forest from la Dalle's
//! underside toward the rising fall, la Fenêtre from the hall, the cavern from its wall, the
//! hall. Written as PNG files to `$ABYSS_PREVIEW` (default `target/mods/abyss/preview-deep/`);
//! `ABYSS_PREVIEW_VIEWS=0` leaves the views in perspective out. It asserts nothing.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use common::{column, window_centre, Cell, Material, Shape, Site, LAKE_TOP, SLAB_BOTTOM, SLAB_TOP};

const GROUND: i32 = 76;
const SITE: Site = Site {
    x: 0,
    z: 0,
    phases: [1.0, 2.0],
    turn: 0.3,
};
/// The rows drawn: from over the hall down to the region's bottom.
const TOP: i32 = -330;
const BOTTOM: i32 = -816;

fn material(material: Material) -> [u8; 3] {
    use Material::*;
    match material {
        Stone(common::Stone::Slate) => [70, 76, 82],
        Stone(_) | Limestone => [150, 140, 120],
        Moss => [60, 104, 52],
        Grass => [70, 130, 60],
        Dirt => [96, 70, 50],
        Basalt => [48, 48, 56],
        PolishedBasalt => [84, 84, 96],
        HewnStone => [176, 170, 152],
        Gloomrock => [46, 52, 64],
        Water => [40, 110, 150],
        Falls => [200, 235, 255],
        UmbralLog => [44, 40, 30],
        JungleLog | OakLog => [80, 60, 34],
        UmbralLeaves => [18, 66, 38],
        JungleLeaves => [30, 100, 40],
        Leaves | OakLeaves => [40, 110, 56],
        Underturf => [28, 84, 46],
        HangingGrass | HangingFern => [50, 120, 70],
        Glowmoss => [90, 230, 170],
        LakeLight => [210, 255, 245],
        CrystalTeal | ClusterTeal => [80, 240, 230],
        CrystalAmber | ClusterAmber => [255, 180, 60],
        CrystalViolet | ClusterViolet => [180, 110, 255],
        GravityCrystal(_) => [255, 60, 200],
        Lantern => [255, 214, 90],
        LanternFruit => [255, 240, 140],
        Liana => [30, 150, 80],
        Chain => [30, 30, 36],
        TallGrass | Fern => [70, 140, 60],
        _ => [200, 200, 200],
    }
}

/// Whether a material gives light (drawn bright in the views).
fn glows(m: Material) -> bool {
    use Material::*;
    matches!(
        m,
        Glowmoss
            | LakeLight
            | CrystalTeal
            | CrystalAmber
            | CrystalViolet
            | GravityCrystal(_)
            | Lantern
            | LanternFruit
            | Falls
    )
}

fn colour(cell: Cell) -> [u8; 3] {
    match cell {
        Cell::Air => [12, 22, 18],
        // the engine's bedrock: never to be seen from the air
        Cell::Keep => [24, 20, 22],
        Cell::Dam | Cell::Pruned => [150, 105, 85],
        Cell::Put(m) | Cell::Face(m) | Cell::Fill(m) => material(m),
    }
}

fn main() {
    let folder = PathBuf::from(
        std::env::var("ABYSS_PREVIEW").unwrap_or_else(|_| "target/mods/abyss/preview-deep/".into()),
    );
    std::fs::create_dir_all(&folder).expect("create the preview folder");
    let shape = Shape::new(SITE, &|_, _| GROUND);
    let w = window_centre(&SITE);
    let towards = ((w.1 - SITE.z) as f32).atan2((w.0 - SITE.x) as f32);
    // sections through the centre column and la Fenêtre's centre
    section(
        &shape,
        &folder.join("section_through_window.png"),
        (SITE.x as f32, SITE.z as f32),
        towards,
        340,
    );
    section(
        &shape,
        &folder.join("section_across_window.png"),
        (w.0 as f32, w.1 as f32),
        towards + TAU / 4.0,
        340,
    );
    section(
        &shape,
        &folder.join("section_x.png"),
        (SITE.x as f32, SITE.z as f32),
        0.0,
        340,
    );
    section(
        &shape,
        &folder.join("section_z.png"),
        (SITE.x as f32, SITE.z as f32),
        TAU / 4.0,
        340,
    );
    plans(&shape, &folder);
    rim(&shape, &folder, w);
    pillars(&shape, &folder);
    if std::env::var("ABYSS_PREVIEW_VIEWS").as_deref() != Ok("0") {
        views(&shape, &folder, w);
    }
}

/// A vertical section through `(x, z)` along `angle`, `half` either way.
fn section(shape: &Shape, path: &Path, (x0, z0): (f32, f32), angle: f32, half: i32) {
    let width = (2 * half + 1) as usize;
    let height = (TOP - BOTTOM + 1) as usize;
    let mut pixels = vec![0u8; width * height * 3];
    for (i, t) in (-half..=half).enumerate() {
        let (x, z) = (
            (x0 + t as f32 * angle.cos()).round() as i32,
            (z0 + t as f32 * angle.sin()).round() as i32,
        );
        let c = column(shape, x, z, GROUND);
        for (j, y) in (BOTTOM..=TOP).rev().enumerate() {
            let at = (j * width + i) * 3;
            pixels[at..at + 3].copy_from_slice(&colour(c.cell(y)));
        }
    }
    write(path, width, height, &pixels);
}

/// La Dalle's underside and the forest seen from below (the first cell over the lake that is
/// not air), and the lake seen from above (the first cell under la Ligne de partage).
fn plans(shape: &Shape, folder: &Path) {
    let half = 330;
    let side = (2 * half + 1) as usize;
    let mut below = vec![0u8; side * side * 3];
    let mut above = vec![0u8; side * side * 3];
    for (j, z) in (-half..=half).enumerate() {
        for (i, x) in (-half..=half).enumerate() {
            let c = column(shape, SITE.x + x, SITE.z + z, GROUND);
            let at = (j * side + i) * 3;
            let up = (LAKE_TOP + 1..=SLAB_TOP)
                .find(|&y| !matches!(c.cell(y), Cell::Air | Cell::Put(Material::Falls)));
            let rgb = up.map_or([0, 0, 0], |y| {
                // darker the higher (the farther from a viewer under it)
                let shade = 1.0 - (y - LAKE_TOP) as f32 / (SLAB_TOP - LAKE_TOP) as f32 * 0.75;
                colour(c.cell(y)).map(|v| (v as f32 * shade.clamp(0.2, 1.0)) as u8)
            });
            below[at..at + 3].copy_from_slice(&rgb);
            let down = (BOTTOM..=-620).rev().find(|&y| c.cell(y) != Cell::Air);
            let rgb = down.map_or([0, 0, 0], |y| {
                let shade = 1.0 - (-620 - y) as f32 / 196.0 * 0.6;
                colour(c.cell(y)).map(|v| (v as f32 * shade.clamp(0.2, 1.0)) as u8)
            });
            above[at..at + 3].copy_from_slice(&rgb);
        }
    }
    write(
        &folder.join("plan_underside_from_below.png"),
        side,
        side,
        &below,
    );
    write(&folder.join("plan_lake_from_above.png"), side, side, &above);
}

/// La Fenêtre's rim: slices round it, and a section out through each bay, scaled up.
fn rim(shape: &Shape, folder: &Path, w: (i32, i32)) {
    let half = 50;
    let scale = 5;
    let side = (2 * half + 1) as usize;
    for y in [
        SLAB_TOP + 1,
        SLAB_TOP,
        SLAB_TOP - 4,
        SLAB_BOTTOM + 4,
        SLAB_BOTTOM,
        SLAB_BOTTOM - 1,
        SLAB_BOTTOM - 2,
    ] {
        let mut pixels = vec![0u8; side * side * 3];
        for (j, z) in (-half..=half).enumerate() {
            for (i, x) in (-half..=half).enumerate() {
                let c = column(shape, w.0 + x, w.1 + z, GROUND);
                let at = (j * side + i) * 3;
                pixels[at..at + 3].copy_from_slice(&colour(c.cell(y)));
            }
        }
        let (big, s) = upscale(&pixels, side, side, scale);
        write(&folder.join(format!("rim_slice_y{y}.png")), s.0, s.1, &big);
    }
    for (name, (ox, oz)) in [("east", (1, 0)), ("north", (0, -1))] {
        let (from, to) = (14, 46);
        let (lo, hi) = (SLAB_BOTTOM - 10, SLAB_TOP + 10);
        let width = (to - from + 1) as usize;
        let height = (hi - lo + 1) as usize;
        let mut pixels = vec![0u8; width * height * 3];
        for (i, t) in (from..=to).enumerate() {
            let c = column(shape, w.0 + t * ox, w.1 + t * oz, GROUND);
            for (j, y) in (lo..=hi).rev().enumerate() {
                let at = (j * width + i) * 3;
                pixels[at..at + 3].copy_from_slice(&colour(c.cell(y)));
            }
        }
        let (big, s) = upscale(&pixels, width, height, 14);
        write(&folder.join(format!("rim_bay_{name}.png")), s.0, s.1, &big);
    }
}

/// A section through each pillar, along x, found as the rock standing alone at y -650.
fn pillars(shape: &Shape, folder: &Path) {
    let mut found: Vec<(i32, i32)> = Vec::new();
    for x in (-250..=250).step_by(3) {
        for z in (-250..=250).step_by(3) {
            if found
                .iter()
                .any(|&(a, b)| (a - x).abs() < 60 && (b - z).abs() < 60)
            {
                continue;
            }
            if x * x + z * z > 235 * 235 {
                continue;
            }
            let c = column(shape, SITE.x + x, SITE.z + z, GROUND);
            if matches!(c.cell(-650), Cell::Face(_)) && c.cell(-650 + 1) != Cell::Air {
                // its middle: the middle of the run of rock along x
                let solid = |x: i32| {
                    matches!(
                        column(shape, SITE.x + x, SITE.z + z, GROUND).cell(-650),
                        Cell::Face(_)
                    )
                };
                let (mut a, mut b) = (x, x);
                while solid(a - 1) {
                    a -= 1;
                }
                while solid(b + 1) {
                    b += 1;
                }
                if b - a < 60 {
                    found.push(((a + b) / 2, z));
                }
            }
        }
    }
    for (n, &(x, z)) in found.iter().enumerate() {
        section(
            shape,
            &folder.join(format!("section_pillar_{n}.png")),
            ((SITE.x + x) as f32, (SITE.z + z) as f32),
            0.0,
            90,
        );
    }
}

fn upscale(pixels: &[u8], width: usize, height: usize, scale: usize) -> (Vec<u8>, (usize, usize)) {
    let (w, h) = (width * scale, height * scale);
    let mut out = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let from = ((y / scale) * width + x / scale) * 3;
            let to = (y * w + x) * 3;
            out[to..to + 3].copy_from_slice(&pixels[from..from + 3]);
        }
    }
    (out, (w, h))
}

/// The cells of the cavern and the hall, a byte each (0 for air, else a material's index + 1).
struct Grid {
    lo: [i32; 3],
    size: [usize; 3],
    cells: Vec<u8>,
    materials: Vec<Material>,
}

impl Grid {
    fn new(shape: &Shape) -> Self {
        let lo = [SITE.x - 304, -800, SITE.z - 304];
        let size = [609usize, 470, 609];
        let mut materials: Vec<Material> = Vec::new();
        let index = std::sync::Mutex::new(&mut materials);
        let mut cells = vec![0u8; size[0] * size[1] * size[2]];
        let rows: Vec<&mut [u8]> = cells.chunks_mut(size[1] * size[2]).collect();
        std::thread::scope(|scope| {
            let mut rows = rows.into_iter().enumerate().collect::<Vec<_>>();
            let per = rows.len().div_ceil(2);
            let mut parts = Vec::new();
            while !rows.is_empty() {
                let rest = rows.split_off(per.min(rows.len()));
                parts.push(std::mem::replace(&mut rows, rest));
            }
            for part in parts {
                let index = &index;
                scope.spawn(move || {
                    let mut local: Vec<(Material, u8)> = Vec::new();
                    for (i, row) in part {
                        let x = lo[0] + i as i32;
                        for k in 0..size[2] {
                            let z = lo[2] + k as i32;
                            let c = column(shape, x, z, GROUND);
                            for j in 0..size[1] {
                                let y = lo[1] + j as i32;
                                let m = match c.cell(y) {
                                    Cell::Air => continue,
                                    Cell::Keep => Material::Chain,
                                    Cell::Put(m) | Cell::Face(m) | Cell::Fill(m) => m,
                                    _ => Material::Limestone,
                                };
                                let id = match local.iter().find(|(l, _)| *l == m) {
                                    Some(&(_, id)) => id,
                                    None => {
                                        let mut all = index.lock().expect("the materials");
                                        let id = match all.iter().position(|&l| l == m) {
                                            Some(p) => p as u8 + 1,
                                            None => {
                                                all.push(m);
                                                all.len() as u8
                                            }
                                        };
                                        local.push((m, id));
                                        id
                                    }
                                };
                                row[k * size[1] + j] = id;
                            }
                        }
                    }
                });
            }
        });
        Self {
            lo,
            size,
            cells,
            materials,
        }
    }

    fn at(&self, p: [i32; 3]) -> Option<u8> {
        let i: [i64; 3] = std::array::from_fn(|k| (p[k] - self.lo[k]) as i64);
        if (0..3).any(|k| i[k] < 0 || i[k] >= self.size[k] as i64) {
            return None;
        }
        Some(
            self.cells
                [(i[0] as usize * self.size[2] + i[2] as usize) * self.size[1] + i[1] as usize],
        )
    }
}

/// A view: where from, toward what, which way is up on the picture, and its field of view.
struct View {
    name: &'static str,
    eye: [f32; 3],
    target: [f32; 3],
    up: [f32; 3],
    fov: f32,
}

fn views(shape: &Shape, folder: &Path, w: (i32, i32)) {
    let started = std::time::Instant::now();
    let grid = Grid::new(shape);
    eprintln!("the grid in {:?}", started.elapsed());
    let (wx, wz) = (w.0 as f32 + 0.5, w.1 as f32 + 0.5);
    let (cx, cz) = (SITE.x as f32, SITE.z as f32);
    let away = ((wx - cx).hypot(wz - cz)).max(1.0);
    let (ux, uz) = ((wx - cx) / away, (wz - cz) / away);
    // a body standing on la Dalle's underside at `(x, z)`: its eye 1.6 under its feet, the cell
    // under the first air from la Dalle's top down (so not under a crown or a fruit)
    let under = |x: f32, z: f32| -> f32 {
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        (-480..=SLAB_TOP)
            .rev()
            .find(|&y| grid.at([x, y, z]) == Some(0))
            .map_or(-440.0, |y| y as f32 + 1.0 - 1.6)
    };
    let (fx, fz) = (wx + 75.0 * ux, wz + 75.0 * uz);
    let (gx, gz) = (wx - 60.0 * uz + 40.0 * ux, wz + 60.0 * ux + 40.0 * uz);
    let (hx, hz) = (cx - 120.0 * uz, cz + 120.0 * ux);
    let views = [
        // standing on la Dalle's underside 75 out of la Fenêtre, toward the rising fall
        View {
            name: "view_forest_to_fall",
            eye: [fx, under(fx, fz), fz],
            target: [wx, -470.0, wz],
            up: [0.0, -1.0, 0.0],
            fov: 80.0,
        },
        View {
            name: "view_forest_wide",
            eye: [gx, under(gx, gz), gz],
            target: [cx - 120.0 * ux, -500.0, cz - 120.0 * uz],
            up: [0.0, -1.0, 0.0],
            fov: 85.0,
        },
        // from the forest out toward the wall rising to the lake
        View {
            name: "view_forest_to_wall",
            eye: [hx, under(hx, hz), hz],
            target: [cx - 290.0 * uz, -640.0, cz + 290.0 * ux],
            up: [0.0, -1.0, 0.0],
            fov: 85.0,
        },
        // from the hall's floor, down through la Fenêtre
        View {
            name: "view_window_from_hall",
            eye: [wx + 27.0, SLAB_TOP as f32 + 3.5, wz + 2.0],
            target: [wx - 4.0, -620.0, wz],
            up: [0.0, 1.0, 0.0],
            fov: 80.0,
        },
        View {
            name: "view_hall",
            eye: [wx - 38.0 * ux, SLAB_TOP as f32 + 3.0, wz - 38.0 * uz],
            target: [wx + 10.0 * ux, -372.0, wz + 10.0 * uz],
            up: [0.0, 1.0, 0.0],
            fov: 85.0,
        },
        // from high on the wall, across the cavern
        View {
            name: "view_cavern",
            eye: [cx - 250.0 * ux, -600.0, cz - 250.0 * uz],
            target: [wx, -520.0, wz],
            up: [0.0, 1.0, 0.0],
            fov: 90.0,
        },
        // from the lake, up at the forest
        View {
            name: "view_from_lake",
            eye: [cx - 80.0 * uz, LAKE_TOP as f32 + 6.0, cz + 80.0 * ux],
            target: [wx, -470.0, wz],
            up: [0.0, 1.0, 0.0],
            fov: 90.0,
        },
    ];
    for view in &views {
        let started = std::time::Instant::now();
        render(&grid, view, &folder.join(format!("{}.png", view.name)));
        eprintln!("{} in {:?}", view.name, started.elapsed());
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    a.map(|v| v / l)
}

fn render(grid: &Grid, view: &View, path: &Path) {
    let (width, height) = (960usize, 540usize);
    let forward = norm(sub(view.target, view.eye));
    let right = norm(cross(forward, view.up));
    let up = cross(right, forward);
    let tan = (view.fov.to_radians() / 2.0).tan();
    let mut pixels = vec![0u8; width * height * 3];
    let rows: Vec<&mut [u8]> = pixels.chunks_mut(width * 3).collect();
    std::thread::scope(|scope| {
        let mut rows: Vec<(usize, &mut [u8])> = rows.into_iter().enumerate().collect();
        let half = rows.len() / 2;
        let rest = rows.split_off(half);
        for part in [rows, rest] {
            scope.spawn(move || {
                for (j, row) in part {
                    for i in 0..width {
                        let u = (2.0 * (i as f32 + 0.5) / width as f32 - 1.0) * tan;
                        let v =
                            (1.0 - 2.0 * (j as f32 + 0.5) / height as f32) * tan * height as f32
                                / width as f32;
                        let d = norm([
                            forward[0] + u * right[0] + v * up[0],
                            forward[1] + u * right[1] + v * up[1],
                            forward[2] + u * right[2] + v * up[2],
                        ]);
                        let rgb = trace(grid, view.eye, d);
                        row[i * 3..i * 3 + 3].copy_from_slice(
                            &rgb.map(|c| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8),
                        );
                    }
                }
            });
        }
    });
    write(path, width, height, &pixels);
}

/// The colour seen along the ray from `eye` along `d`: the first cell it meets, lit by the lake
/// from below and an ambient light, its glow, in a green haze; through water, half of what is
/// behind.
fn trace(grid: &Grid, eye: [f32; 3], d: [f32; 3]) -> [f32; 3] {
    let haze = [0.05, 0.16, 0.12];
    let mut p = eye.map(|v| v.floor() as i32);
    let step: [i32; 3] = std::array::from_fn(|k| if d[k] > 0.0 { 1 } else { -1 });
    let delta: [f32; 3] = std::array::from_fn(|k| (1.0 / d[k].abs()).min(1e9));
    let mut next: [f32; 3] = std::array::from_fn(|k| {
        let edge = if d[k] > 0.0 {
            p[k] as f32 + 1.0 - eye[k]
        } else {
            eye[k] - p[k] as f32
        };
        edge * delta[k]
    });
    let mut t = 0.0;
    let mut face = 1usize;
    let mut through = 1.0f32;
    let mut out = [0.0f32; 3];
    for _ in 0..1600 {
        let Some(id) = grid.at(p) else { break };
        if id != 0 {
            let m = grid.materials[id as usize - 1];
            let base = material(m).map(|c| (c as f32 / 255.0).powf(2.2));
            let normal_y = if face == 1 { -(step[1] as f32) } else { 0.0 };
            let side = if face == 1 {
                1.0
            } else if face == 0 {
                0.8
            } else {
                0.7
            };
            // the lake's light from below, la Dalle's dark above, an ambient light
            let lit = if glows(m) {
                1.6
            } else {
                0.22 * side + 0.6 * (-normal_y).max(0.0) + 0.1 * normal_y.max(0.0)
            };
            let fog = 1.0 - (-t / 420.0f32).exp();
            let shade: [f32; 3] =
                std::array::from_fn(|k| base[k] * lit * (1.0 - fog) + haze[k] * fog);
            let thin = matches!(
                m,
                Material::Liana
                    | Material::HangingGrass
                    | Material::HangingFern
                    | Material::TallGrass
                    | Material::Fern
                    | Material::Chain
            );
            if thin {
                for k in 0..3 {
                    out[k] += shade[k] * through * 0.25;
                }
                through *= 0.75;
            } else if m == Material::Water && through > 0.3 {
                for k in 0..3 {
                    out[k] += shade[k] * through * 0.5;
                }
                through *= 0.5;
            } else {
                for k in 0..3 {
                    out[k] += shade[k] * through;
                }
                return out;
            }
        }
        face = if next[0] < next[1] && next[0] < next[2] {
            0
        } else if next[1] < next[2] {
            1
        } else {
            2
        };
        t = next[face];
        next[face] += delta[face];
        p[face] += step[face];
    }
    for k in 0..3 {
        out[k] += haze[k] * through;
    }
    out
}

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
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
