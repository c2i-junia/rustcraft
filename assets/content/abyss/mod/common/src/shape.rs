//! The shape of the abyss in one world: every plan drawn from its site, worked out once.

use std::sync::OnceLock;

use crate::basins::Basins;
use crate::brackets::Brackets;
use crate::cradles::Cradle;
use crate::lagoon::Lagoon;
use crate::leaning::{Leaning, Planted, Planter};
use crate::ledges::Plan;
use crate::life::swifts::Colony;
use crate::needles::Needles;
use crate::nests::Nests;
use crate::rivers::Rivers;
use crate::roots::Roots;
use crate::traces::Traces;
use crate::wall::WallPlan;
use crate::Site;

/// The abyss of a world: its site and the plans of its wall, the ledges the galleries stand
/// behind, the needles (with the islands and the terraces) and rivers, the traces, the bracket
/// staircases, the leaning trees, the nests, the Lagoon, the cradles and the cells of the
/// floor's trees, the cradles and the gardens' trees and plants, and the roots.
pub struct Shape {
    pub site: Site,
    pub(crate) wall: WallPlan,
    pub(crate) plan: Plan,
    pub(crate) needles: Needles,
    pub(crate) rivers: Rivers,
    pub(crate) traces: Traces,
    pub(crate) brackets: Brackets,
    pub(crate) leaning: Leaning,
    pub(crate) nests: Nests,
    pub(crate) lagoon: Lagoon,
    pub(crate) cradles: Vec<Cradle>,
    pub(crate) basins: Basins,
    pub(crate) garden: Option<Planted>,
    pub(crate) roots: Roots,
    /// The plans of the deep under the Lagoon: the drowned caves and les Yeux, the Salle du
    /// Seuil with la Fenêtre, and the Forêt renversée over the lake.
    pub(crate) drowned: crate::drowned::DrownedPlan,
    pub(crate) threshold: crate::threshold::ThresholdPlan,
    pub(crate) inverted: crate::inverted::InvertedPlan,
    /// The swifts' colonies, drawn the first time they are asked for (`Shape::colonies`): the
    /// worldgen never asks.
    pub(crate) colonies: OnceLock<Vec<Colony>>,
}

impl Shape {
    /// The shape around `site`, over the engine's ground `ground(x, z)` (the height of the top
    /// block of a column).
    pub fn new(site: Site, ground: &dyn Fn(i32, i32) -> i32) -> Shape {
        Self::planned(site, ground, true)
    }

    /// The shape around `site` as its creatures see it (`life`): its wall, ledges, needles,
    /// nests, rivers and arch, each planned as `new` plans it, so that the nests, the swifts'
    /// colonies, the thermals and the deck are the worldgen's. What only the cells of a column
    /// look at is left out: the Vire, the Bornes, the bracket staircases and
    /// the leaning trees, which read the most of the ground, the cradles, the floor's trees, the
    /// islands, the terraces and the roots under the Veil; `column` is not the world's there.
    pub fn for_life(site: Site, ground: &dyn Fn(i32, i32) -> i32) -> Shape {
        Self::planned(site, ground, false)
    }

