//! What the bots of Bed Wars know of the map (the gameplay's `bots.rs` moves them): the bridge
//! from the edge of a base to the middle island, the wool that covers a bed and where a bot
//! stands to lay each of it, where it stands to break an enemy bed, on each map. Pure: tested
//! natively.

use crate::maps::cell;
use crate::{protected, MapDef, BASE_FRONT, SURFACE_Y};

/// The most blocks of a bridge from a base to the middle: past it, no island was met.
const LONGEST_BRIDGE: i32 = 32;

/// The cells of the bridge of the base `t` of `map`, at the height of the islands' top, straight out of
/// the middle of its front toward the middle of the map: from the first cell past its edge to
/// the last before the middle island. A bot bridges along its own then along the enemy's, from
/// the middle outward.
pub fn bridge(map: &MapDef, t: usize) -> Vec<[i32; 3]> {
    let base = map.base(t);
    let mut cells = Vec::new();
    for a in (BASE_FRONT - LONGEST_BRIDGE..BASE_FRONT).rev() {
        let [x, z] = base.at(a, 0);
        if cell(map, x, SURFACE_Y, z).is_some() {
            break;
        }
        cells.push([x, SURFACE_Y, z]);
    }
    cells
}

/// The way of a bot of base `from` to base `to`, the cells to lay in the order it lays them:
/// its own bridge to the middle, then the enemy's from the middle out.
pub fn way(map: &MapDef, from: usize, to: usize) -> Vec<[i32; 3]> {
    let mut cells = bridge(map, from);
    cells.extend(bridge(map, to).into_iter().rev());
    cells
}

/// The wool that covers the bed of base `t`, in the order a bot lays it, each with the cell its
/// feet stand in to lay it: the six cells around the bed, from two cells out, then the two
/// over it, standing on the ring (from there its eyes see the top of the bed, against which the
/// block goes).
pub fn bed_cover(map: &MapDef, t: usize) -> Vec<([i32; 3], [i32; 3])> {
    let base = map.base(t);
    let y = SURFACE_Y + 1;
    let at = |a: i32, b: i32, y: i32| {
        let [x, z] = base.at(a, b);
        [x, y, z]
    };
    // the bed is at 3 and 4 out from the middle, on the middle line
    // two cells off, so that its body, stopped short of its cell, stays out of the one it fills
    let mut cover = vec![(at(2, 0, y), at(0, 0, y)), (at(5, 0, y), at(7, 0, y))];
    for a in [3, 4] {
        for b in [-1, 1] {
            cover.push((at(a, b, y), at(a, 3 * b, y)));
        }
    }
    for a in [3, 4] {
        cover.push((at(a, 0, y + 1), at(a, 1, y + 1)));
    }
    cover
}

/// Where a bot of another team stands to break the bed of base `t`: before its foot, on the
/// side of the middle, from where it reaches the bed through the wool over it.
pub fn bed_raid(map: &MapDef, t: usize) -> [i32; 3] {
    let [x, z] = map.base(t).at(1, 0);
    [x, SURFACE_Y + 1, z]
}

/// Where a bot of base `t` stands to buy: within reach of the shopkeeper, off the line of the
/// bed between the forge and the middle of the base.
pub fn shop_stand(map: &MapDef, t: usize) -> [i32; 3] {
    let [x, z] = map.base(t).at(2, -2);
    [x, SURFACE_Y + 1, z]
}

