//! The handmade modules of The Skyway: three a section, each a saved map with a normal line in the
//! section's colour and a shorter, harder expert line in purple that rejoins the same checkpoint.
//!
//! A module is built on a scratch map from its start, east along x, each line a lane of rows
//! across the course: the normal line on the rows `NORMAL` (around the centre row, where the
//! runner comes in and where the checkpoint is) and the expert line on the rows `EXPERT`, north of
//! it. Both leave from a fork across their rows at the start, and meet again on a merge before the
//! checkpoint, or on an islet or a landing their section names. The builder notes each move a line
//! asks for as a [`Feat`], which the tests check against the physics of the moves
//! (`docs/rfcs/mobility.md`); the map is then cut to what it holds.

use super::{Map, CHECKPOINT, COLOURS, GOLD, REST, SECTIONS};

/// The width of the modules across the course (z), and the row of their centre: the row the
/// runner comes in on and the checkpoint's.
pub const WIDTH: i32 = 13;
pub const MID: i32 = WIDTH / 2;

/// The block of the expert lines, in every section.
pub const EXPERT_BLOCK: &str = "purple_concrete";
/// The blocks of the props.
pub const ANCHOR: &str = "iron_block";
pub const LANTERN: &str = "hanging_lantern";
pub const LAMP: &str = "lantern";
pub const CAP: &str = "bounce_mushroom_cap";
pub const STEM: &str = "bounce_mushroom_stem";
pub const POST: &str = "zipline_post";
pub const ICE: &str = "ice";
pub const CHIMNEY_WALL: &str = "basalt";
pub const BRAZIER: &str = "campfire";
pub const RING: &str = "ember_heart";
pub const CHUTE: &str = "hewn_stone_slab";

/// The variants of each section's module.
pub const VARIANTS: [usize; SECTIONS] = [3, 3, 3, 3];
/// The name of each module in the code, by section and variant.
pub const TITLES: [[&str; 3]; SECTIONS] = [
    ["piste-hurdles", "piste-terraces", "piste-chute"],
    ["cheminee-flue", "cheminee-icefall", "cheminee-steps"],
    ["iles-swings", "iles-bounces", "iles-archipelago"],
    ["vol-spire", "vol-thermals", "vol-canyon"],
];

/// The two lines of a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// In the section's colour: every move of the section, the safe way.
    Normal,
    /// In purple: shorter and harder.
    Expert,
}

/// How a jump across a gap is made, the weakest that clears it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Jump {
    /// A sprinting jump.
    Sprint,
    /// A slide's long jump on the level.
    Long,
    /// A long jump out of a slide down a chute of `run` columns going down `drop` blocks.
    Downhill { run: i32, drop: i32 },
}

/// A move a line asks for, where it asks for it, in the cells of its module's map. The tests
/// check each against the physics of the moves, with margins.
#[derive(Clone, Debug, PartialEq)]
pub enum Feat {
    /// A jump along +x across `gap` empty columns from the floor block `from`, its last, to a
    /// floor `rise` blocks higher (2: caught by a mantle in the air), which `jump` clears and
    /// nothing weaker does.
    Gap {
        from: [i32; 3],
        gap: i32,
        rise: i32,
        jump: Jump,
    },
    /// A wall `rise` high (2) whose lowest cell is `at`, which only a mantle climbs.
    Mantle { at: [i32; 3], rise: i32 },
    /// A high step down from the floor block `from` to a floor `drop` blocks lower: a landing
    /// that would hurt, which a roll turns into speed.
    Drop { from: [i32; 3], drop: i32 },
    /// A chimney two blocks wide climbed by wall kicks, its floor `floor` (a cell of its west
    /// column), its ledges at the levels `ledges`, and its exit on its east wall at `top`.
    Chimney {
        floor: [i32; 3],
        ledges: Vec<i32>,
        top: i32,
    },
    /// A flue: a chimney two blocks wide with no ledge, its floor `floor` and its exit on its east
    /// wall at `top`, too tall for the kicks of a jump. The axes climb it, and faster than any face:
    /// a press of jump while clinging kicks off the wall, up and across to the other one, where
    /// the axes catch again, and those kicks are never spent.
    Flue { floor: [i32; 3], top: i32 },
    /// A face climbed with the ice axes, east of the cell `foot` where the climber stands,
    /// `height` blocks up to the floor on top of it.
    Climb { foot: [i32; 3], height: i32 },
    /// A swing on the chain grapple from the floor block `from`, the edge of an islet, hooked to
    /// the iron block `anchor`, to the islet whose nearest floor block is `to`.
    Swing {
        from: [i32; 3],
        anchor: [i32; 3],
        to: [i32; 3],
    },
    /// A hook thrown on the swing from the iron block `from` to the iron block `anchor`, further
    /// on: the chain goes to it, the speed kept, without a touch of the ground.
    Rehook { from: [i32; 3], anchor: [i32; 3] },
    /// A pull up a cliff from the floor block `from` to the iron block `lip`, the edge of the
    /// floor on top of it, onto which the pull vaults: too high for a mantle.
    Vault { from: [i32; 3], lip: [i32; 3] },
    /// A drop off the floor block `from` onto the mushroom `cap`, and a hook thrown at the top of
    /// its bounce to the iron block `anchor`: the swing starts at the bounce's height.
    Catch {
        from: [i32; 3],
        cap: [i32; 3],
        anchor: [i32; 3],
    },
    /// A step off the floor block `from` onto the bounce mushroom `cap` (its centre), which
    /// throws the runner up to the floor block `to`.
    Bounce {
        from: [i32; 3],
        cap: [i32; 3],
        to: [i32; 3],
    },
    /// A jump onto the bounce mushroom `cap` from beside it, which throws the runner up to open
    /// its wings at the top (the start of a `Glide` from over the cap).
    Launch { cap: [i32; 3] },
    /// A zipline from the post `top` down to the post `bottom`, strung by the gameplay.
    Zip { top: [i32; 3], bottom: [i32; 3] },
    /// A hook thrown at the iron block `anchor` by the rider of the zipline from the post `top`
    /// to the post `bottom`, let go on its way: the swing on it, with the speed of the ride,
    /// carries the rider to the floor block `to`, the west edge of the landing.
    ZipHook {
        top: [i32; 3],
        bottom: [i32; 3],
        anchor: [i32; 3],
        to: [i32; 3],
    },
    /// A glide from over the floor block `from` (or, after a `Launch`, from where the bounce
    /// leaves the runner) to the floor block `to`, the nearest of the landing, using `flaps`
    /// flaps of the wings.
    Glide {
        from: [i32; 3],
        to: [i32; 3],
        flaps: u8,
    },
    /// A brazier of campfires, its centre `at`, `half` rows to each side, whose thermal gives
    /// the flaps back to a glider over it.
    Thermal { at: [i32; 3], half: i32 },
    /// A ring of ember blocks lying flat around the cell `centre`, a halo under the best line of
    /// a glide that marks it from above: only for show, and under every glide's line, so that it
    /// never stops a glider.
    Ring { centre: [i32; 3] },
}

