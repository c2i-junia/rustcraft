//! Trees as data: the shapes of trees the content files describe (`trees.ron`), which a biome's
//! flora grows as `Tree::Shape` beside the shapes the Classic set knows by name. The server's
//! generation grows them (`generation::trees`); this says what a shape is, which leaves its crown
//! may hold, and how far its largest tree may reach, which must stay within the bounds the
//! generation reads the structures of a chunk in.
//!
//! Positions are relative to the root of the tree, the block above the surface of its column,
//! and to the top log of its trunk for a crown: `k` is a layer, 0 the layer of the top log.

use serde::{Deserialize, Serialize};

use crate::world::BlockId;

/// How far along x or z a block of a tree may lie from the column it is rooted on: the margin of
/// columns the generation reads around each chunk (the server's `STRUCTURE_MARGIN`).
pub const TREE_REACH: i32 = 3;

/// How high above the surface of its column a block of a tree may stand: what the generation
/// leaves above the highest surface for the structures (the server's `STRUCTURE_HEIGHT`).
pub const TREE_HEIGHT: i32 = 27;

/// How far under its root a trunk two logs wide starts, so that it reaches down to the lower of
/// its four columns: the ground outranks its logs where there is ground.
pub const WIDE_TRUNK_SINK: i32 = 3;

/// The most fronds of a palm, one per direction around its top.
pub const MOST_FRONDS: i32 = 8;

/// The shape of a kind of tree, named by its key (`rustcraft:spruce`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeShape {
    pub key: String,
    pub log: BlockId,
    pub leaves: BlockId,
    /// How many logs its trunk has from the root up, both ends included.
    pub trunk: (i32, i32),
    /// Whether its trunk is 2 × 2 logs, from its root on the `-x -z` corner, rather than 1.
    pub wide: bool,
    /// How far, along x or z, the top of its trunk may lean from its root: the trunk bends
    /// toward one of the eight directions, more and more toward its top. 0 for a straight one.
    pub lean: i32,
    pub branches: Branches,
    pub crown: Crown,
}

/// The branches of a tree: logs going out of the trunk and up, one block every two, with a
/// blob of leaves at their tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Branches {
    /// How many, both ends included: `(0, 0)` for none.
    pub count: (i32, i32),
    /// How many logs long each is, both ends included.
    pub length: (i32, i32),
    /// The layers above the root they start from, both ends included, cut to the top of the
    /// trunk.
    pub height: (i32, i32),
    /// The radius of the blob of leaves at the tip of each: 0 for none.
    pub tip: i32,
}

/// The crown of a tree, around the top log of its trunk: rings of leaves of a radius each, a
/// ring of radius 0 being the trunk's column (its four for a wide trunk).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Crown {
    /// A round crown (oak, birch, maple): `height` layers from one above the top log down,
    /// widest in the middle.
    Blob { radius: i32, height: i32 },
    /// A conifer (spruce, larch): `height` rings from a tip above the top log down, wider and
    /// wider, every other one narrower than the one below it.
    Layers { radius: i32, height: i32 },
    /// An umbrella (acacia, dark oak): `height` layers from the top log up, the lowest the
    /// widest, each one narrower.
    Flat { radius: i32, height: i32 },
    /// A willow: a round crown as `Blob`, from the outer ring of whose lowest layer strands of
    /// leaves hang down, up to `hang` long.
    Drooping { radius: i32, height: i32, hang: i32 },
    /// A palm: a leaf above the top log, and `fronds` fronds going out from it toward as many of
    /// the eight directions, `length` long, that bend down along their outer half.
    Palm { fronds: i32, length: i32 },
    /// A cypress: a narrow column of `height` layers from a tip above the top log down,
    /// `radius` wide, its lowest ring a column narrower when it is wider than 1.
    Column { radius: i32, height: i32 },
}

/// Whether the column `(dx, dz)` from the trunk lies in a ring of leaves of radius `radius`
/// around it, for a trunk 2 wide if `wide`: the ring is then stretched by one column toward `+x`
/// and `+z`, over the four columns of the trunk.
pub fn in_ring(dx: i32, dz: i32, radius: f32, wide: bool) -> bool {
    let stretch = |d: i32| if wide && d >= 1 { d - 1 } else { d };
    let (fx, fz) = (stretch(dx) as f32, stretch(dz) as f32);
    fx * fx + fz * fz <= radius * radius + 0.8 * radius
}

/// How far, along x or z, the columns of a ring of radius `radius` reach from the trunk.
fn ring_reach(radius: f32, wide: bool) -> i32 {
    let reach = (0..)
        .take_while(|&d| in_ring(d, 0, radius, false))
        .last()
        .unwrap_or(0);
    reach + i32::from(wide)
}

