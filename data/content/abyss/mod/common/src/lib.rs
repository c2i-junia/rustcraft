//! The shape of the Abyss, a pure function of the seed and of the engine's ground.

mod basins;
mod brackets;
mod chunk;
mod cliffs;
mod cradles;
mod drowned;
mod falls;
mod galleries;
mod gardens;
mod inverted;
mod lagoon;
mod leaning;
mod ledges;
pub mod life;
mod needles;
mod nests;
mod noise;
mod rivers;
mod roots;
mod shape;
mod site;
mod threshold;
mod traces;
mod trees;
mod wall;
mod woods;

pub use basins::{basins, Basin};
pub use brackets::{staircases, Shelf, Staircase};
pub use chunk::*;
pub use cradles::{cradles, Cradle};
pub use drowned::{drowned_layout, Bell, DrownedLayout};
pub use galleries::*;
pub use gardens::{islands, terraces, Terrace};
pub use lagoon::{floor_ground, floor_trees, FloorTree, TreeKind};
pub use leaning::{leaning_trees, LeaningTree};
pub use needles::{needles, Needle, NeedleTree, DOIGT_TOP};
pub use nests::{nests, Nest};
pub use noise::{circle, plane};
pub use rivers::{rivers, River};
pub use roots::{root_bridges, roots, BridgeCradle, Root, RootBridge, RootKind};
pub use shape::*;
pub use site::*;
pub use traces::{arch, bornes, vire, vire_floor, Arch, Borne, Vire};
pub use wall::{bed_stone, outline, wall_radius, Stone};

/// The height the lip is drawn from: the wall recedes under it (`wall::bell`).
pub const LIP_REF: i32 = 78;
/// The cloud sea the worldgen declares to the engine: nothing of the shape is put there.
pub const VEIL_TOP: i32 = -30;
pub const VEIL_BOTTOM: i32 = -90;
pub const VOID_RADIUS: i32 = 90;
/// How far from the centre column, along x and z, the abyss changes the world.
pub const REACH: i32 = 340;
/// The lowest cell of the shape: the bottom of the Lagoon's plunge pool.
pub const FLOOR_Y: i32 = -256;
/// The top of the Lagoon's water.
pub const WATER_TOP: i32 = -252;
pub const GALLERY_TOP: i32 = -72;
pub const REGION_TOP: i32 = 255;
/// How thick the wall's skin of stone is.
pub const SKIN: i32 = 4;
/// No engine liquid is left within this many blocks of the shaft's air: a generated chunk
/// schedules no flow, so a lake cut open would stand still until touched.
pub const LIQUID_MARGIN: i32 = 4;
/// The floors of the four levels of galleries under the Veil, each at a cradle on the wall, where
/// the ledges of the Hanging Woods stood.
pub const LEDGE_TOPS: [i32; 4] = [-104, -144, -184, -224];

// The Forêt renversée (docs/design/inverted-forest.md): under the Lagoon, the drowned caves
// (`drowned`) lead down from three blue holes in its floor, les Yeux, to the Salle du Seuil, a dry
// hall on la Dalle (`threshold`); a hole through la Dalle, la Fenêtre, turns the player onto its
// underside, where the forest hangs over a void under a gravity that pulls up, down to la Ligne de
// partage; under it, the world's gravity again, and the great lake (`inverted`).

/// The top cell of la Dalle, the floor of the Salle du Seuil: the hall's air starts over it.
pub const SLAB_TOP: i32 = -392;
/// The lowest cell of la Dalle at la Fenêtre: under it, the forest's void. Away from the window,
/// the underside hangs lower (`inverted`).
pub const SLAB_BOTTOM: i32 = -408;
/// La Ligne de partage: from it up to la Dalle, the gravity pulls up (out of la Fenêtre's
/// column); under it, it pulls down, to the lake.
pub const DIVIDE_Y: i32 = -620;
/// The top of the great lake's water.
pub const LAKE_TOP: i32 = -780;
/// The lowest cell of the region: the bottom of the world under the abyss.
pub const DEEP_FLOOR_Y: i32 = -816;
/// La Fenêtre's radius: the hole through la Dalle under the Salle du Seuil.
pub const WINDOW_RADIUS: i32 = 30;
/// How far la Fenêtre's centre is from the centre column.
pub const WINDOW_DISTANCE: f32 = 60.0;
/// The Salle du Seuil's radius around la Fenêtre's centre: its floor is la Dalle's top, from the
/// window's rim out to it.
pub const HALL_RADIUS: i32 = 44;
/// How far from la Fenêtre's centre the hall's door is (`crate::hall_door`): the drowned caves'
/// dry passage (`drowned`) ends there, and the hall (`threshold`) opens out to it.
pub const HALL_DOOR_DISTANCE: f32 = 47.0;
/// How far the forest's cavern reaches from the centre column, at most.
pub const CAVERN_RADIUS: i32 = 300;