/// A module as it is built: its name in the code, its map and the moves its lines ask for.
#[derive(Clone, Debug)]
pub struct Module {
    pub title: &'static str,
    pub map: Map,
    pub feats: Vec<(Line, Feat)>,
}

/// The module `variant` of the section `section`.
pub fn build(section: usize, variant: usize) -> Module {
    assert!(
        variant < VARIANTS[section],
        "no variant {variant} of {section}"
    );
    match (section, variant) {
        (0, 0) => piste_hurdles(),
        (0, 1) => piste_terraces(),
        (0, _) => piste_chute(),
        (1, 0) => cheminee_flue(),
        (1, 1) => cheminee_icefall(),
        (1, _) => cheminee_steps(),
        (2, 0) => iles_swings(),
        (2, 1) => iles_bounces(),
        (2, _) => iles_archipelago(),
        (_, 0) => vol_spire(),
        (_, 1) => vol_thermals(),
        _ => vol_canyon(),
    }
}

/// The rows of the normal line (the centre's) and of the expert line.
pub(crate) const NORMAL: [i32; 2] = [MID - 1, MID + 1];
pub(crate) const EXPERT: [i32; 2] = [MID + 3, MID + 5];

/// A line as it is walked east while it is built: its rows and block, the next column and the
/// level of the floor it is on (the block's height: the feet stand one higher).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Walk {
    pub(crate) line: Line,
    pub(crate) rows: [i32; 2],
    pub(crate) block: &'static str,
    pub(crate) x: i32,
    pub(crate) level: i32,
}

impl Walk {
    pub(crate) fn mid(&self) -> i32 {
        (self.rows[0] + self.rows[1]) / 2
    }

    pub(crate) fn at(&self, x: i32, y: i32) -> [i32; 3] {
        [x, y, self.mid()]
    }
}

/// A module being built: a scratch map larger than any module, the moves noted, the colour of its
/// section, whether it ends on the gold finish, and whether its floors are solid down to its
/// bottom (y 0) or one block thick.
pub(crate) struct Build {
    pub(crate) map: Map,
    pub(crate) feats: Vec<(Line, Feat)>,
    pub(crate) colour: &'static str,
    pub(crate) last: bool,
    pub(crate) solid: bool,
}

pub(crate) const SCRATCH: [i32; 3] = [120, 48, WIDTH];

impl Build {
    /// A module of the classic `section` whose runner comes in at the level `start`.
    fn new(section: usize, start: i32, solid: bool) -> Self {
        Self::of(COLOURS[section], section + 1 == SECTIONS, start, solid)
    }

    /// A module in `colour`, the last of its course when `last`, whose runner comes in at the
    /// level `start`: the fork across both lines' rows, three columns long, and the `start` mark
    /// over its west end.
    pub(crate) fn of(colour: &'static str, last: bool, start: i32, solid: bool) -> Self {
        Self::sized(SCRATCH, colour, last, start, solid)
    }

    /// The same on a scratch map of `size`.
    pub(crate) fn sized(
        size: [i32; 3],
        colour: &'static str,
        last: bool,
        start: i32,
        solid: bool,
    ) -> Self {
        let mut build = Build {
            map: Map::new(size),
            feats: Vec::new(),
            colour,
            last,
            solid,
        };
        build.floor(colour, [0, 2], start, [NORMAL[0], EXPERT[1]]);
        build.map.mark("start", [0, start + 1, MID]);
        build
    }

