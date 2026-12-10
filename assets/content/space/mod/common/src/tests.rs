use super::*;

const SEEDS: [u64; 4] = [0, 7, 42, 0xDEAD_BEEF];

/// The materials of the chunk at `chunk`, by the index of the cell.
fn chunk_of(space: &Space, chunk: [i32; 3]) -> Vec<Option<Material>> {
    let mut cells = vec![None; 4096];
    let any = space.fill_chunk(chunk, &mut |index, material| cells[index] = Some(material));
    assert_eq!(any, cells.iter().any(Option::is_some), "{chunk:?}");
    cells
}

/// The chunk that holds the cell `cell`.
fn chunk_at(cell: [i32; 3]) -> [i32; 3] {
    cell.map(|c| c.div_euclid(16))
}

/// The cell of the world of the index `index` of the chunk `chunk`.
fn cell_of(chunk: [i32; 3], index: usize) -> [i32; 3] {
    let local = [index / 256, index / 16 % 16, index % 16].map(|c| c as i32);
    [0, 1, 2].map(|i| chunk[i] * 16 + local[i])
}

#[test]
fn the_same_seed_gives_the_same_pale_and_asteroids() {
    for seed in SEEDS {
        let (one, two) = (Space::new(seed), Space::new(seed));
        assert_eq!(one.pale.centre, two.pale.centre);
        let pale = one.pale.centre;
        let around_pale = [
            [pale[0], pale[1] + HALF as i32, pale[2]],
            [pale[0] + HALF as i32 - 2, pale[1], pale[2] + 40],
        ];
        let band = [[0, 3000, 0], [5000, 6000, -7000], [-123_456, 2500, 98_765]];
        for cell in around_pale.into_iter().chain(band) {
            let chunk = chunk_at(cell);
            assert_eq!(
                chunk_of(&one, chunk),
                chunk_of(&two, chunk),
                "{seed} {chunk:?}"
            );
        }
        for cx in -5..5 {
            for cy in 50..60 {
                let cell = [cx, cy, 3];
                assert_eq!(one.asteroid(cell), two.asteroid(cell));
            }
        }
    }
    let centres: Vec<[i32; 3]> = SEEDS.iter().map(|&s| Pale::new(s).centre).collect();
    assert!(centres.windows(2).any(|w| w[0] != w[1]), "{centres:?}");
}

#[test]
fn the_pale_hangs_high_over_the_spawn_but_not_over_it() {
    for seed in SEEDS {
        let pale = Pale::new(seed);
        let across = ((pale.centre[0] as f32).powi(2) + (pale.centre[2] as f32).powi(2)).sqrt();
        assert!((across - DISTANCE as f32).abs() <= 1.0, "{seed}: {across}");
        // the spawn's column is out of its box: one sees it in the sky, not at the zenith
        assert!(across > HALF * 2.0, "{seed}");
        assert!(pale.cell_box().0[1] > VOID_BOTTOM, "{seed}");
    }
}

#[test]
fn no_asteroid_comes_within_the_pales_field() {
    for seed in SEEDS {
        let space = Space::new(seed);
        let pale = &space.pale;
        let reach = pale.reach().ceil() as i32 + 2 * CELL;
        let low = pale.centre.map(|c| (c - reach).div_euclid(CELL));
        let high = pale.centre.map(|c| (c + reach).div_euclid(CELL));
        let mut seen = 0;
        for cx in low[0]..=high[0] {
            for cy in low[1]..=high[1] {
                for cz in low[2]..=high[2] {
                    let Some(asteroid) = space.asteroid([cx, cy, cz]) else {
                        continue;
                    };
                    seen += 1;
                    let (a, b) = asteroid.cell_box();
                    let nearest = [0, 1, 2]
                        .map(|i| (pale.centre[i].clamp(a[i], b[i]) - pale.centre[i]) as f32);
                    assert!(
                        pale.norm(nearest) > pale.reach(),
                        "{seed}: an asteroid at {:?} in the field",
                        asteroid.centre
                    );
                }
            }
        }
        assert!(seen > 0, "{seed}: asteroids around the field");
    }
}

#[test]
fn nothing_is_generated_under_the_fade() {
    for seed in SEEDS {
        let space = Space::new(seed);
        for (low, _) in space.regions() {
            assert!(low[1] >= FADE_BOTTOM, "{seed}: {low:?}");
        }
        let pale = space.pale.centre;
        for column in [[0, 0], [pale[0], pale[2]], [-40_000, 12_345]] {
            for cy in -8..FADE_BOTTOM.div_euclid(16) {
                let chunk = chunk_at([column[0], cy * 16, column[1]]);
                assert!(chunk_of(&space, chunk).iter().all(Option::is_none));
            }
        }
    }
}