/// What the shaft puts in a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    Limestone,
    Stone(Stone),
    Moss,
    Grass,
    Dirt,
    OakLeaves,
    Rootstone,
    Root,
    Leaves,
    Liana,
    HangingRoots,
    Amber,
    /// Water: a source, but under `Falls`, where a fall plunges into it (`water_level`).
    Water,
    /// The water of the falls: falling, at the level of a liquid under a liquid, or at level 1
    /// on top of a fall, beside the source it spills from (`water_level`).
    Falls,
    OakLog,
    JungleLog,
    JungleLeaves,
    /// The traces: the Vire's floor and the arch's deck, their posts, edges and parapets, the
    /// Bornes, the glyphs on them, the Vire's lanterns and the chains under the arch.
    HewnStone,
    PolishedBasalt,
    Basalt,
    Lantern,
    Glyph,
    Chain,
    /// The bracket staircases' shelves, the cliff beard under them, and the windplumes on the
    /// moss and grass.
    Bracket,
    CliffBeard,
    Plume,
    /// The leaning trees at the lip, the lantern fruits under the giants' crowns, and the
    /// wyverns' nests on the needles' tops with their eggs.
    LeaningLog,
    LeaningLeaves,
    LanternFruit,
    Nest,
    WyvernEgg,
    /// The Green Deep's pale stone (travertine), the glowcaps' cyan light, the engine's reeds,
    /// tall grass and ferns, and the flowering trees' pink blossom.
    Travertine,
    Glowcap,
    Reed,
    TallGrass,
    Fern,
    Blossom,
    /// The deep's rock: the drowned caves' gloomrock, and la Dalle's and the forest's slate
    /// (`Stone(Stone::Slate)`), over the engine's bedrock.
    Gloomrock,
    /// The light crystals of the drowned caves, solid, and their clusters on the floors: teal
    /// along the way, amber near an air bell, violet in a dead end.
    CrystalTeal,
    CrystalAmber,
    CrystalViolet,
    ClusterTeal,
    ClusterAmber,
    ClusterViolet,
    /// A gravity crystal pulling `Pull`, held by the block that way (`worldgen` gives it its
    /// facing).
    GravityCrystal(Pull),
    /// The Forêt renversée: its dark logs and leaves, its turf whose grass is on its underside,
    /// the grass and the ferns hanging from it, the glowing moss, and the light under the
    /// lake's water.
    UmbralLog,
    UmbralLeaves,
    Underturf,
    HangingGrass,
    HangingFern,
    Glowmoss,
    LakeLight,
    /// The drowned caves' waymarks: lines of light with arrows' heads on their ceilings and
    /// floors, pointing the way on.
    Waymark,
}

/// Where a gravity crystal pulls, toward the block that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    Down,
    Up,
    /// -z, +z, +x, -x
    North,
    South,
    East,
    West,
}

/// What becomes of a cell the engine generated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    /// Out of the shaft: what the engine made.
    Keep,
    /// What the engine made, but limestone where it made a liquid.
    Dam,
    Air,
    /// Over what the engine made, air excepted, which stays air (liquids are replaced).
    Face(Material),
    /// Whatever the engine made.
    Put(Material),
    /// Where the engine made air or a liquid; what it made elsewhere (the inverse of `Face`).
    Fill(Material),
    /// What the engine made, limestone where it made a liquid (as `Dam`), and air where it made
    /// leaves or what grows on them (`Palette::canopy`).
    Pruned,
}