    pub(crate) fn walk(&self, line: Line, level: i32) -> Walk {
        let (rows, block) = match line {
            Line::Normal => (NORMAL, self.colour),
            Line::Expert => (EXPERT, EXPERT_BLOCK),
        };
        Walk {
            line,
            rows,
            block,
            x: 3,
            level,
        }
    }

    pub(crate) fn note(&mut self, walk: &Walk, feat: Feat) {
        self.feats.push((walk.line, feat));
    }

    /// A floor of `block` from column `xs[0]` to `xs[1]` at `level` across `rows`, solid down to
    /// the bottom in a solid module.
    pub(crate) fn floor(&mut self, block: &'static str, xs: [i32; 2], level: i32, rows: [i32; 2]) {
        let low = if self.solid { 0 } else { level };
        self.map
            .fill([xs[0], low, rows[0]], [xs[1], level, rows[1]], block);
    }

    /// `n` columns of floor at the line's level.
    pub(crate) fn run(&mut self, walk: &mut Walk, n: i32) {
        self.floor(walk.block, [walk.x, walk.x + n - 1], walk.level, walk.rows);
        walk.x += n;
    }

    /// A rest on the first three of the last `n` columns `walk` ran (`rest_at`).
    pub(crate) fn rest(&mut self, walk: &Walk, n: i32) {
        self.rest_at([walk.x - n, walk.level, walk.mid()]);
    }

    /// A rest, where a fall further on takes back to: the three by three blocks of floor east of
    /// `west` (its middle row), already laid, in the rests' colour, and the next `rest_<n>` mark
    /// over their middle. No block is added, so the lines are run as without it.
    pub(crate) fn rest_at(&mut self, west: [i32; 3]) {
        let [x, y, z] = west;
        for at in (x..x + 3).flat_map(|x| (z - 1..=z + 1).map(move |z| [x, y, z])) {
            assert!(self.map.get(at).is_some(), "a rest on no floor: {at:?}");
            self.map.set(at, Some(REST));
        }
        let n = (1..)
            .find(|n| !self.map.marks.contains_key(&format!("rest_{n}")))
            .expect("few rests");
        self.map.mark(&format!("rest_{n}"), [x + 1, y + 1, z]);
    }

    /// `n` empty columns crossed by `jump`, to a floor `rise` higher.
    pub(crate) fn gap(&mut self, walk: &mut Walk, n: i32, rise: i32, jump: Jump) {
        let from = walk.at(walk.x - 1, walk.level);
        self.note(
            walk,
            Feat::Gap {
                from,
                gap: n,
                rise,
                jump,
            },
        );
        walk.x += n;
        walk.level += rise;
    }

    /// A wall two blocks high, climbed by a mantle: the next run is on its top.
    pub(crate) fn up(&mut self, walk: &mut Walk) {
        let at = walk.at(walk.x, walk.level + 1);
        self.note(walk, Feat::Mantle { at, rise: 2 });
        self.map.fill(
            [walk.x, walk.level + 1, walk.rows[0]],
            [walk.x, walk.level + 2, walk.rows[1]],
            walk.block,
        );
        walk.level += 2;
    }

    /// A step `drop` blocks down; four and more is a high step, a landing that would hurt, where
    /// a roll saves time.
    pub(crate) fn down(&mut self, walk: &mut Walk, drop: i32) {
        if drop >= 4 {
            let from = walk.at(walk.x - 1, walk.level);
            self.note(walk, Feat::Drop { from, drop });
        }
        walk.level -= drop;
    }

    /// A chute of `n` columns (even) going down half a block a column, slabs and blocks in turn:
    /// a slide speeds up down it. Returns the jump a gap at its foot asks for.
    pub(crate) fn chute(&mut self, walk: &mut Walk, n: i32) -> Jump {
        let top = walk.level;
        for i in 0..n {
            let x = walk.x + i;
            let (y, block) = if i % 2 == 0 {
                (top - i / 2, CHUTE)
            } else {
                (top - (i + 1) / 2, walk.block)
            };
            self.map
                .fill([x, y, walk.rows[0]], [x, y, walk.rows[1]], block);
            if y > 0 {
                self.map
                    .fill([x, 0, walk.rows[0]], [x, y - 1, walk.rows[1]], walk.block);
            }
        }
        walk.x += n;
        walk.level = top - n / 2;
        Jump::Downhill {
            run: n,
            drop: n / 2,
        }
    }

    /// A chimney climbed by wall kicks, its ledges `steps` apart one a side in turn, its exit on
    /// its east wall: four columns, the west wall with a door at the floor, two inside, the east
    /// wall, walled on both sides of the line's rows.
    pub(crate) fn chimney(&mut self, walk: &mut Walk, steps: &[i32]) {
        let (floor, ledges, top) = self.shaft(walk, steps);
        self.note(walk, Feat::Chimney { floor, ledges, top });
    }

