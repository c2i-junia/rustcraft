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

fn balls(space: &Space) -> [(&'static str, Ball); 3] {
    [
        ("pale", space.pale.ball),
        ("rouille", space.rouille.ball),
        ("givre", space.givre.ball),
    ]
}

/// Ways all around a ball, the six of the axes first.
fn ways() -> Vec<[f32; 3]> {
    let mut ways = vec![
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    ways.extend((0..60).map(|k| hash::way(9, 9, [k, 0])));
    ways
}

/// The materials met from over `ball` down toward its middle along `way`, the air first.
fn bore(space: &Space, ball: Ball, way: [f32; 3]) -> Vec<Option<Material>> {
    let mut chunks = std::collections::BTreeMap::new();
    (0..60)
        .map(|down| {
            let far = ball.radius + RELIEF - down as f32;
            let cell = [0, 1, 2].map(|i| ball.centre[i] + (way[i] * far).round() as i32);
            let chunk = chunk_at(cell);
            let cells = chunks
                .entry(chunk)
                .or_insert_with(|| chunk_of(space, chunk));
            let local = cell.map(|c| c.rem_euclid(16) as usize);
            cells[cell_index(local[0], local[1], local[2])]
        })
        .collect()
}

#[test]
fn the_same_seed_gives_the_same_space_and_another_seed_another() {
    for seed in SEEDS {
        let (one, two) = (Space::new(seed), Space::new(seed));
        for (id, ball) in balls(&one) {
            let top = [
                ball.centre[0],
                ball.centre[1] + ball.radius as i32 - 2,
                ball.centre[2] + 30,
            ];
            let chunk = chunk_at(top);
            assert_eq!(chunk_of(&one, chunk), chunk_of(&two, chunk), "{seed} {id}");
        }
    }
    let centres: Vec<[i32; 3]> = SEEDS.iter().map(|&s| Pale::new(s).ball.centre).collect();
    assert!(centres.windows(2).any(|w| w[0] != w[1]), "{centres:?}");
}

#[test]
fn every_planet_is_a_ball_with_solid_ground_all_around() {
    let space = Space::new(42);
    for (id, ball) in balls(&space) {
        for way in ways() {
            let bored = bore(&space, ball, way);
            assert_eq!(
                bored[0], None,
                "{id}: nothing over its relief toward {way:?}"
            );
            let ground = bored.iter().position(Option::is_some);
            let height = RELIEF - ground.unwrap_or_else(|| panic!("{id}: no ground")) as f32;
            assert!(height > -(ball::CORE), "{id}: {height} toward {way:?}");
            assert!(bored.last().unwrap().is_some(), "{id}: a hollow heart");
        }
    }
}

#[test]
fn the_relief_of_every_planet_stays_within_the_engines() {
    // the engine flies ships over a planet without waiting for the chunks past its relief: the
    // outermost shell must be empty, all around
    for seed in [7, 42] {
        let space = Space::new(seed);
        for (id, ball) in balls(&space) {
            for k in 0..400 {
                let way = hash::way(3, 5, [k, 0]);
                let far = ball.radius + RELIEF - 0.6;
                let off = way.map(|c| (c * far).round() as i32);
                let material = match id {
                    "pale" => space.pale.material_at(off),
                    "rouille" => space.rouille.material(Spot::at(off)),
                    _ => space.givre.material_at(off),
                };
                assert_eq!(material, None, "{seed} {id}: {off:?}");
            }
        }
    }
}

#[test]
fn the_ground_of_each_planet_is_its_own_and_varies() {
    let space = Space::new(42);
    let skins = [
        vec![Material::Regolith, Material::DarkRock],
        vec![Material::RustDust],
        vec![Material::Snow, Material::FrostIce],
    ];
    for ((id, ball), skin) in balls(&space).into_iter().zip(skins) {
        let mut heights = std::collections::BTreeSet::new();
        let (mut own, mut bores) = (0, 0);
        for way in ways() {
            let bored = bore(&space, ball, way);
            let ground = bored.iter().position(Option::is_some).expect("ground");
            heights.insert(ground);
            bores += 1;
            own += usize::from(skin.contains(&bored[ground].unwrap()));
        }
        assert!(2 * own > bores, "{id}: {own} of {bores}");
        assert!(heights.len() > 3, "{id}: as flat as a ball: {heights:?}");
    }
}

#[test]
fn no_asteroid_leaves_the_ring_and_there_are_many() {
    for seed in SEEDS {
        let (low, high) = belt_box();
        let mut seen = 0;
        // a slice of the ring over the spawn, and one beside the Earth
        for (cx, cy) in [(-8..8, 290..312), (76..94, 210..226)] {
            for x in cx {
                for y in cy.clone() {
                    for z in low[2].div_euclid(CELL)..=high[2].div_euclid(CELL) {
                        let Some(asteroid) = asteroid_in(seed, [x, y, z]) else {
                            continue;
                        };
                        seen += 1;
                        let (a, b) = asteroid.cell_box();
                        for corner in [a, b, [a[0], b[1], a[2]], [b[0], a[1], b[2]]] {
                            let from = [0, 1, 2].map(|i| (corner[i] - EARTH[i]) as f32);
                            let out = (from[0] * from[0] + from[1] * from[1]).sqrt();
                            assert!((BELT_INNER..=BELT_OUTER).contains(&out), "{seed}: {out}");
                            assert!(from[2].abs() <= BELT_HALF_WIDTH, "{seed}: {from:?}");
                        }
                    }
                }
            }
        }
        assert!(seen > 0, "{seed}: an empty ring");
    }
}

#[test]
fn a_chunk_with_an_asteroid_is_filled_and_the_world_never_is() {
    let space = Space::new(42);
    let asteroid = (290..312)
        .find_map(|y| asteroid_in(space.seed, [0, y, 0]))
        .or_else(|| (290..312).find_map(|y| asteroid_in(space.seed, [1, y, 1])))
        .expect("an asteroid over the spawn");
    let cells = chunk_of(&space, chunk_at(asteroid.centre));
    assert!(cells.iter().any(Option::is_some), "{asteroid:?}");
    for (low, _) in space.regions() {
        assert!(low[1] > CEILING, "{low:?} reaches the world");
    }
    let pale = space.pale.ball.centre;
    for column in [[0, 0], [pale[0], pale[2]], [-40_000, 12_345]] {
        for y in (-128..CEILING).step_by(16) {
            let chunk = chunk_at([column[0], y, column[1]]);
            assert!(chunk_of(&space, chunk).iter().all(Option::is_none));
        }
    }
}

#[test]
fn the_pales_cells_are_its_balls_but_where_it_is_dug() {
    for seed in [7, 42] {
        let space = Space::new(seed);
        let pale = &space.pale;
        let (mut bowls, mut rims) = (0, 0);
        for way in ways() {
            let at =
                [0, 1, 2].map(|i| pale.ball.centre[i] + (way[i] * pale::RADIUS).round() as i32);
            let chunk = chunk_at(at);
            for (index, material) in chunk_of(&space, chunk).into_iter().enumerate() {
                let cell = cell_of(chunk, index);
                let off = [0, 1, 2].map(|i| cell[i] - pale.ball.centre[i]);
                let held = pale.ball.holds_cell(off);
                if held == material.is_some() {
                    continue;
                }
                assert!(
                    pale.is_dug(off),
                    "{seed}: {cell:?} held {held} but {material:?}, on untouched ground"
                );
                if held {
                    bowls += 1;
                } else {
                    rims += 1;
                }
            }
        }
        assert!(bowls > 0 && rims > 0, "{seed}: bowls {bowls}, rims {rims}");
    }
}

#[test]
fn every_crystal_faces_a_block_that_holds_it() {
    for seed in SEEDS {
        let pale = Pale::new(seed);
        let crystals: Vec<_> = pale.crystals().collect();
        assert!(!crystals.is_empty(), "{seed}: crystals in the crater walls");
        for (off, way) in crystals {
            assert_eq!(pale.material_at(off), Some(Material::Crystal(way)));
            let step = way.step();
            let holder = [0, 1, 2].map(|i| off[i] + step[i]);
            assert!(
                matches!(pale.material_at(holder), Some(m) if !matches!(m, Material::Crystal(_))),
                "{seed}: the crystal at {off:?} faces {way:?} and nothing"
            );
        }
    }
}