/// A column of the world seen from the shape: what every cell of it needs, worked out once.
pub struct Column<'a> {
    pub(crate) shape: &'a Shape,
    /// The world column.
    pub(crate) x: i32,
    pub(crate) z: i32,
    /// The distance to the centre column.
    pub(crate) r: f32,
    /// The world angle `atan2(dz, dx)`.
    pub(crate) angle: f32,
    /// The engine's ground: the height of the column's top block.
    pub(crate) ground: i32,
    /// The terms of the wall at the column's angle.
    pub(crate) wall: wall::WallColumn,
    /// The wall's radius at the last y met in each row mod `wall::RADII` (`Column::radius`).
    pub(crate) radii: [std::cell::Cell<(i32, f32)>; wall::RADII],
    /// The columns beside it, along x and z (`Column::sides`), worked out at the first cell
    /// that asks.
    pub(crate) sides: std::cell::OnceCell<[(f32, f32, wall::WallAngle); 4]>,
    /// The lianas, shrubs and plumes of the 16 blocks of the last window asked
    /// (`wall::hanger`): its lowest y, and a bit a block of each.
    pub(crate) hangers: std::cell::Cell<Option<(i32, u16, u16, u16)>>,
    /// Whether a column near it is carved at the lip (`Column::near_carved`), worked out at the
    /// first cell that asks.
    pub(crate) near_carved: std::cell::OnceCell<bool>,
    /// The galleries whose plan holds the column.
    pub(crate) galleries: Vec<galleries::GalleryHit>,
    /// The Lagoon's ground in the column (`lagoon::Floor`), worked out at the first cell of the
    /// floor that asks.
    pub(crate) floor: std::cell::OnceCell<lagoon::Floor>,
    /// The needles whose plan holds the column (`needles::needle_hits`).
    pub(crate) needles: Vec<needles::NeedleHit>,
    /// The rivers whose plan holds the column (`rivers::river_hits`).
    pub(crate) rivers: Vec<rivers::RiverHit>,
    /// The Bornes, the Vire, the arch and the chains whose plan holds the column
    /// (`traces::hits`).
    pub(crate) traces: traces::TraceHits,
    /// What the bracket staircases put in the column (`brackets::hits`).
    pub(crate) brackets: &'a [brackets::Span],
    /// What the leaning trees and the nests put in the column (`leaning::hits`, `nests::hits`).
    pub(crate) leaning: &'a [leaning::Span],
    pub(crate) nests: &'a [leaning::Span],
    /// What the floor's trees, the cradles and the gardens put in the column
    /// (`lagoon::garden_hits`), and the roots (`roots::hits`).
    pub(crate) garden: &'a [leaning::Span],
    pub(crate) roots: &'a [leaning::Span],
    /// The basins whose box holds the column (`basins::hits`), worked out at the first cell of
    /// theirs that asks.
    pub(crate) basins: std::cell::OnceCell<Vec<basins::BasinHit>>,
    /// What the drowned caves, the Salle du Seuil and la Fenêtre, and the Forêt renversée put
    /// in the column, worked out at the first cell of theirs that asks.
    #[allow(dead_code)]
    pub(crate) drowned: std::cell::OnceCell<drowned::DrownedColumn>,
    #[allow(dead_code)]
    pub(crate) threshold: std::cell::OnceCell<threshold::ThresholdColumn>,
    #[allow(dead_code)]
    pub(crate) inverted: std::cell::OnceCell<inverted::InvertedColumn>,
}

/// The distance of the column `(x, z)` to the centre column of `site`, and its world angle
/// `atan2(dz, dx)`.
pub(crate) fn centre_polar(site: &Site, x: i32, z: i32) -> (f32, f32) {
    let (dx, dz) = (
        i64::from(x) - i64::from(site.x),
        i64::from(z) - i64::from(site.z),
    );
    let r = ((dx * dx + dz * dz) as f64).sqrt() as f32;
    (r, (dz as f32).atan2(dx as f32))
}