    /// A flue `height` high: a chimney with no ledge, climbed with the axes kicking from wall to
    /// wall.
    pub(crate) fn flue(&mut self, walk: &mut Walk, height: i32) {
        let (floor, _, top) = self.shaft(walk, &[height]);
        self.note(walk, Feat::Flue { floor, top });
    }

    /// The walls and ledges of a chimney of `steps` (`chimney`): its floor's cell in its west
    /// column, its ledges and its top.
    pub(crate) fn shaft(&mut self, walk: &mut Walk, steps: &[i32]) -> ([i32; 3], Vec<i32>, i32) {
        let x = walk.x;
        let floor = walk.level;
        let top = floor + steps.iter().sum::<i32>();
        let [r0, r1] = walk.rows;
        self.map
            .fill([x, floor, r0 - 1], [x + 3, floor, r1 + 1], walk.block);
        self.map
            .fill([x, floor + 3, r0 - 1], [x, top, r1 + 1], CHIMNEY_WALL);
        self.map.fill(
            [x + 3, floor + 1, r0 - 1],
            [x + 3, top - 1, r1 + 1],
            CHIMNEY_WALL,
        );
        self.map
            .fill([x + 3, top, r0], [x + 3, top, r1], walk.block);
        for z in [r0 - 1, r1 + 1] {
            self.map
                .fill([x, floor + 1, z], [x + 3, top, z], CHIMNEY_WALL);
        }
        let mut ledges = Vec::new();
        let mut level = floor;
        for (k, step) in steps[..steps.len() - 1].iter().enumerate() {
            level += step;
            let side = if k % 2 == 0 { x + 2 } else { x + 1 };
            self.map
                .fill([side, level, r0], [side, level, r1], walk.block);
            ledges.push(level);
        }
        let at = walk.at(x + 1, floor);
        walk.x = x + 4;
        walk.level = top;
        (at, ledges, top)
    }

    /// Faces of `face` climbed with the ice axes, `heights` high, each set back a column from the
    /// one under it, a ledge of the line's block on top of each.
    pub(crate) fn faces(&mut self, walk: &mut Walk, face: &'static str, heights: &[i32]) {
        let floor = walk.level;
        let mut level = floor;
        for (k, height) in heights.iter().enumerate() {
            let x = walk.x + k as i32;
            let foot = walk.at(x - 1, level + 1);
            self.note(
                walk,
                Feat::Climb {
                    foot,
                    height: *height,
                },
            );
            self.map.fill(
                [x, floor, walk.rows[0]],
                [x, floor, walk.rows[1]],
                walk.block,
            );
            level += height;
            self.map.fill(
                [x, floor + 1, walk.rows[0]],
                [x, level - 1, walk.rows[1]],
                face,
            );
            self.map.fill(
                [x, level, walk.rows[0]],
                [x, level, walk.rows[1]],
                walk.block,
            );
        }
        walk.x += heights.len() as i32;
        walk.level = level;
    }

    /// An iron anchor at `at` under a small islet of `block` over it, hanging lanterns on both
    /// sides of it: a target for the grapple.
    pub(crate) fn anchor(&mut self, at: [i32; 3], block: &'static str) {
        let [x, y, z] = at;
        self.map
            .fill([x - 2, y + 1, z - 1], [x + 2, y + 1, z + 1], block);
        self.map.set(at, Some(ANCHOR));
        self.map.set([x, y, z - 1], Some(LANTERN));
        self.map.set([x, y, z + 1], Some(LANTERN));
    }

    /// A lip of iron along the west edge of a floor at `level`, in the column `x` across `rows`,
    /// a lantern standing on each of its ends: a ledge a pull of the grapple vaults onto.
    pub(crate) fn lip(&mut self, x: i32, level: i32, rows: [i32; 2]) {
        self.map
            .fill([x, level, rows[0]], [x, level, rows[1]], ANCHOR);
        for z in rows {
            self.map.set([x, level + 1, z], Some(LAMP));
        }
    }

    /// A bounce mushroom: its cap of three by three centred on `at`, on a stem down to the bottom.
    pub(crate) fn mushroom(&mut self, at: [i32; 3]) {
        let [x, y, z] = at;
        self.map.fill([x - 1, y, z - 1], [x + 1, y, z + 1], CAP);
        if y > 0 {
            self.map.fill([x, 0, z], [x, y - 1, z], STEM);
        }
    }

    /// A brazier: campfires across `half` rows each side of `at`'s, three columns long, on a
    /// pillar of the section's colour down to the bottom.
    pub(crate) fn brazier(&mut self, walk: &Walk, at: [i32; 3], half: i32) {
        let [x, y, z] = at;
        self.map
            .fill([x - 1, 0, z - half], [x + 1, y - 1, z + half], self.colour);
        self.map
            .fill([x - 1, y, z - half], [x + 1, y, z + half], BRAZIER);
        self.note(walk, Feat::Thermal { at, half });
    }

