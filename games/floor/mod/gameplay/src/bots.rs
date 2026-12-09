//! Collapse's bots: they keep moving over snow still whole, away from what crumbles and from
//! the edge, and dig the snow under a player near them. Each has its way: a timid one keeps to
//! the middle of the floor, which everyone crumbles; a weak one sees worse where the snow holds;
//! some dig under every player they can, some never. Left on a few blocks of snow, a nervous one
//! panics, jumping where it should walk.

use common::FLOORS;
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{pos, Floor, Step};

/// How far a bot looks for its next cell, in blocks across, and how often it chooses one, in
/// ticks: the snow it stands on falls a second after it stepped on it.
const REACH: i32 = 5;
const THINK_TICKS: u64 = 12;
/// How near a player must be for a bot to dig under it, from its eyes to the cell.
const DIG_REACH: f32 = 4.0;
/// What `BotMind::step` holds: the bot walks, or panics and jumps until `BotMind::until`.
const WALK: u32 = 0;
const PANIC: u32 = 1;
/// How long a panic lasts, in ticks, and how many blocks of sound snow within two of the bot
/// leave it calm.
const PANIC_TICKS: (u64, u64) = (8, 18);
const CALM_AROUND: usize = 4;
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const TIMID: u64 = 0xF001;
const DIGGER: u64 = 0xF002;
const PANICS: u64 = 0xF101;
const PAUSE: u64 = 0xF102;
const PANIC_LENGTH: u64 = 0xF103;

impl Floor {
    /// Whether the cell `cell` of a floor is snow that does not crumble yet.
    fn sound(&self, cell: [i32; 3]) -> bool {
        world::get_block(pos(cell)) == self.blocks.snow
            && !self.crumbling.iter().any(|(other, _)| *other == cell)
            && world::get_block(pos([cell[0], cell[1] + 1, cell[2]])) == AIR
            && world::get_block(pos([cell[0], cell[1] + 2, cell[2]])) == AIR
    }

    /// The next cell of `bot`, whose feet are on the floor `floor` over `here`: sound snow a few
    /// blocks away, with sound snow around it, nearer the middle of the floor than its edge,
    /// the more so as `fear` (0.35 for most) is high; `blur` is how much chance weighs against
    /// what the bot sees (3 for most, more for a weak one).
    fn next_cell(
        &self,
        bot: PlayerId,
        now: u64,
        floor: i32,
        here: [i32; 3],
        fear: f32,
        blur: f32,
    ) -> Option<[i32; 3]> {
        let mut best = None;
        let mut best_score = f32::MIN;
        for dx in -REACH..=REACH {
            for dz in -REACH..=REACH {
                let far = ((dx * dx + dz * dz) as f32).sqrt();
                if !(2.0..=REACH as f32 + 0.5).contains(&far) {
                    continue;
                }
                let cell = [here[0] + dx, floor, here[2] + dz];
                if !self.sound(cell) {
                    continue;
                }
                let around = [[1, 0], [-1, 0], [0, 1], [0, -1]]
                    .iter()
                    .filter(|[x, z]| self.sound([cell[0] + x, floor, cell[2] + z]))
                    .count() as f32;
                let edge = ((cell[0] * cell[0] + cell[2] * cell[2]) as f32).sqrt();
                let seed = bot ^ now.rotate_left(17) ^ ((cell[0] as u64) << 32) ^ cell[2] as u64;
                let score = around * 2.0 - edge * fear + bot_ai::chance(seed) * blur;
                if score > best_score {
                    best_score = score;
                    best = Some(cell);
                }
            }
        }
        best
    }

    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let up = self.runners.iter().any(|r| r.player == bot && !r.out);
        let feet = bot_ai::feet(ctx, bot);
        // the floor it stands on, none in the air
        let floor = feet.and_then(|feet| {
            FLOORS
                .iter()
                .copied()
                .find(|&y| feet.y >= y as f32 + 0.9 && feet.y <= y as f32 + 1.2)
        });
        let (Some(feet), Some(floor), true, Step::Running) = (feet, floor, up, self.step) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let now = ctx.elapsed_ticks();
        let here = [feet.x.floor() as i32, floor, feet.z.floor() as i32];
        let mut mind: BotMind = ctx.mind(bot);
        let status = ctx.host.bot_status(bot);
        let goal_lost = mind.cell.is_none_or(|cell| !self.sound(cell));
        let think = goal_lost
            || now >= mind.until
            || status.is_some_and(|status| status.arrived || status.stuck);
        let panicking = mind.step == PANIC && now < mind.until;
        if think && !panicking {
            let temper = ctx.temper(bot);
            let timid = bot_ai::leaning(bot, TIMID) < 0.2 + 0.2 * temper.caution;
            let fear = if timid { 1.2 } else { 0.35 };
            let blur = 2.0 + 4.0 * (1.0 - temper.skill).clamp(0.0, 1.0) + 2.0 * temper.tilt;
            mind.cell = self.next_cell(bot, now, floor, here, fear, blur);
            mind.until = now + THINK_TICKS;
            mind.step = WALK;
            // a moment's doubt before going on: never long, the snow does not wait
            if let Some(ticks) = bot_ai::hesitation(ctx, bot, PAUSE) {
                mind.until += ticks.min(6);
            }
            // a few blocks of snow left around it: a nervous one panics and jumps
            let around = (-2..=2)
                .flat_map(|dx| (-2..=2).map(move |dz| [here[0] + dx, floor, here[2] + dz]))
                .filter(|&cell| self.sound(cell))
                .count();
            if around < CALM_AROUND && bot_ai::blunders(ctx, bot, PANICS) {
                mind.step = PANIC;
                let (least, most) = PANIC_TICKS;
                let length = bot_ai::roll(ctx, bot, PANIC_LENGTH) * (most - least) as f32;
                mind.until = now + least + length as u64;
            }
        }
        // dig under a player near, once in a while
        let eyes = bot_ai::v(feet.x, feet.y + 1.6, feet.z);
        let others = self
            .runners
            .iter()
            .filter(|r| !r.out && r.player != bot)
            .map(|r| r.player)
            .collect::<Vec<_>>();
        let dig = bot_ai::nearest(ctx, eyes, others, bot)
            .filter(|_| {
                // some dig whenever they can, some never, most one time in two
                let digger = bot_ai::leaning(bot, DIGGER);
                digger < 0.3 || (digger < 0.85 && (now / 30 + bot).is_multiple_of(2))
            })
            .and_then(|(prey, _)| bot_ai::feet(ctx, prey))
            .filter(|prey| (prey.y - (floor as f32 + 1.0)).abs() < 0.3)
            .map(|prey| [prey.x.floor() as i32, floor, prey.z.floor() as i32])
            .filter(|&cell| {
                world::get_block(pos(cell)) == self.blocks.snow
                    && bot_ai::distance(eyes, bot_ai::on_top(cell)) <= DIG_REACH
            });
        let orders = Orders {
            goal: mind.cell.map(bot_ai::on_top),
            sprint: true,
            jump: mind.step == PANIC && now < mind.until,
            mine: dig.map(pos),
            ..standing()
        };
        ctx.host.order_bot(bot, &orders);
        ctx.set_mind(bot, mind);
    }
}