/// The column `(x, z)` of the shape, over the engine's ground `ground`.
pub fn column(shape: &Shape, x: i32, z: i32, ground: i32) -> Column<'_> {
    let site = &shape.site;
    let (r, angle) = centre_polar(site, x, z);
    let (dx, dz) = (
        (i64::from(x) - i64::from(site.x)) as f32,
        (i64::from(z) - i64::from(site.z)) as f32,
    );
    Column {
        galleries: galleries::gallery_hits(&shape.plan.galleries, x, z),
        needles: needles::needle_hits(shape, x, z),
        rivers: rivers::river_hits(shape, dx, dz),
        traces: traces::hits(shape, x, z, r, angle),
        brackets: brackets::hits(shape, x, z),
        leaning: leaning::hits(shape, x, z),
        nests: nests::hits(shape, x, z),
        garden: lagoon::garden_hits(shape, x, z),
        roots: roots::hits(shape, x, z),
        wall: wall::WallColumn::new(shape, angle, wall::reach(r)),
        shape,
        x,
        z,
        r,
        angle,
        ground,
        radii: std::array::from_fn(|_| std::cell::Cell::new((i32::MIN, 0.0))),
        sides: std::cell::OnceCell::new(),
        hangers: std::cell::Cell::new(None),
        near_carved: std::cell::OnceCell::new(),
        floor: std::cell::OnceCell::new(),
        basins: std::cell::OnceCell::new(),
        drowned: std::cell::OnceCell::new(),
        threshold: std::cell::OnceCell::new(),
        inverted: std::cell::OnceCell::new(),
    }
}

impl Column<'_> {
    /// The cell at `y`: the wall's and the rivers', with the Hanging Woods under y 0, the
    /// needles and the traces, the roots, the floor's trees and the cradles, the leaning trees,
    /// the nests, the plumes on the lip's ground, and what hangs or grows in the air, out of the
    /// rivers' gorges and the Vire's headroom: the bracket staircases first, then the chains
    /// under the arch.
    pub fn cell(&self, y: i32) -> Cell {
        self.cell_with(y, true)
    }

    /// `cell`, with or without the last of what hangs in the air (`hangers`): the needles'
    /// plumes and lianas, and the wall's lianas, shrubs and plumes, none of which hides the sky.
    fn cell_with(&self, y: i32, hangers: bool) -> Cell {
        if !(DEEP_FLOOR_Y..=REGION_TOP).contains(&y) {
            return Cell::Keep;
        }
        if y < FLOOR_Y {
            return self.deep_cell(y);
        }
        let bare = woods::bare_cell(self, y);
        // the roots go on through the trees' crowns
        if !self.roots.is_empty() {
            if let Some(cell) = roots::root_cell(self, y, bare) {
                return cell;
            }
        }
        if !self.garden.is_empty() {
            if let Some(cell) = lagoon::garden_cell(self, y, bare) {
                return cell;
            }
        }
        if !self.leaning.is_empty() {
            if let Some(cell) = leaning::leaning_cell(self, y, bare) {
                return cell;
            }
        }
        if bare == Cell::Air {
            if let Some(cell) = nests::nest_cell(self, y) {
                return cell;
            }
        }
        if y == self.ground + 1 {
            if let Some(cell) = wall::lip_plume(self, y, bare) {
                return cell;
            }
        }
        if bare == Cell::Air && !rivers::in_gorge(self, y) && !traces::in_headroom(self, y) {
            if let Some(cell) = brackets::bracket_cell(self, y) {
                return cell;
            }
            if let Some(material) = traces::chain_cell(self, y) {
                return Cell::Put(material);
            }
            if let Some(material) = needles::needle_tree(self, y) {
                return Cell::Put(material);
            }
            if !hangers {
                return bare;
            }
            if let Some(material) = needles::needle_hanger(self, y) {
                return Cell::Put(material);
            }
            if let Some(material) = wall::hanger(self, y) {
                return Cell::Put(material);
            }
        }
        bare
    }

    /// A cell under the Lagoon: the Salle du Seuil and la Fenêtre's first (`threshold`), then
    /// over la Dalle the drowned caves (`drowned`), under it the Forêt renversée (`inverted`);
    /// the engine's (its bedrock) where none puts anything.
    fn deep_cell(&self, y: i32) -> Cell {
        threshold::threshold_cell(self, y)
            .or_else(|| {
                if y > SLAB_TOP {
                    drowned::drowned_cell(self, y)
                } else {
                    inverted::inverted_cell(self, y)
                }
            })
            .unwrap_or(Cell::Keep)
    }

    /// The highest cell at or under `engine_surface` that hides the sky (`hides`), when it is
    /// lower than `engine_surface`.
    pub fn surface(&self, engine_surface: i32) -> Option<i32> {
        let hiding: Vec<(i32, i32)> = self.hiding_rows().collect();
        // under the floor every cell hides the sky but in an eye's hole (`drowned`), whose water
        // goes on down into the caves, so the search ends there at the latest; the open cells,
        // most of those of the shaft, are passed over for a look at their bounds
        let y = (self.lowest_surface()..=engine_surface)
            .rev()
            .find(|&y| !self.open(y, &hiding) && hides(self.cell_with(y, false)))?;
        (y < engine_surface).then_some(y)
    }

    /// The lowest a surface may be: under the floor in an eye's hole, whose water does not hide
    /// the sky down to the caves' rock, else the cell under the floor.
    fn lowest_surface(&self) -> i32 {
        let at = (self.x as f32, self.z as f32);
        if drowned::near_eye(self.shape, at, 0.0) && self.floor().ground < FLOOR_Y {
            SLAB_TOP + 1
        } else {
            FLOOR_Y - 1
        }
    }

    /// The rows of the column where what the shape plans in it may put a cell that hides the
    /// sky, over the wall's air: the spans of the gardens, the roots, the leaning trees, the
    /// nests and the staircases, and the rows of the rivers' spouts, the traces, the galleries,
    /// the basins and the needles that do (`hiding_rows` of each).
    fn hiding_rows(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        [self.garden, self.roots, self.leaning, self.nests]
            .into_iter()
            .flatten()
            .map(|s| (s.lo, s.hi))
            .chain(brackets::rows(self))
            .chain(rivers::hiding_rows(self))
            .chain(traces::hiding_rows(self))
            .chain(galleries::hiding_rows(&self.galleries))
            .chain(basins::hiding_rows(self))
            .chain(needles::hiding_rows(self))
    }

    /// Whether the cell at `y` lets the sky through for sure, told from bounds, for much less
    /// than `cell`: the wall's air, over the Lagoon's ground, out of the rows of the column
    /// `hiding` (`hiding_rows`), and out of the needles' reach. What `cell` may still put there
    /// (a river's or a pool's falls, a basin's or a vasque's water, a chain, a liana, a shrub's leaves, a
    /// plume, a lantern fruit, a plant) is none of what hides the sky.
    fn open(&self, y: i32, hiding: &[(i32, i32)]) -> bool {
        wall::wall_air(self, y)
            && (y > lagoon::HIGHEST || y > self.floor().ground)
            && !hiding.iter().any(|&(lo, hi)| (lo..=hi).contains(&y))
            && !needles::may_be_solid(self, y)
    }
}