    /// A ring of ember blocks lying flat, two blocks out from `centre` on every side: a halo
    /// under the line of a glide, which no glider flies into.
    pub(crate) fn ring(&mut self, walk: &Walk, centre: [i32; 3]) {
        let [x, y, z] = centre;
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    self.map.set([x + dx, y, z + dz], Some(RING));
                }
            }
        }
        self.note(walk, Feat::Ring { centre });
    }

    /// Brings both lines to the same column at the same level, lays the merge across both and the
    /// checkpoint (or the finish), and cuts the map to what it holds.
    pub(crate) fn end(mut self, title: &'static str, mut lines: [Walk; 2]) -> Module {
        assert_eq!(lines[0].level, lines[1].level, "{title}: the lines meet");
        let x = lines[0].x.max(lines[1].x);
        for walk in &mut lines {
            let n = x - walk.x;
            if n > 0 {
                self.run(walk, n);
            }
        }
        let level = lines[0].level;
        self.floor(self.colour, [x, x + 1], level, [NORMAL[0], EXPERT[1]]);
        self.pad(title, x + 2, level)
    }

    /// Lays the merge of a module with no expert line, two columns across both lines east of
    /// `walk`, and the checkpoint (or the finish): `end` would lay the expert walk's floor in
    /// purple all the way, a shortcut.
    pub(crate) fn end_alone(mut self, title: &'static str, walk: Walk) -> Module {
        let x = walk.x;
        self.floor(self.colour, [x, x + 1], walk.level, [NORMAL[0], EXPERT[1]]);
        self.pad(title, x + 2, walk.level)
    }

    /// The checkpoint east of the column `x` at `level`, or the gold finish for the last section,
    /// and the cut map.
    pub(crate) fn pad(mut self, title: &'static str, x: i32, level: i32) -> Module {
        let (block, half) = if self.last {
            (GOLD, 2)
        } else {
            (CHECKPOINT, 1)
        };
        let low = if self.solid { 0 } else { level };
        self.map.fill(
            [x, low, MID - half],
            [x + 2 * half, level, MID + half],
            self.colour,
        );
        self.map.fill(
            [x, level, MID - half],
            [x + 2 * half, level, MID + half],
            block,
        );
        self.map.mark("checkpoint", [x + half, level + 1, MID]);
        let map = self.map.cut(x + 2 * half + 1);
        Module {
            title,
            map,
            feats: self.feats,
        }
    }
}

// La Piste (lime): the body. Gaps only a slide's long jump clears, walls of two only a mantle
// climbs, a high step where a roll saves time. Solid, from the bottom up.

/// The hurdles: on the level, long jumps over trenches and mantles up walls, and a high step
/// down; the expert line keeps high on narrow pillars, six long jumps in a row.
fn piste_hurdles() -> Module {
    let mut build = Build::new(0, 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 7);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.up(&mut normal);
    build.run(&mut normal, 6);
    build.rest(&normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.up(&mut normal);
    build.run(&mut normal, 6);
    build.down(&mut normal, 4);
    build.run(&mut normal, 3);
    let mut expert = build.walk(Line::Expert, 0);
    build.up(&mut expert);
    build.run(&mut expert, 4);
    for _ in 0..6 {
        build.gap(&mut expert, 4, 0, Jump::Long);
        build.run(&mut expert, 2);
    }
    build.down(&mut expert, 2);
    build.end(TITLES[0][0], [normal, expert])
}

/// The terraces: a climb of three walls with long jumps between, then a high step down; the
/// expert line climbs at once, jumping into each wall and mantling in the air, takes the high
/// step down at the top of the climb, and rolls its speed into slides and long jumps.
fn piste_terraces() -> Module {
    let mut build = Build::new(0, 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 3);
    build.up(&mut normal);
    build.run(&mut normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.up(&mut normal);
    build.run(&mut normal, 6);
    build.rest(&normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.up(&mut normal);
    build.run(&mut normal, 6);
    build.down(&mut normal, 4);
    build.run(&mut normal, 4);
    let mut expert = build.walk(Line::Expert, 0);
    for _ in 0..3 {
        build.gap(&mut expert, 2, 2, Jump::Sprint);
        build.run(&mut expert, 3);
    }
    build.down(&mut expert, 4);
    build.run(&mut expert, 6);
    build.gap(&mut expert, 4, 0, Jump::Long);
    build.run(&mut expert, 6);
    build.gap(&mut expert, 4, 0, Jump::Long);
    build.run(&mut expert, 4);
    build.end(TITLES[0][1], [normal, expert])
}

/// The chute: three walls up, then the normal line takes a high step down and two long jumps,
/// while the expert line climbs a fourth wall and slides down a chute of slabs into a gap only a
/// slide's long jump at the speed of the slope clears, to a landing lower still where a roll
/// adds to that speed.
fn piste_chute() -> Module {
    let mut build = Build::new(0, 0, true);
    let mut lines = [Line::Normal, Line::Expert].map(|line| build.walk(line, 0));
    for walk in &mut lines {
        build.run(walk, 1);
        for _ in 0..3 {
            build.up(walk);
            build.run(walk, 5);
        }
    }
    let [mut normal, mut expert] = lines;
    build.down(&mut normal, 4);
    build.run(&mut normal, 6);
    build.rest(&normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 6);
    build.up(&mut expert);
    build.run(&mut expert, 2);
    let jump = build.chute(&mut expert, 8);
    build.gap(&mut expert, 6, -2, jump);
    build.run(&mut expert, 10);
    build.end(TITLES[0][2], [normal, expert])
}

// La Cheminée (yellow): about 30 blocks up. Chimneys climbed by wall kicks, two a touch of the
// ground, and ice walls for the ice axes, which climb at 2 blocks/s: the normal line's faces at
// most 12 high, with a ledge on each to rest on, well within the axes' stamina (20 blocks). The
// expert line takes a tall flue instead of part of the ice, kicked up from wall to wall with the
// axes, more than twice as fast as they climb a face.

/// The flue: a chimney of three steps, then an ice wall of two faces; the expert line kicks up a
/// tall flue from wall to wall, and its ice is a single face.
fn cheminee_flue() -> Module {
    let mut build = Build::new(1, 0, false);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 2);
    build.chimney(&mut normal, &[4, 4, 4]);
    build.run(&mut normal, 5);
    build.rest(&normal, 5);
    build.faces(&mut normal, ICE, &[9, 9]);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 2);
    build.flue(&mut expert, 18);
    build.run(&mut expert, 5);
    build.faces(&mut expert, ICE, &[12]);
    build.end(TITLES[1][0], [normal, expert])
}

/// The icefall: the ice first, two faces with a ledge between, then a chimney to the top; the
/// expert line climbs a single face and kicks up a taller flue.
fn cheminee_icefall() -> Module {
    let mut build = Build::new(1, 0, false);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 2);
    build.faces(&mut normal, ICE, &[10, 10]);
    build.run(&mut normal, 3);
    build.rest(&normal, 3);
    build.chimney(&mut normal, &[4, 3, 3]);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 2);
    build.faces(&mut expert, ICE, &[12]);
    build.run(&mut expert, 4);
    build.flue(&mut expert, 18);
    build.end(TITLES[1][1], [normal, expert])
}