impl Crown {
    /// The rings of leaves of the crown as `(k, radius)`, the layer above the top log of the
    /// trunk and the radius there; none for a palm, whose fronds are no rings.
    pub fn rings(&self) -> Vec<(i32, f32)> {
        match *self {
            Crown::Blob { radius, height } | Crown::Drooping { radius, height, .. } => {
                // an ellipsoid from 2 - height to 1, its ends cut where they are not too narrow
                let middle = (3 - height) as f32 / 2.0;
                let half = height as f32 / 2.0 + 0.5;
                (2 - height..=1)
                    .map(|k| {
                        let along = (k as f32 - middle) / half;
                        (k, radius as f32 * (1.0 - along * along).max(0.0).sqrt())
                    })
                    .collect()
            }
            Crown::Layers { radius, height } => (0..height)
                .map(|from_top| {
                    let full = if height == 1 {
                        radius
                    } else {
                        (radius * from_top + height - 2) / (height - 1)
                    };
                    // counted from the lowest, which is whole, and never the tip
                    let from_bottom = height - 1 - from_top;
                    let narrower = from_top > 0 && from_bottom % 2 == 1 && full >= 2;
                    let ring = if narrower { full - 1 } else { full };
                    (1 - from_top, ring as f32)
                })
                .collect(),
            Crown::Flat { radius, height } => (0..height)
                .map(|k| (k, (radius - k).max(1) as f32))
                .collect(),
            Crown::Column { radius, height } => (2 - height..=1)
                .map(|k| {
                    let ring = if k == 1 {
                        0
                    } else if k == 2 - height && radius > 1 {
                        radius - 1
                    } else {
                        radius
                    };
                    (k, ring as f32)
                })
                .collect(),
            Crown::Palm { .. } => Vec::new(),
        }
    }

    /// The highest layer of the crown above the top log.
    fn top(&self) -> i32 {
        match *self {
            Crown::Flat { height, .. } => height - 1,
            _ => 1,
        }
    }

    /// How far, along x or z, the crown reaches from the trunk.
    fn reach(&self, wide: bool) -> i32 {
        match *self {
            Crown::Palm { length, .. } => length + i32::from(wide),
            _ => self
                .rings()
                .iter()
                .map(|&(_, radius)| ring_reach(radius, wide))
                .max()
                .unwrap_or(0),
        }
    }
}

impl TreeShape {
    /// How far, along x or z, a block of its largest tree may lie from its root's column.
    pub fn reach(&self) -> i32 {
        let crown = self.crown.reach(self.wide);
        let branches = if self.branches.count.1 > 0 {
            self.branches.length.1 + self.branches.tip + i32::from(self.wide)
        } else {
            0
        };
        self.lean + crown.max(branches)
    }

    /// How high above the surface of its column a block of its tallest tree may stand.
    pub fn height(&self) -> i32 {
        let top_log = self.trunk.1 - 1;
        let crown = top_log + self.crown.top();
        let branches = if self.branches.count.1 > 0 {
            let start = self.branches.height.1.min(top_log);
            start + self.branches.length.1 / 2 + self.branches.tip
        } else {
            0
        };
        // the root is the block above the surface
        crown.max(branches) + 1
    }

