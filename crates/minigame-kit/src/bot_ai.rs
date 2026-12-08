//! What the games' bots share ([`Game::bot_tick`](crate::Game::bot_tick)): a little memory per
//! bot, kept by the kit ([`BotMind`], [`Ctx::mind`](crate::Ctx::mind)), a noise to vary them,
//! and the orders of the usual moves.

use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::{world, BlockPos, PlayerId, Vec3, AIR};
use serde::{Deserialize, Serialize};

use crate::game::Ctx;

/// What a bot remembers from a tick to the next: where it goes and until when it keeps it, the
/// player it is after, a cell it works on, and a number of the game's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BotMind {
    pub goal: Option<[f32; 3]>,
    /// The tick of the round ([`Ctx::elapsed_ticks`](crate::Ctx::elapsed_ticks)) it thinks
    /// again at.
    pub until: u64,
    pub target: Option<PlayerId>,
    pub cell: Option<[i32; 3]>,
    pub step: u32,
}

/// How a bot feels and plays now, which the tactics of a game may follow
/// ([`Ctx::temper`](crate::Ctx::temper)): a habitant's comes from its level for the round and its
/// mood (`docs/HABITANTS.md`); a bot of the kit has the default, an average player at ease.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Temper {
    /// How well it plays, 0 a beginner, 0.5 an average player, 1 a very good one: its level for
    /// the round times what its mood lets it show.
    pub skill: f32,
    /// How carefully it plays, 0–1: fleeing at low health, keeping off the edges.
    pub caution: f32,
    /// How sure of itself it is, 0–1.
    pub confidence: f32,
    /// How annoyed it is, 0–1: rash, it takes worse decisions.
    pub tilt: f32,
    /// How tired it is, 0–1.
    pub fatigue: f32,
}

impl Default for Temper {
    fn default() -> Self {
        Self {
            skill: 0.5,
            caution: 0.5,
            confidence: 0.5,
            tilt: 0.0,
            fatigue: 0.0,
        }
    }
}

/// A number from `seed`, the same for the same seed (splitmix64): to vary the bots without a
/// state.
pub fn noise(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A number in `0.0..1.0` from `seed`.
pub fn chance(seed: u64) -> f32 {
    (noise(seed) >> 40) as f32 / (1u64 << 24) as f32
}

pub fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

pub fn v_of([x, y, z]: [f32; 3]) -> Vec3 {
    v(x, y, z)
}

pub fn cell(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { x, y, z }
}

/// The feet of a player standing on the block `under`, in the middle of it.
pub fn on_top(under: [i32; 3]) -> Vec3 {
    v(
        under[0] as f32 + 0.5,
        under[1] as f32 + 1.0,
        under[2] as f32 + 0.5,
    )
}

/// The distance across (x, z) from `a` to `b`.
pub fn across(a: Vec3, b: Vec3) -> f32 {
    ((a.x - b.x).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

pub fn distance(a: Vec3, b: Vec3) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// The feet of `player` (`position` is the centre of its body).
pub fn feet(ctx: &Ctx, player: PlayerId) -> Option<Vec3> {
    let at = ctx.host.position(player)?;
    Some(v(at.x, at.y - 0.9, at.z))
}

/// The block under the feet `feet`.
pub fn under(feet: Vec3) -> [i32; 3] {
    [
        feet.x.floor() as i32,
        (feet.y - 0.05).floor() as i32,
        feet.z.floor() as i32,
    ]
}

/// Orders that walk to `goal`.
pub fn go_to(goal: Vec3, sprint: bool) -> Orders {
    Orders {
        goal: Some(goal),
        sprint,
        ..standing()
    }
}

/// Orders that run straight at `goal` over gaps, as a player along a course of jumps: it jumps
/// where its next step has no ground under it, or a block in its way. No search of a way: the
/// game gives the next platform as `goal`, and brings the bot back when it falls.
pub fn leap(feet: Vec3, goal: Vec3) -> Orders {
    let far = across(feet, goal);
    let ahead = if far > 0.0 {
        // a tick late (the orders go with the next input) and a sprinting step on: it jumps
        // with its feet near the edge
        let reach = 0.4 / far;
        v(
            feet.x + (goal.x - feet.x) * reach,
            feet.y,
            feet.z + (goal.z - feet.z) * reach,
        )
    } else {
        feet
    };
    let block = |y: f32| {
        world::get_block(cell(
            ahead.x.floor() as i32,
            y.floor() as i32,
            ahead.z.floor() as i32,
        ))
    };
    // no ground a step ahead, or a step up to take
    let gap = block(feet.y - 0.5) == AIR && far > 0.9;
    let step = block(feet.y + 0.5) != AIR;
    Orders {
        goal: Some(goal),
        direct: true,
        sprint: true,
        jump: gap || step,
        ..standing()
    }
}

/// Orders that go after `target` and strike it, sprinting.
pub fn hunt(target: PlayerId) -> Orders {
    Orders {
        attack: Some(target),
        sprint: true,
        ..standing()
    }
}

/// The nearest of `among` to `from` that is connected, but `except`, with its distance.
pub fn nearest(
    ctx: &Ctx,
    from: Vec3,
    among: impl IntoIterator<Item = PlayerId>,
    except: PlayerId,
) -> Option<(PlayerId, f32)> {
    among
        .into_iter()
        .filter(|&player| player != except)
        .filter_map(|player| {
            let at = ctx.host.position(player)?;
            Some((player, distance(from, at)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}