/// The steps: kicks and axes in turn, a chimney, a face, a chimney, a face; the expert line
/// kicks up one tall flue, climbs one face and mantles onto the top.
fn cheminee_steps() -> Module {
    let mut build = Build::new(1, 0, false);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 2);
    build.chimney(&mut normal, &[4, 4]);
    build.run(&mut normal, 2);
    build.faces(&mut normal, ICE, &[8]);
    build.run(&mut normal, 2);
    // on the top of the face too
    build.rest(&normal, 3);
    build.chimney(&mut normal, &[4, 4]);
    build.run(&mut normal, 2);
    build.faces(&mut normal, ICE, &[6]);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 2);
    build.flue(&mut expert, 18);
    build.run(&mut expert, 2);
    build.faces(&mut expert, ICE, &[10]);
    build.run(&mut expert, 2);
    build.up(&mut expert);
    build.end(TITLES[1][2], [normal, expert])
}

// Les Îles crochets (orange): islets over the void. Iron anchors lit by lanterns under small
// islets, within the grapple's reach, bounce mushrooms down below, and from the high islet where
// both lines meet a zipline, strung by the gameplay, down to the islet of the third checkpoint.

/// An islet of `block` from column `xs[0]` to `xs[1]` at `level` across `rows`.
fn islet(build: &mut Build, block: &'static str, xs: [i32; 2], level: i32, rows: [i32; 2]) {
    build.floor(block, xs, level, rows);
}

/// The high islet where both lines meet, from column `x` at `level`, six long, its zipline's top
/// post on a mast of three one column from its east end: the cable runs over the head of a player
/// on the last column, who catches it from under it; a floor a line laid there already stays. Then
/// the landing islet down the zipline, its post on a pillar of two at its east end, and the
/// checkpoint just past it.
fn iles_end(mut build: Build, title: &'static str, x: i32, level: i32, landing: i32) -> Module {
    let orange = COLOURS[2];
    let normal = build.walk(Line::Normal, level);
    for column in x..=x + 5 {
        for row in NORMAL[0]..=EXPERT[1] {
            if build.map.get([column, level, row]).is_none() {
                build.map.set([column, level, row], Some(orange));
            }
        }
    }
    build
        .map
        .fill([x + 4, level + 1, MID], [x + 4, level + 3, MID], POST);
    let top = [x + 4, level + 3, MID];
    build.map.mark("zip_top", top);
    // the landing, 32 columns on: the rider stops a little before the bottom post, over it
    let post = x + 37;
    islet(&mut build, orange, [post - 5, post], landing, NORMAL);
    build
        .map
        .fill([post, landing + 1, MID], [post, landing + 2, MID], orange);
    let bottom = [post, landing + 3, MID];
    build.map.set(bottom, Some(POST));
    build.map.mark("zip_bottom", bottom);
    build.note(&normal, Feat::Zip { top, bottom });
    build.pad(title, post + 1, landing)
}