/// Whether a bot may lay a block in `cell`: the game keeps it free otherwise.
pub fn may_lay(map: &MapDef, cell: [i32; 3]) -> bool {
    !protected(map, cell)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAPS, TEAMS};

    fn solid(map: &MapDef, at: [i32; 3]) -> bool {
        cell(map, at[0], at[1], at[2]).is_some()
    }

    fn adjacent(a: [i32; 3], b: [i32; 3]) -> bool {
        (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() == 1
    }

    #[test]
    fn a_bridge_joins_the_edge_of_its_base_to_the_middle_island_over_the_void() {
        for map in &MAPS {
            for t in 0..TEAMS.len() {
                let base = map.base(t);
                let cells = bridge(map, t);
                // about twenty blocks of void between a base and the middle
                assert!(
                    (18..=26).contains(&cells.len()),
                    "{} base {t}: {} cells",
                    map.name,
                    cells.len()
                );
                let (first, last) = (cells[0], cells[cells.len() - 1]);
                assert_eq!(base.local(first[0], first[2]), [BASE_FRONT - 1, 0]);
                // the cell before the first is the base's edge
                let before = [first[0] + base.out[0], SURFACE_Y, first[2] + base.out[1]];
                assert!(solid(map, before));
                // the cell past the last is the middle island's
                let past = [last[0] - base.out[0], SURFACE_Y, last[2] - base.out[1]];
                assert!(solid(map, past));
                assert!(
                    past[0].abs() <= 16 && past[2].abs() <= 16,
                    "{past:?} in the middle"
                );
                for pair in cells.windows(2) {
                    assert!(adjacent(pair[0], pair[1]));
                }
                for &c in &cells {
                    assert!(!solid(map, c), "{c:?} is void");
                    assert!(may_lay(map, c), "{c:?} may take a block");
                    // and nothing hangs over it to stop a bot walking on it
                    for up in 1..=2 {
                        assert!(!solid(map, [c[0], c[1] + up, c[2]]));
                    }
                }
            }
        }
    }

    #[test]
    fn a_way_goes_out_of_one_base_and_into_another_through_the_middle() {
        for map in &MAPS {
            for from in 0..TEAMS.len() {
                for to in (0..TEAMS.len()).filter(|&to| to != from) {
                    let cells = way(map, from, to);
                    assert_eq!(cells.len(), bridge(map, from).len() + bridge(map, to).len());
                    let last = cells[cells.len() - 1];
                    let [a, b] = map.base(to).local(last[0], last[2]);
                    assert_eq!([a, b], [BASE_FRONT - 1, 0], "{from} to {to}");
                }
            }
        }
    }

    #[test]
    fn the_cover_of_a_bed_rings_it_and_tops_it_each_cell_laid_from_a_free_cell() {
        for map in &MAPS {
            let solid = |at| solid(map, at);
            for t in 0..TEAMS.len() {
                let bed = map.base(t).bed();
                let cover = bed_cover(map, t);
                assert_eq!(cover.len(), 8);
                for &(c, stand) in &cover {
                    assert!(!solid(c), "{} {c:?} is free on the map", map.name);
                    assert!(may_lay(map, c), "{c:?} may take a block");
                    assert!(!bed.contains(&c));
                    // next to the bed, at its height or over it
                    assert!(bed.iter().any(|&b| adjacent(b, c)), "{c:?} touches the bed");
                    // the cell stood in is free, on ground or on the ring, and not covered
                    assert!(
                        !solid(stand) && !solid([stand[0], stand[1] + 1, stand[2]]),
                        "{} {stand:?} is free",
                        map.name
                    );
                    let under = [stand[0], stand[1] - 1, stand[2]];
                    let on_ring = cover.iter().any(|&(other, _)| other == under);
                    assert!(solid(under) || on_ring, "{stand:?} stands on something");
                    assert!(cover.iter().all(|&(other, _)| other != stand));
                    let far = ((c[0] - stand[0]).pow(2)
                        + (c[1] - stand[1]).pow(2)
                        + (c[2] - stand[2]).pow(2)) as f32;
                    assert!(
                        far.sqrt() <= 2.0 || (far.sqrt() <= 3.0 && c[1] == stand[1]),
                        "{c:?} within reach of {stand:?}"
                    );
                }
                // the ring is laid before what stands on it
                for (i, &(_, stand)) in cover.iter().enumerate() {
                    let under = [stand[0], stand[1] - 1, stand[2]];
                    if let Some(j) = cover.iter().position(|&(c, _)| c == under) {
                        assert!(j < i);
                    }
                }
                let stand = shop_stand(map, t);
                assert!(!solid(stand) && !solid([stand[0], stand[1] + 1, stand[2]]));
                assert!(solid([stand[0], stand[1] - 1, stand[2]]));
                assert!(cover.iter().all(|&(c, s)| c != stand && s != stand));
                let shop = map.base(t).shop_feet();
                let far = ((stand[0] as f32 + 0.5 - shop[0]).powi(2)
                    + (stand[2] as f32 + 0.5 - shop[2]).powi(2))
                .sqrt();
                assert!(far < 5.0, "{far} from the shopkeeper");
                let raid = bed_raid(map, t);
                assert!(!solid(raid) && !solid([raid[0], raid[1] + 1, raid[2]]));
                assert!(solid([raid[0], raid[1] - 1, raid[2]]));
            }
        }
    }
}