    /// What is wrong with the shape, if anything: a size out of its range, or a tree that could
    /// grow out of the bounds of the structures (`TREE_REACH`, `TREE_HEIGHT`).
    pub fn flaw(&self) -> Option<String> {
        let range = |field: &str, (low, high): (i32, i32), least: i32| {
            (low < least || low > high)
                .then(|| format!("{field}: ({low}, {high}) is not {least} or more, lowest first"))
        };
        let at_least = |field: &str, value: i32, least: i32| {
            (value < least).then(|| format!("{field}: {value} is not {least} or more"))
        };
        let branches = &self.branches;
        let crown = match self.crown {
            Crown::Blob { radius, height }
            | Crown::Layers { radius, height }
            | Crown::Flat { radius, height }
            | Crown::Column { radius, height } => {
                at_least("crown: radius", radius, 0).or(at_least("crown: height", height, 1))
            }
            Crown::Drooping {
                radius,
                height,
                hang,
            } => at_least("crown: radius", radius, 0)
                .or(at_least("crown: height", height, 1))
                .or(at_least("crown: hang", hang, 0)),
            Crown::Palm { fronds, length } => {
                let fronds = (!(1..=MOST_FRONDS).contains(&fronds))
                    .then(|| format!("crown: fronds: {fronds} is not within 1 and {MOST_FRONDS}"));
                at_least("crown: length", length, 1).or(fronds)
            }
        };
        let flaw = range("trunk", self.trunk, 1)
            .or(at_least("lean", self.lean, 0))
            .or(range("branches: count", branches.count, 0))
            .or(range("branches: length", branches.length, 1).filter(|_| branches.count.1 > 0))
            .or(range("branches: height", branches.height, 0))
            .or(at_least("branches: tip", branches.tip, 0))
            .or(crown);
        if flaw.is_some() {
            return flaw;
        }
        let (reach, height) = (self.reach(), self.height());
        if reach > TREE_REACH {
            return Some(format!(
                "its largest tree reaches {reach} columns from its root, more than the \
                 {TREE_REACH} the generation reads around a chunk"
            ));
        }
        if height > TREE_HEIGHT {
            return Some(format!(
                "its tallest tree stands {height} blocks above the ground, more than the \
                 {TREE_HEIGHT} the generation leaves for structures"
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(crown: Crown) -> TreeShape {
        TreeShape {
            key: "test:tree".into(),
            log: BlockId::OakLog,
            leaves: BlockId::OakLeaves,
            trunk: (4, 6),
            wide: false,
            lean: 0,
            branches: Branches::default(),
            crown,
        }
    }

    #[test]
    fn a_ring_of_radius_zero_is_the_trunk() {
        assert!(in_ring(0, 0, 0.0, false));
        assert!(!in_ring(1, 0, 0.0, false));
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            assert!(in_ring(dx, dz, 0.0, true), "{dx} {dz}");
        }
        assert!(!in_ring(-1, 0, 0.0, true));
        assert!(!in_ring(2, 0, 0.0, true));
    }

    #[test]
    fn a_wide_ring_is_the_narrow_one_stretched_over_the_trunk() {
        for radius in [1.0, 2.0, 2.5, 3.0] {
            for d in -4..=4 {
                for e in -4..=4 {
                    let narrow = in_ring(d, e, radius, false);
                    let shift = |v: i32| if v > 0 { v + 1 } else { v };
                    assert_eq!(in_ring(shift(d), shift(e), radius, true), narrow);
                }
            }
            assert_eq!(ring_reach(radius, true), ring_reach(radius, false) + 1);
        }
    }

    #[test]
    fn the_reach_and_height_grow_with_the_shape() {
        let small = shape(Crown::Blob {
            radius: 1,
            height: 3,
        });
        let wider = shape(Crown::Blob {
            radius: 2,
            height: 3,
        });
        assert!(wider.reach() > small.reach());
        let leaning = TreeShape {
            lean: 1,
            ..wider.clone()
        };
        assert_eq!(leaning.reach(), wider.reach() + 1);
        let wide = TreeShape {
            wide: true,
            ..wider.clone()
        };
        assert_eq!(wide.reach(), wider.reach() + 1);
        let taller = TreeShape {
            trunk: (4, 9),
            ..wider.clone()
        };
        assert!(taller.height() > wider.height());
        let flat = shape(Crown::Flat {
            radius: 2,
            height: 3,
        });
        assert!(
            flat.height()
                > shape(Crown::Flat {
                    radius: 2,
                    height: 1
                })
                .height()
        );
    }

    #[test]
    fn a_conifer_widens_downward_every_other_ring_narrower() {
        let rings = Crown::Layers {
            radius: 3,
            height: 8,
        }
        .rings();
        // from the tip down
        assert_eq!(rings[0], (1, 0.0));
        assert!(rings.windows(2).all(|pair| pair[1].0 == pair[0].0 - 1));
        assert_eq!(rings.last().unwrap().1, 3.0);
        assert!(rings.iter().all(|&(_, radius)| radius <= 3.0));
        let narrower = rings.windows(2).filter(|pair| pair[1].1 < pair[0].1);
        assert!(narrower.count() >= 2, "{rings:?}");
    }

    #[test]
    fn a_shape_out_of_its_bounds_is_flawed() {
        assert_eq!(
            shape(Crown::Blob {
                radius: 2,
                height: 3
            })
            .flaw(),
            None
        );
        let too_wide = shape(Crown::Blob {
            radius: TREE_REACH + 1,
            height: 3,
        });
        assert!(too_wide.flaw().unwrap().contains("reaches"));
        let too_tall = TreeShape {
            trunk: (4, TREE_HEIGHT),
            ..shape(Crown::Blob {
                radius: 2,
                height: 3,
            })
        };
        assert!(too_tall.flaw().unwrap().contains("above the ground"));
        let backwards = TreeShape {
            trunk: (6, 4),
            ..too_wide.clone()
        };
        assert!(backwards.flaw().unwrap().contains("trunk"));
        let fronds = shape(Crown::Palm {
            fronds: MOST_FRONDS + 1,
            length: 2,
        });
        assert!(fronds.flaw().unwrap().contains("fronds"));
    }
}