/// The volley: a swing over the void to a long islet, then a swing off its end, at the top of
/// which an anchor high over the high islet is hooked and pulled up to; the expert line drops onto a
/// mushroom, hooks a high anchor at the top of its bounce, and flies from that swing onto the high
/// islet, which it slows down on along an apron.
fn iles_swings() -> Module {
    let orange = COLOURS[2];
    let mut build = Build::new(2, 10, false);
    let normal = build.walk(Line::Normal, 10);
    let expert = build.walk(Line::Expert, 10);
    islet(&mut build, orange, [3, 7], 10, NORMAL);
    build.anchor([13, 17, MID], orange);
    build.note(
        &normal,
        Feat::Swing {
            from: [7, 10, MID],
            anchor: [13, 17, MID],
            to: [18, 10, MID],
        },
    );
    islet(&mut build, orange, [18, 26], 10, NORMAL);
    build.rest_at([19, 10, MID]);
    build.anchor([32, 17, MID], orange);
    build.note(
        &normal,
        Feat::Swing {
            from: [26, 10, MID],
            anchor: [32, 17, MID],
            to: [50, 18, MID],
        },
    );
    build.anchor([51, 24, MID], orange);
    build.note(
        &normal,
        Feat::Rehook {
            from: [32, 17, MID],
            anchor: [51, 24, MID],
        },
    );
    let ez = expert.mid();
    build.mushroom([6, 3, ez]);
    build.anchor([16, 26, ez], EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::Catch {
            from: [2, 10, ez],
            cap: [6, 3, ez],
            anchor: [16, 26, ez],
        },
    );
    // the swing on it flings the expert far onto the high islet: an apron on to slow down on
    islet(&mut build, EXPERT_BLOCK, [50, 60], 18, EXPERT);
    iles_end(build, TITLES[2][0], 50, 18, 10)
}

/// The bounces: a mushroom up to an islet, a pull up its cliff onto the lip of a higher one, and
/// a swing down from it to where the lines meet; the expert line drops far onto a mushroom at
/// the bottom, hooks an anchor at the top of the bounce, hooks a second one at the top of that
/// swing, and lets go of it over its strip of the high islet.
fn iles_bounces() -> Module {
    let orange = COLOURS[2];
    let mut build = Build::new(2, 14, false);
    let normal = build.walk(Line::Normal, 14);
    let expert = build.walk(Line::Expert, 14);
    islet(&mut build, orange, [3, 7], 14, NORMAL);
    build.mushroom([10, 6, MID]);
    build.note(
        &normal,
        Feat::Bounce {
            from: [7, 14, MID],
            cap: [10, 6, MID],
            to: [14, 18, MID],
        },
    );
    islet(&mut build, orange, [14, 18], 18, NORMAL);
    // a cliff of the islet's block up to a lip of iron, six blocks higher
    build
        .map
        .fill([22, 18, NORMAL[0]], [28, 23, NORMAL[1]], orange);
    build.floor(orange, [22, 28], 24, NORMAL);
    build.lip(22, 24, NORMAL);
    build.rest_at([24, 24, MID]);
    build.note(
        &normal,
        Feat::Vault {
            from: [18, 18, MID],
            lip: [22, 24, MID],
        },
    );
    build.anchor([36, 29, MID], orange);
    build.note(
        &normal,
        Feat::Swing {
            from: [28, 24, MID],
            anchor: [36, 29, MID],
            to: [44, 18, MID],
        },
    );
    let ez = expert.mid();
    build.mushroom([7, 0, ez]);
    build.anchor([18, 29, ez], EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::Catch {
            from: [2, 14, ez],
            cap: [7, 0, ez],
            anchor: [18, 29, ez],
        },
    );
    build.anchor([38, 30, ez], EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::Rehook {
            from: [18, 29, ez],
            anchor: [38, 30, ez],
        },
    );
    // the expert's own strip of the high islet, a long one to land on fast
    islet(&mut build, EXPERT_BLOCK, [44, 54], 18, EXPERT);
    iles_end(build, TITLES[2][1], 44, 18, 8)
}

/// The archipelago: lanterns over the void, three anchors hooked one from the swing on the other
/// without a touch of the ground, then a mushroom up to the high islet; the expert line swings on
/// a long chain to a far anchor, and flies from that swing onto its strip of the high islet.
fn iles_archipelago() -> Module {
    let orange = COLOURS[2];
    let mut build = Build::new(2, 10, false);
    let normal = build.walk(Line::Normal, 10);
    let expert = build.walk(Line::Expert, 10);
    islet(&mut build, orange, [3, 6], 10, NORMAL);
    let anchors = [[12, 17, MID], [24, 18, MID], [35, 18, MID]];
    build.anchor(anchors[0], orange);
    build.note(
        &normal,
        Feat::Swing {
            from: [6, 10, MID],
            anchor: anchors[0],
            to: [38, 10, MID],
        },
    );
    for pair in anchors.windows(2) {
        build.anchor(pair[1], orange);
        build.note(
            &normal,
            Feat::Rehook {
                from: pair[0],
                anchor: pair[1],
            },
        );
    }
    islet(&mut build, orange, [38, 43], 10, NORMAL);
    build.rest_at([39, 10, MID]);
    let ez = expert.mid();
    build.anchor([12, 18, ez], EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::Swing {
            from: [2, 10, ez],
            anchor: [12, 18, ez],
            to: [38, 10, ez],
        },
    );
    build.anchor([30, 20, ez], EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::Rehook {
            from: [12, 18, ez],
            anchor: [30, 20, ez],
        },
    );
    islet(&mut build, EXPERT_BLOCK, [38, 43], 10, EXPERT);
    // the expert's own strip of the high islet, a long one to land on fast
    islet(&mut build, EXPERT_BLOCK, [49, 59], 18, EXPERT);
    // one mushroom across both lines up to the high islet
    build.map.fill([45, 2, NORMAL[0]], [47, 2, EXPERT[1]], CAP);
    build.map.fill([46, 0, MID], [46, 1, MID], STEM);
    for walk in [&normal, &expert] {
        let z = walk.mid();
        build.note(
            walk,
            Feat::Bounce {
                from: [43, 10, z],
                cap: [46, 2, z],
                to: [49, 18, z],
            },
        );
    }
    iles_end(build, TITLES[2][2], 49, 18, 10)
}