#[test]
fn a_chunk_of_the_band_far_from_any_asteroid_is_empty_and_one_with_an_asteroid_is_not() {
    let space = Space::new(42);
    let (mut empty, mut full) = (None, None);
    'search: for cx in 0..40 {
        for cy in (BAND_BOTTOM / CELL + 1)..(BAND_TOP / CELL - 1) {
            let cell = [cx * 3, cy, 17];
            let around = (-1..=1).all(|dx| {
                (-1..=1).all(|dy| {
                    (-1..=1).all(|dz| {
                        space
                            .asteroid([cell[0] + dx, cell[1] + dy, cell[2] + dz])
                            .is_none()
                    })
                })
            });
            if around && empty.is_none() {
                empty = Some(cell.map(|c| c * CELL + CELL / 2));
            }
            if let (Some(asteroid), None) = (space.asteroid(cell), full) {
                full = Some(asteroid.centre);
            }
            if empty.is_some() && full.is_some() {
                break 'search;
            }
        }
    }
    let empty = empty.expect("a cell of the band with no asteroid around it");
    let full = full.expect("an asteroid in the band");
    let mut called = false;
    assert!(!space.fill_chunk(chunk_at(empty), &mut |_, _| called = true));
    assert!(!called);
    let cells = chunk_of(&space, chunk_at(full));
    assert!(
        cells.iter().any(Option::is_some),
        "the asteroid at {full:?}"
    );
}

#[test]
fn the_pales_heart_is_solid_and_its_top_is_regolith() {
    for seed in SEEDS {
        let space = Space::new(seed);
        let pale = &space.pale;
        assert!(matches!(
            pale.material_at(pale.centre),
            Some(Material::Anorthosite | Material::MeteoricIron)
        ));
        let (mut regolith, mut columns) = (0, 0);
        let span = (0.6 * HALF) as i32;
        for u in (-span..=span).step_by(9) {
            for v in (-span..=span).step_by(9) {
                let (x, z) = (pale.centre[0] + u, pale.centre[2] + v);
                let top = pale.cell_box().1[1];
                let surface = (pale.centre[1]..=top)
                    .rev()
                    .find_map(|y| pale.material_at([x, y, z]))
                    .expect("a column of the top face");
                columns += 1;
                match surface {
                    Material::Regolith => regolith += 1,
                    Material::Ice | Material::Crystal(_) => {}
                    other => panic!("{seed}: {other:?} on top at {x} {z}"),
                }
            }
        }
        assert!(2 * regolith > columns, "{seed}: {regolith} of {columns}");
    }
}

#[test]
fn the_bodys_cells_are_the_generated_cells_but_in_the_craters() {
    // points of the surface: the faces' middles and the flat of the faces, the edges, the corners
    let mut directions: Vec<[f32; 3]> = Vec::new();
    for a in [-1.0f32, 0.0, 1.0] {
        for b in [-1.0f32, 0.0, 1.0] {
            for c in [-1.0f32, -0.3, 0.0, 0.4, 1.0] {
                directions.push([a, c, b]);
                directions.push([c, a, b]);
            }
        }
    }
    for seed in [7, 42] {
        let space = Space::new(seed);
        let pale = &space.pale;
        let (mut bowls, mut rims) = (0, 0);
        let mut chunks = std::collections::BTreeSet::new();
        for d in &directions {
            let length = pale.norm(*d);
            if length == 0.0 {
                continue;
            }
            let at = [0, 1, 2].map(|i| pale.centre[i] + (d[i] / length * HALF).round() as i32);
            let chunk = chunk_at(at);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    chunks.insert([chunk[0] + dx, chunk[1] + dy, chunk[2]]);
                }
            }
        }
        for chunk in chunks {
            for (index, material) in chunk_of(&space, chunk).into_iter().enumerate() {
                let cell = cell_of(chunk, index);
                let off = [0, 1, 2].map(|i| cell[i] - pale.centre[i]);
                let held = pale.holds_cell(off);
                if held == material.is_some() {
                    continue;
                }
                assert!(
                    pale.in_crater(off),
                    "{seed}: {cell:?} held {held} but {material:?}, out of every crater"
                );
                if held {
                    bowls += 1;
                } else {
                    rims += 1;
                    let norm = pale.norm(off.map(|c| c as f32));
                    assert!(
                        norm < HALF + pale::RIM_ABOVE as f32,
                        "{seed}: {cell:?} far out"
                    );
                }
            }
        }
        assert!(
            bowls > 0 && rims > 0,
            "{seed}: craters cut in and rims raised"
        );
    }
}

#[test]
fn every_crystal_faces_a_block_that_holds_it() {
    for seed in SEEDS {
        let pale = Pale::new(seed);
        let crystals: Vec<_> = pale.crystals().collect();
        assert!(!crystals.is_empty(), "{seed}: crystals in the crater walls");
        for (off, way) in crystals {
            let cell = [0, 1, 2].map(|i| pale.centre[i] + off[i]);
            assert_eq!(pale.material_at(cell), Some(Material::Crystal(way)));
            let step = way.step();
            let holder = [0, 1, 2].map(|i| cell[i] + step[i]);
            assert!(
                matches!(pale.material_at(holder), Some(m) if !matches!(m, Material::Crystal(_))),
                "{seed}: the crystal at {cell:?} faces {way:?} and nothing"
            );
        }
    }
}