    /// The shape around `site`, whole for the cells of the world (`new`) or for the creatures
    /// alone (`for_life`).
    fn planned(site: Site, ground: &dyn Fn(i32, i32) -> i32, whole: bool) -> Shape {
        let mut shape = Shape {
            site,
            wall: WallPlan::new(&site),
            plan: Plan::default(),
            needles: Needles::default(),
            rivers: Rivers::default(),
            traces: Traces::default(),
            brackets: Brackets::default(),
            leaning: Leaning::default(),
            nests: Nests::default(),
            lagoon: Lagoon::new(&site),
            cradles: Vec::new(),
            basins: Basins::default(),
            garden: None,
            roots: Roots::default(),
            drowned: Default::default(),
            threshold: Default::default(),
            inverted: Default::default(),
            colonies: OnceLock::new(),
        };
        // the ledges stand on the wall, and the needles keep clear of both
        shape.plan = Plan::new(&shape);
        shape.needles = Needles::new(&shape);
        // the nests on the needles' tops, the pools keeping clear of them, before anything
        // looks at the tops
        crate::nests::plan(&mut shape);
        // the pools' chains of falls down the needles, which what follows keeps clear of
        crate::needles::plan_chains(&mut shape);
        // the rivers run out of the bays, at the height of the ground they cross
        shape.rivers = Rivers::new(&shape, ground);
        if !whole {
            shape.traces = Traces::arch(&shape);
            return shape;
        }
        // the arch to le Doigt, the Vire clear of it and under the rivers, the Bornes on the lip
        shape.traces = Traces::new(&shape, ground);
        // the staircases down the wall, clear of the curtains and the Vire's start
        shape.brackets = Brackets::new(&shape, ground);
        // the leaning trees at the lip, clear of all of them
        shape.leaning = Leaning::new(&shape, ground);
        // the islands under the Veil, and the terraces on the needles and the islands
        crate::gardens::plan_islands(&mut shape);
        crate::gardens::plan_terraces(&mut shape);
        // the basins under the rivers' curtains, clear of them all and of the galleries' mouths
        Basins::plan(&mut shape);
        // the roots, clear of them all: on and between the needles, and from the Veil
        shape.roots = crate::roots::plan(&shape, ground);
        // les Yeux in the Lagoon's floor and the drowned caves under it, which the floor's trees
        // keep clear of
        shape.drowned = crate::drowned::plan(&shape);
        // the cradles under the galleries' mouths, the trees on the basins' lips, the floor's
        // trees clear of them, the needles, the islands, the terraces, the curtains and the
        // basins and the aerial roots, and the terraces' and the islands' trees clear of the roots
        let mut planter = Planter::default();
        shape.cradles = crate::cradles::plan(&shape, ground, &mut planter);
        shape.basins.trees = crate::basins::plant(&shape, &mut planter);
        shape.lagoon.trees = crate::lagoon::plan_trees(&shape, &shape.cradles, &mut planter);
        crate::gardens::plant(&shape, &mut planter);
        // the cliff trees out of the wall, clear of them all
        crate::cliffs::plant(&shape, &mut planter);
        shape.garden = planter.planted();
        // the Salle du Seuil with la Fenêtre, and the forest under la Dalle
        shape.threshold = crate::threshold::plan(&shape);
        shape.inverted = crate::inverted::plan(&shape);
        shape
    }

    /// The swifts' colonies (`life::swifts`), drawn once.
    pub(crate) fn colonies(&self) -> &[Colony] {
        self.colonies
            .get_or_init(|| crate::life::swifts::plan(self))
    }
}

#[cfg(test)]
mod tests {
    use crate::life::swifts::colonies;
    use crate::*;

    /// What the creatures look at of a shape: its site, needles, nests, rivers, arch and the
    /// swifts' colonies.
    fn life_of(shape: &Shape) -> impl PartialEq + std::fmt::Debug + '_ {
        (
            shape.site,
            needles(shape),
            nests(shape),
            rivers(shape),
            arch(shape),
            colonies(shape),
        )
    }

    #[test]
    fn the_creatures_see_the_worldgen_s_shape() {
        type Ground = &'static dyn Fn(i32, i32) -> i32;
        let grounds: [Ground; 2] = [&|_, _| TEST_GROUND, &sloped_ground];
        for ground in grounds {
            for site in SITES {
                let (whole, life) = (Shape::new(site, ground), Shape::for_life(site, ground));
                assert_eq!(life_of(&life), life_of(&whole), "{site:?}");
                assert!(
                    !nests(&life).is_empty() && arch(&life).is_some(),
                    "{site:?}"
                );
            }
        }
    }
}