#[cfg(test)]
impl Column<'_> {
    /// `surface` the long way, every cell looked at: what it is checked against.
    pub(crate) fn scanned_surface(&self, engine_surface: i32) -> Option<i32> {
        let y = (self.lowest_surface()..=engine_surface)
            .rev()
            .find(|&y| hides(self.cell(y)))?;
        (y < engine_surface).then_some(y)
    }
}

/// The level the water of `cell` is laid at (`Cells::set_level` of the mod API), `None` for a
/// source or no water: `Falls` is falling water (level 8) under water, else the top of a fall
/// (level 1), which spills from a source beside it; `Water` under `Falls` is where the fall
/// plunges, falling water too. As the game's flow (`shared/src/world/liquid.rs`) leaves them:
/// what the shape lays is at rest (`falls::tests`).
pub fn water_level(cell: Cell, above: impl FnOnce() -> Cell) -> Option<u8> {
    const FALLING: u8 = 8;
    let watery = |cell: Cell| matches!(cell, Cell::Put(Material::Water | Material::Falls));
    match cell {
        Cell::Put(Material::Falls) => Some(if watery(above()) { FALLING } else { 1 }),
        Cell::Put(Material::Water) => (above() == Cell::Put(Material::Falls)).then_some(FALLING),
        _ => None,
    }
}