// Le Grand Vol (red): a launch, a glide with the Ember Wings, braziers whose thermals give the
// flaps back, halos of ember blocks lying under the best line, and the gold finish.

/// The red of the section, for its spires.
fn red() -> &'static str {
    COLOURS[3]
}

/// The finish of a glide module: the gold platform from column `x` at `level`.
fn vol_end(build: Build, title: &'static str, x: i32, level: i32) -> Module {
    build.pad(title, x, level)
}

/// The spire: climbed with the ice axes, a ledge half way, a glide over a brazier and two
/// rings; the expert line climbs a lower purple spire and keeps up with two flaps.
fn vol_spire() -> Module {
    let mut build = Build::new(3, 0, false);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 1);
    build.faces(&mut normal, red(), &[8, 8]);
    build.run(&mut normal, 2);
    build.rest(&normal, 3);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 1);
    build.faces(&mut expert, EXPERT_BLOCK, &[9]);
    build.run(&mut expert, 2);
    let finish = [42, 4, MID];
    build.note(
        &normal,
        Feat::Glide {
            from: [normal.x - 1, normal.level, MID],
            to: finish,
            flaps: 0,
        },
    );
    build.note(
        &expert,
        Feat::Glide {
            from: [expert.x - 1, expert.level, expert.mid()],
            to: [finish[0], finish[1], MID + 2],
            flaps: 2,
        },
    );
    build.brazier(&normal, [23, 2, MID + 2], 4);
    build.ring(&normal, [14, 11, MID]);
    build.ring(&normal, [30, 4, MID]);
    vol_end(build, TITLES[3][0], 42, 4)
}

/// The thermals: a chimney up to a tower, and a long glide over three braziers; the expert line
/// kicks up a short purple chimney and needs two flaps.
fn vol_thermals() -> Module {
    let mut build = Build::new(3, 6, false);
    let mut normal = build.walk(Line::Normal, 6);
    build.run(&mut normal, 1);
    build.chimney(&mut normal, &[4, 4, 4]);
    build.run(&mut normal, 2);
    build.rest(&normal, 3);
    let mut expert = build.walk(Line::Expert, 6);
    build.run(&mut expert, 1);
    build.chimney(&mut expert, &[5]);
    build.run(&mut expert, 2);
    let finish = 70;
    build.note(
        &normal,
        Feat::Glide {
            from: [normal.x - 1, normal.level, MID],
            to: [finish, 6, MID],
            flaps: 0,
        },
    );
    build.note(
        &expert,
        Feat::Glide {
            from: [expert.x - 1, expert.level, expert.mid()],
            to: [finish, 6, MID + 2],
            flaps: 2,
        },
    );
    for x in [26, 42, 58] {
        build.brazier(&normal, [x, 1, MID + 2], 4);
    }
    build.ring(&normal, [34, 11, MID]);
    build.ring(&normal, [50, 6, MID]);
    vol_end(build, TITLES[3][1], finish, 6)
}

/// The canyon: a spire climbed with the ice axes, a glide down a canyon of red walls over two
/// rings and a brazier; the expert line jumps onto a mushroom by the start and opens its wings
/// at the top of the bounce.
fn vol_canyon() -> Module {
    let mut build = Build::new(3, 0, false);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 1);
    build.faces(&mut normal, red(), &[12, 6]);
    build.run(&mut normal, 2);
    build.rest(&normal, 3);
    let expert = build.walk(Line::Expert, 0);
    let ez = expert.mid();
    // a purple rim around the mushroom, level with the fork, to jump onto it from
    build
        .map
        .fill([3, 0, EXPERT[0] - 1], [7, 0, EXPERT[1] + 1], EXPERT_BLOCK);
    build.mushroom([5, 0, ez]);
    build.note(&expert, Feat::Launch { cap: [5, 0, ez] });
    let finish = 56;
    build.note(
        &normal,
        Feat::Glide {
            from: [normal.x - 1, normal.level, MID],
            to: [finish, 2, MID],
            flaps: 0,
        },
    );
    build.note(
        &expert,
        Feat::Glide {
            from: [5, 0, ez],
            to: [finish, 2, MID + 2],
            flaps: 1,
        },
    );
    // the canyon: a wall on each side, from the foot of the spire to the finish
    for z in [0, WIDTH - 1] {
        build.map.fill([12, 0, z], [finish - 4, 16, z], red());
    }
    build.brazier(&normal, [30, 2, MID + 1], 4);
    build.ring(&normal, [22, 10, MID]);
    build.ring(&normal, [42, 2, MID]);
    vol_end(build, TITLES[3][2], finish, 2)
}