/// Whether a cell hides the sky: not `Air`, and no `Water`, `Falls`, leaves, liana, hanging
/// roots, chain, beard, plume, lantern fruit, egg, glowcap or plant, faced or put.
fn hides(cell: Cell) -> bool {
    use Material::*;
    match cell {
        Cell::Air => false,
        Cell::Face(m) | Cell::Put(m) | Cell::Fill(m) => !matches!(
            m,
            Water
                | Falls
                | Leaves
                | OakLeaves
                | JungleLeaves
                | Liana
                | HangingRoots
                | Chain
                | CliffBeard
                | Plume
                | LeaningLeaves
                | LanternFruit
                | WyvernEgg
                | Glowcap
                | Reed
                | TallGrass
                | Fern
                | Blossom
                | ClusterTeal
                | ClusterAmber
                | ClusterViolet
                | UmbralLeaves
                | HangingGrass
                | HangingFern
        ),
        Cell::Keep | Cell::Dam | Cell::Pruned => true,
    }
}

#[cfg(test)]
/// Centred on the origin.
pub const TEST_SITE: Site = Site {
    x: 0,
    z: 0,
    phases: [0.0, 0.0],
    turn: -1.0908,
};
/// The engine's ground of `test_shape`, flat.
#[cfg(test)]
pub(crate) const TEST_GROUND: i32 = 76;
#[cfg(test)]
pub(crate) fn test_shape() -> Shape {
    Shape::new(TEST_SITE, &|_, _| TEST_GROUND)
}
/// The engine's ground of `sloped_shape`: 64 at x -340, 90 at x 340.
#[cfg(test)]
pub(crate) fn sloped_ground(x: i32, _z: i32) -> i32 {
    64 + (x + 340) * 26 / 680
}
#[cfg(test)]
pub(crate) fn sloped_shape() -> Shape {
    Shape::new(TEST_SITE, &sloped_ground)
}
/// `test_shape`, made once for the tests that look at many cells.
#[cfg(test)]
pub(crate) fn tested() -> &'static Shape {
    static SHAPE: std::sync::OnceLock<Shape> = std::sync::OnceLock::new();
    SHAPE.get_or_init(test_shape)
}
/// The shapes of `SITES` over the flat test ground, in their order, made once for every test
/// that looks at them (each on a thread of its own).
#[cfg(test)]
pub(crate) fn site_shapes() -> &'static [Shape] {
    static SHAPES: std::sync::OnceLock<Vec<Shape>> = std::sync::OnceLock::new();
    SHAPES.get_or_init(|| {
        std::thread::scope(|scope| {
            let built: Vec<_> = SITES
                .iter()
                .map(|&site| scope.spawn(move || Shape::new(site, &|_, _| TEST_GROUND)))
                .collect();
            built
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    })
}
/// Sites of assorted phases and turns, centred on the origin.
#[cfg(test)]
pub(crate) const SITES: [Site; 6] = [
    TEST_SITE,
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
#[cfg(test)]
pub const PALETTE: Palette = Palette {
    air: 0xFFFF,
    water: 1,
    lava: 2,
    limestone: 3,
    stones: [11, 12, 13, 14, 15, 16],
    moss: 17,
    grass: 18,
    dirt: 19,
    oak_leaves: 20,
    rootstone: 5,
    root: 6,
    leaves: 7,
    liana: 8,
    hanging_roots: 9,
    amber: 10,
    oak_log: 22,
    jungle_log: 23,
    jungle_leaves: 24,
    hewn_stone: 25,
    polished_basalt: 26,
    basalt: 27,
    lantern: 28,
    glyph: 29,
    chain: 30,
    bracket: 31,
    cliff_beard: 32,
    plume: 33,
    leaning_log: 34,
    leaning_leaves: 35,
    lantern_fruit: 36,
    nest: 37,
    wyvern_egg: 38,
    travertine: 39,
    glowcap: 40,
    reed: 41,
    tall_grass: 42,
    fern: 43,
    blossom: 44,
    gloomrock: 45,
    crystals: [46, 47, 48],
    clusters: [49, 50, 51],
    gravity_crystal: 52,
    umbral_log: 53,
    umbral_leaves: 54,
    underturf: 55,
    hanging_grass: 56,
    hanging_fern: 57,
    glowmoss: 58,
    lake_light: 59,
    waymark: 60,
    soft: BlockSet::EMPTY,
    submerged: BlockSet::EMPTY,
    canopy: BlockSet::EMPTY,
};

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn the_surface_of_a_column_is_where_the_sky_stops() {
        let shape = test_shape();
        let s = |x: i32, z: i32| column(&shape, x, z, TEST_GROUND).surface(TEST_GROUND);
        assert_eq!([s(300, 0), s(0, -300)], [None, None]);
        // in the middle, where no needle stands (no cell of one from the floor to the Veil: the
        // plans of the needles, widened to their terraces, may hold the column), the sky
        // reaches the plunge pool's grass
        let open = (-34..=34)
            .step_by(2)
            .flat_map(|x| (-34..=34).step_by(2).map(move |z| (x, z)))
            .filter(|&(x, z)| x * x + z * z < 35 * 35)
            .find(|&(x, z)| {
                let c = column(&shape, x, z, TEST_GROUND);
                (WATER_TOP + 1..VEIL_BOTTOM).all(|y| c.cell(y) == Cell::Air)
            })
            .expect("a column of the plunge pool where no needle stands");
        assert_eq!(s(open.0, open.1), Some(-256), "{open:?}");
        // inside the lip, the sky reaches down to the wall, or to the Lagoon
        for k in 0..12 {
            let angle = k as f32 * std::f32::consts::TAU / 12.0;
            let t = wall_radius(&shape, TEST_GROUND - 3, angle) - 3.0;
            let (x, z) = (
                (t * angle.cos()).round() as i32,
                (t * angle.sin()).round() as i32,
            );
            let surface = s(x, z).expect("a surface");
            assert!(surface < TEST_GROUND - 3, "({x}, {z}): {surface}");
        }
    }

    #[test]
    fn the_surface_is_the_one_the_scan_of_every_cell_finds() {
        // `surface` passes over the rows it tells open from bounds, and leaves the hangers out:
        // over every third column within reach of the 6 sites on flat ground and of a site on
        // the sloped one, at the engine's surface and over it, it finds what the scan of every
        // cell from the top does
        let mut jobs: Vec<(Site, fn(i32, i32) -> i32)> = SITES
            .iter()
            .map(|&site| (site, (|_, _| TEST_GROUND) as fn(i32, i32) -> i32))
            .collect();
        jobs.push((SITES[3], sloped_ground));
        std::thread::scope(|scope| {
            for (site, ground) in jobs {
                scope.spawn(move || {
                    let shape = Shape::new(site, &ground);
                    let mut open = 0;
                    for x in (site.x - REACH..=site.x + REACH).step_by(3) {
                        for z in (site.z - REACH..=site.z + REACH).step_by(3) {
                            let g = ground(x, z);
                            let column = column(&shape, x, z, g);
                            for top in [g, g + 6] {
                                let found = column.surface(top);
                                let scanned = column.scanned_surface(top);
                                assert_eq!(found, scanned, "{site:?} ({x}, {z}) from {top}");
                                open += usize::from(found.is_some());
                            }
                        }
                    }
                    // the sky reaches under the engine's surface in the shaft
                    assert!(open > 20_000, "{site:?}: {open}");
                });
            }
        });
    }

    #[test]
    fn no_cell_left_to_the_engine_is_within_four_blocks_of_the_air() {
        // from 24 columns around, across each river's gorge and curtain and across the Vire,
        // every cell `Keep`
        // has no air within 4 along x, y or z, nor along the diagonals of the planes through y:
        // the engine's liquids there stay still.
        // The galleries, under `GALLERY_TOP` where the engine's world is whole bedrock, are
        // carved in the rock with no margin: only the shaft's own air counts there
        let steps: Vec<(i32, i32, i32)> = (1..=LIQUID_MARGIN)
            .flat_map(|d| {
                [
                    (d, 0, 0),
                    (0, d, 0),
                    (0, 0, d),
                    (d, d, 0),
                    (d, -d, 0),
                    (0, d, d),
                    (0, d, -d),
                ]
            })
            .flat_map(|(a, b, c)| [(a, b, c), (-a, -b, -c)])
            .collect();
        // the grounds of `test_shape` and `sloped_shape`, each shape made and checked on a thread
        // of its own
        let grounds: [fn(i32, i32) -> i32; 2] = [|_, _| TEST_GROUND, sloped_ground];
        // a column's air (lianas and shrubs hang in it), from FLOOR_Y - 4 to REGION_TOP + 4
        let below = FLOOR_Y - LIQUID_MARGIN;
        std::thread::scope(|scope| {
            for (n, ground) in grounds.into_iter().enumerate() {
                let steps = &steps;
                scope.spawn(move || {
                    let shape = &Shape::new(TEST_SITE, &ground);
                    let mut airs: HashMap<(i32, i32), Vec<bool>> = HashMap::new();
                    let mut air_of = |x: i32, z: i32| -> Vec<bool> {
                        airs.entry((x, z))
                            .or_insert_with(|| {
                                let c = column(shape, x, z, ground(x, z));
                                (below..=REGION_TOP + LIQUID_MARGIN)
                                    .map(|y| {
                                        matches!(
                                            c.cell(y),
                                            Cell::Air
                                                | Cell::Put(Material::Liana | Material::OakLeaves)
                                        ) && (y > GALLERY_TOP
                                            || c.r < wall_radius(shape, y, c.angle))
                                    })
                                    .collect()
                            })
                            .clone()
                    };
                    let mut columns: Vec<(i32, i32)> = Vec::new();
                    for k in 0..24 {
                        let angle = k as f32 * std::f32::consts::TAU / 24.0;
                        for r in 150..=300 {
                            columns.push((
                                (r as f32 * angle.cos()).round() as i32,
                                (r as f32 * angle.sin()).round() as i32,
                            ));
                        }
                    }
                    // across the rivers: from inside the curtain, then every 4 blocks of the centre
                    // line, out to 12 beyond the water on either side
                    for p in &shape.rivers.plans {
                        let (a, b) = (p.line[0], p.line[1]);
                        let inner = (a.0.hypot(a.1), b.0.hypot(b.1));
                        let lip = ((p.river.curtain - 4.0) as i32..inner.1 as i32)
                            .step_by(2)
                            .map(|r| {
                                let t = (r as f32 - inner.0) / (inner.1 - inner.0);
                                (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
                            });
                        let points: Vec<(f32, f32)> = lip
                            .chain(p.line.iter().skip(1).step_by(4).copied())
                            .collect();
                        for (x, z) in points {
                            let r = x.hypot(z);
                            let (across_x, across_z) = (-z / r, x / r);
                            let wide = (p.half + 12.0) as i32;
                            for side in -wide..=wide {
                                let column = (
                                    (x + side as f32 * across_x).round() as i32,
                                    (z + side as f32 * across_z).round() as i32,
                                );
                                if !columns.contains(&column) {
                                    columns.push(column);
                                }
                            }
                        }
                    }
                    // across the Vire, every 3 arc blocks, from 6 inside its reach to 6 beyond it
                    let start = vire(shape).start;
                    for (k, b) in shape.traces.vire.blocks.iter().enumerate().step_by(3) {
                        let angle = start + (k as f32 + 0.5) / 200.0;
                        for t in (b.inner - 6.0) as i32..=(b.outer + 6.0) as i32 {
                            let column = (
                                (t as f32 * angle.cos()).round() as i32,
                                (t as f32 * angle.sin()).round() as i32,
                            );
                            if !columns.contains(&column) {
                                columns.push(column);
                            }
                        }
                    }
                    for (x, z) in columns {
                        let c = column(shape, x, z, ground(x, z));
                        let near: HashMap<(i32, i32), Vec<bool>> = steps
                            .iter()
                            .map(|&(dx, _, dz)| ((dx, dz), air_of(x + dx, z + dz)))
                            .collect();
                        for y in FLOOR_Y..=REGION_TOP {
                            if c.cell(y) != Cell::Keep {
                                continue;
                            }
                            for &(dx, dy, dz) in steps {
                                assert!(
                                    !near[&(dx, dz)][(y + dy - below) as usize],
                                    "shape {n}: ({x}, {y}, {z}) is kept, and ({}, {}, {}) is air",
                                    x + dx,
                                    y + dy,
                                    z + dz
                                );
                            }
                        }
                    }
                });
            }
        });
    }
}
