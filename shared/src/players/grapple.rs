//! The chain grapple, worn in the active slot (`accessories::ACTIVE_SLOT`), and its two verbs on
//! the key of the accessory (`NetworkAction::UseAccessory`): a press throws the hook along the
//! look and it holds on its own, so that the player swings under it; held, the chain pulls the
//! player in. A press of jump lets go, with a hop. Nothing happens that the player did not ask
//! for: the length of the press chooses the verb, never where the hook caught.
//!
//! What makes it readable and forgiving (`docs/design/grapple.md`):
//! - the hook catches on the first block a player cannot walk through within the tier's reach,
//!   along the look, or, when that ray catches nothing, on the nearest point within a narrow cone
//!   around it (`aim_hook`);
//! - a chain caught longer than its swing allows takes itself in, so that the arc passes a block
//!   over the ground (`swing_length`): a hook thrown from the ground lifts the player;
//! - the speed going away from the hook turns along the chain, whole: a hook caught in a fall
//!   swings on at its speed;
//! - the movement keys push the swing along its arc, toward where they lead, and only while the
//!   player goes that way: held, they grow it (`swing`); back calms it, sneak lets the chain out;
//! - a pull that reaches a hook on the top of a block, or on its side within
//!   `GRAPPLE_LEDGE_LIP` under its top, sets the player down on it (`vault`).
//!
//! The light tether is the grapple's later tier (`GrappleTier`): the same hook, a reach of
//! `TETHER_REACH`, its chain a beam of light (`Rope::light`).
//!
//! The rope is part of the movement (`Footwork::rope`), which the client predicts and replays:
//! everything here is arithmetic and square roots, over ms of input, so that the client and the
//! server agree to the bit.
//!
//! The hook is thrown and holds in the world (`update_grapple`); the chain swings the player in
//! the frame of its gravity (`reel`, `swing`, `hold_rope`, `tighten_rope`, `vault`), the anchor
//! turned into it with the player (`Turned::enter`), so that a player on a wall or a ceiling of
//! the gravity crystals swings under its hook along its own down.

use bevy::prelude::*;

use super::{
    accessories::AccessoryMove,
    constants::{
        GRAPPLE_CLEARANCE, GRAPPLE_HOLD_MS, GRAPPLE_HOP, GRAPPLE_LEDGE_LIP, GRAPPLE_LET_OUT,
        GRAPPLE_LIFT, GRAPPLE_MIN_SWING, GRAPPLE_PULL_RAMP_MS, GRAPPLE_PULL_START,
        GRAPPLE_PULL_TOP, GRAPPLE_PUMP, GRAPPLE_REACH, GRAPPLE_STEADY, GRAPPLE_THROW_MS,
        GRAPPLE_VAULT_EXIT, GRAPPLE_VAULT_REACH, ROPE_MAX_PULL, ROPE_MIN_LENGTH, TETHER_REACH,
    },
    movement::Mantle,
    turned::Turned,
    Player,
};
use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    players::ViewMode,
    world::{
        raycast::{raycast_colliding_face, FaceDirectionExt},
        BlockHitbox, ChunkMap, ItemId,
    },
};

/// The chain of a grapple whose hook caught: where, in which block, and how long it is, from the
/// hook to the centre of the player's box.
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Rope {
    /// Where the hook caught, on the face of `block`.
    pub anchor: Vec3,
    /// The block the hook holds on to: the rope breaks if it goes.
    pub block: IVec3,
    /// The length of the chain, at least `ROPE_MIN_LENGTH`.
    pub length: f32,
    /// Whether it is the beam of a light tether (`GrappleTier::TETHER`), drawn as light.
    #[serde(default)]
    pub light: bool,
    /// The face of `block` the hook caught on, outward, in the world.
    #[serde(default)]
    pub face: IVec3,
    /// The length the chain takes itself in to, at `GRAPPLE_LIFT`, for its swing to pass over
    /// the blocks (`swing_length`).
    #[serde(default)]
    pub lift_to: Option<f32>,
    /// Where a pull sets the player down, a point of the world: the centre of its box standing
    /// on top of the block the hook holds (`ledge_stand`).
    #[serde(default)]
    pub ledge: Option<Vec3>,
    /// Whether the hook caught in this input, and the swing and the ledge are still to be worked
    /// out in the frame of the player (`settle`).
    #[serde(default)]
    pub fresh: bool,
}

impl Rope {
    /// A chain of `length` caught at `anchor`, on the face `face` of `block`.
    pub fn new(anchor: Vec3, block: IVec3, face: IVec3, length: f32, light: bool) -> Self {
        Self {
            anchor,
            block,
            length: length.max(ROPE_MIN_LENGTH),
            light,
            face,
            lift_to: None,
            ledge: None,
            fresh: true,
        }
    }
}

/// How far a grapple reaches: the chain grapple's, and the light tether's, its later tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrappleTier {
    /// How far the hook reaches from the eyes, in blocks.
    pub reach: f32,
    pub light: bool,
}

impl GrappleTier {
    pub const CHAIN: Self = Self {
        reach: GRAPPLE_REACH,
        light: false,
    };
    pub const TETHER: Self = Self {
        reach: TETHER_REACH,
        light: true,
    };

    /// The tier of the grapple `item` is, if it is one.
    pub fn of(item: ItemId) -> Option<Self> {
        match item {
            ItemId::ChainGrapple => Some(Self::CHAIN),
            ItemId::LightTether => Some(Self::TETHER),
            _ => None,
        }
    }

    /// The tier of the chain `rope`.
    pub fn of_rope(rope: &Rope) -> Self {
        if rope.light {
            Self::TETHER
        } else {
            Self::CHAIN
        }
    }
}

/// Where a hook catches: the block, the point of its box hit, and the face it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hook {
    pub block: IVec3,
    pub point: Vec3,
    /// The face hit, outward, in the world.
    pub face: IVec3,
    /// Whether the ray along the look caught nothing, and the cone around it found the point.
    pub assisted: bool,
}

/// The cone a hook searches when the ray along the look catches nothing: rings of rays at 1.5°,
/// 3° and 4.5° from it, of 8, 12 and 16 rays, as `(cos, sin)` of the angle off the look and of
/// each ray's turn about it. Written out, not computed, so that every machine finds the same rays.
const CONE_RINGS: [((f32, f32), &[(f32, f32)]); 3] = [
    ((0.999_657_3, 0.026_176_95), &TURNS_8),
    ((0.998_629_5, 0.052_335_96), &TURNS_12),
    ((0.996_917_3, 0.078_459_1), &TURNS_16),
];
/// cos 45°.
const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
const TURNS_8: [(f32, f32); 8] = [
    (1.0, 0.0),
    (H, H),
    (0.0, 1.0),
    (-H, H),
    (-1.0, 0.0),
    (-H, -H),
    (0.0, -1.0),
    (H, -H),
];
const TURNS_12: [(f32, f32); 12] = [
    (1.0, 0.0),
    (0.866_025_4, 0.5),
    (0.5, 0.866_025_4),
    (0.0, 1.0),
    (-0.5, 0.866_025_4),
    (-0.866_025_4, 0.5),
    (-1.0, 0.0),
    (-0.866_025_4, -0.5),
    (-0.5, -0.866_025_4),
    (0.0, -1.0),
    (0.5, -0.866_025_4),
    (0.866_025_4, -0.5),
];
const TURNS_16: [(f32, f32); 16] = [
    (1.0, 0.0),
    (0.923_879_5, 0.382_683_4),
    (H, H),
    (0.382_683_4, 0.923_879_5),
    (0.0, 1.0),
    (-0.382_683_4, 0.923_879_5),
    (-H, H),
    (-0.923_879_5, 0.382_683_4),
    (-1.0, 0.0),
    (-0.923_879_5, -0.382_683_4),
    (-H, -H),
    (-0.382_683_4, -0.923_879_5),
    (0.0, -1.0),
    (0.382_683_4, -0.923_879_5),
    (H, -H),
    (0.923_879_5, -0.382_683_4),
];

/// The first block a player cannot walk through hit along `direction` from `origin` within
/// `reach` (a vine, a flower or water let it through), as `Hook`.
fn hook_ray(world_map: &ChunkMap, origin: Vec3, direction: Vec3, reach: f32) -> Option<Hook> {
    let (block, point, face) = raycast_colliding_face(world_map, origin, direction, reach)?;
    (point.distance(origin) <= reach).then_some(Hook {
        block,
        point,
        face: face.to_ivec3(),
        assisted: false,
    })
}

/// Where a hook thrown from `origin` along `direction` catches within `reach`: on the first
/// block along it, or, when that ray catches nothing, on the nearest point the rays of the
/// smallest ring of the cone that catches anything find (`CONE_RINGS`).
pub fn aim_hook(world_map: &ChunkMap, origin: Vec3, direction: Vec3, reach: f32) -> Option<Hook> {
    let direction = direction.normalize_or_zero();
    if direction == Vec3::ZERO {
        return None;
    }
    if let Some(hook) = hook_ray(world_map, origin, direction, reach) {
        return Some(hook);
    }
    // Two directions across the look, to turn the rays about it
    let right = direction.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
    let up = right.cross(direction);
    for ((cos, sin), turns) in CONE_RINGS {
        let found = turns
            .iter()
            .filter_map(|(turn_cos, turn_sin)| {
                let off = (right * *turn_cos + up * *turn_sin) * sin;
                hook_ray(world_map, origin, direction * cos + off, reach)
            })
            .fold(None::<Hook>, |best, hook| match best {
                Some(best)
                    if best.point.distance_squared(origin)
                        <= hook.point.distance_squared(origin) =>
                {
                    Some(best)
                }
                _ => Some(hook),
            });
        if let Some(hook) = found {
            return Some(Hook {
                assisted: true,
                ..hook
            });
        }
    }
    None
}

/// Where the hook of `player` is thrown from, and along what, looking as `look` (the player's
/// look, `ViewMode::look`) in `view_mode`: from the eyes in first person, from the centre of the
/// body in third person, as the hand's aim (`raycast::aim_ray`), but never from the camera the
/// client sends, which it may put anywhere.
pub fn throw_ray(player: &Player, look: &Transform, view_mode: ViewMode) -> (Vec3, Vec3) {
    let origin = match view_mode {
        ViewMode::FirstPerson => player.eye_position(),
        ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player.position,
    };
    let direction = look.rotation.mul_vec3(Vec3::NEG_Z).normalize_or_zero();
    (origin, direction)
}

/// Where the hook of the grapple of `tier` that `player` wears would catch if thrown now,
/// looking as `look` in `view_mode`: the client's mark on it.
pub fn aimed_hook(
    player: &Player,
    world_map: &ChunkMap,
    look: &Transform,
    view_mode: ViewMode,
    tier: GrappleTier,
) -> Option<Hook> {
    let (origin, direction) = throw_ray(player, look, view_mode);
    aim_hook(world_map, origin, direction, tier.reach)
}

/// Whether the hook of `rope` still holds: its block is loaded, and a player still cannot walk
/// through it. The server breaks or replaces the block; the client learns it with the chunk.
fn holds(rope: &Rope, world_map: &ChunkMap) -> bool {
    world_map
        .get_block(rope.block)
        .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None))
}

/// The grapple worn in the active slot on the key of the accessory, `tapped` when it went down
/// in this input: a press throws the hook along the look, and on the chain throws it again, the
/// old chain let go only if the new hook catches. Held, the key counts toward the pull
/// (`Footwork::grapple_held_ms`, `reel`). A press of jump lets the chain go, with a hop in the
/// air: returns whether it did, so that the press opens no wings and jumps no air jump. The chain
/// is let go too when the grapple leaves the active slot, when its block goes, in creative
/// flight, on a mount, a seat or a bed, or when a rule forbids it (`Player::may`, the rule
/// `grappling`).
pub fn update_grapple(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
    tapped: bool,
) -> bool {
    let delta_ms = action.delta_ms.min(super::movement::MAX_FRAME_DELTA_MS) as u32;
    let held = action.is_pressed(NetworkAction::UseAccessory);
    let footwork = &mut player.footwork;
    footwork.throw_ms = footwork.throw_ms.saturating_sub(delta_ms);
    footwork.grapple_held_ms = if held {
        footwork.grapple_held_ms.saturating_add(delta_ms)
    } else {
        0
    };
    let tier = player.inventory.active().and_then(GrappleTier::of);
    let may = tier.is_some()
        && !player.is_flying
        && player.may(AccessoryMove::Grapple)
        && player.riding.is_none()
        && player.sitting.is_none()
        && player.sleeping.is_none();
    if let Some(rope) = player.footwork.rope {
        // A grapple of another tier put in the active slot lets the chain go
        let same = tier.is_some_and(|tier| tier.light == rope.light);
        if !may || !same || !holds(&rope, world_map) {
            drop_chain(player);
            return false;
        }
        if action.is_pressed(NetworkAction::Glide) {
            let_go(player);
            return true;
        }
    }
    let Some(tier) = tier.filter(|_| may && tapped) else {
        return false;
    };
    let (origin, direction) = throw_ray(player, &action.camera, action.view_mode);
    match aim_hook(world_map, origin, direction, tier.reach) {
        Some(hook) => {
            carry_the_walk(player, action);
            catch(player, hook, tier);
        }
        // A miss shows the hook fly out and back; on the chain, the chain stays
        None if player.footwork.rope.is_none() => player.footwork.throw_ms = GRAPPLE_THROW_MS,
        None => {}
    }
    false
}

/// Puts into the velocity of a player in the air the walk its keys add to it (`speed`): on the
/// chain the keys walk no more, so that a runner jumping off a ledge swings at the speed it ran.
fn carry_the_walk(player: &mut Player, action: &PlayerFrameInput) {
    if player.on_ground {
        return;
    }
    let direction = super::movement::wished_direction(player, action).with_y(0.0);
    let speed = super::movement::speed(player, false, false);
    let local = player.gravity.to_local(player.velocity);
    let along = local.dot(direction).max(0.0);
    let walk = (speed - along).max(0.0);
    player.velocity += player.gravity.to_world(direction * walk);
}

/// Puts the chain of `tier` on `hook`, as long as from it to the player: the speed going away
/// from the hook, which the chain stops, turns along it, whole, in the air. The wings fold.
fn catch(player: &mut Player, hook: Hook, tier: GrappleTier) {
    let length = hook.point.distance(player.position);
    let out = (player.position - hook.point).normalize_or_zero();
    let outward = player.velocity.dot(out);
    if outward > 0.0 && !player.on_ground {
        let speed = player.velocity.length();
        let along = player.velocity - out * outward;
        let kept = along.length();
        player.velocity = if kept > 0.5 {
            along * (speed / kept)
        } else {
            along
        };
    }
    let footwork = &mut player.footwork;
    footwork.rope = Some(Rope::new(
        hook.point, hook.block, hook.face, length, tier.light,
    ));
    footwork.throw_ms = GRAPPLE_THROW_MS;
    footwork.pull_ms = 0;
    footwork.pulling = false;
    // The chain takes the player out of its glide: it opens again with a press of jump
    player.is_gliding = false;
    player.footwork.dive_ms = 0;
}

/// Lets the chain go, as it breaks: the player goes on at its speed.
fn drop_chain(player: &mut Player) {
    let footwork = &mut player.footwork;
    footwork.rope = None;
    footwork.pulling = false;
    footwork.pull_ms = 0;
}

/// Lets the chain go on a press of jump: in the air, with a hop up the frame of the player's
/// gravity (`GRAPPLE_HOP`), its speed across kept, and the press spent; on the ground, the press
/// jumps as ever.
fn let_go(player: &mut Player) {
    drop_chain(player);
    if player.on_ground {
        return;
    }
    let mut velocity = player.gravity.to_local(player.velocity);
    velocity.y = velocity.y.max(0.0) + GRAPPLE_HOP;
    player.velocity = player.gravity.to_world(velocity);
    player.fall_distance = 0.0;
    player.footwork.jump_spent = true;
    player.footwork.jump_buffer_ms = 0;
}

/// Works out, in the input the hook caught, in the frame of the player: how short the chain must
/// be for its swing to pass over the blocks (`swing_length`), and the ledge a pull would set the
/// player down on (`ledge_stand`).
fn settle(player: &mut Player, world_map: &Turned) {
    let Some(rope) = player.footwork.rope.filter(|rope| rope.fresh) else {
        return;
    };
    let face = world_map.to_local(rope.face.as_vec3());
    let block = world_map.gravity.cell_to_local(rope.block);
    let lift_to = swing_length(player, world_map, rope.anchor, rope.length);
    let ledge =
        ledge_stand(player, world_map, rope.anchor, block, face).map(|at| world_map.to_world(at));
    player.footwork.rope = Some(Rope {
        lift_to,
        ledge,
        fresh: false,
        ..rope
    });
}

/// The length, shorter than `length`, a chain from `anchor` (a point of the frame) must take
/// itself in to for the swing of `player` under it, from where it is through the bottom and up
/// as high on the other side, to keep its box and `GRAPPLE_CLEARANCE` under its feet out of the
/// blocks around its bottom (elsewhere, its box only); failing that, for the way down to the
/// bottom only. None when the swing passes as it is, when the player is not under the hook, or
/// when no swing of at least `GRAPPLE_MIN_SWING` passes. The arc is walked by directions between the chain and the vertical, normalized, never
/// by angles: arithmetic and square roots only.
pub fn swing_length(player: &Player, world_map: &Turned, anchor: Vec3, length: f32) -> Option<f32> {
    let offset = player.position - anchor;
    if offset.y > -0.25 || length <= GRAPPLE_MIN_SWING {
        return None;
    }
    let start = offset.normalize();
    let mirror = Vec3::new(-start.x, start.y, -start.z);
    let clear = |at: Vec3| {
        !world_map.collides(&at, player)
            && !world_map.collides(&(at - Vec3::Y * GRAPPLE_CLEARANCE), player)
    };
    // Only the bottom of the swing needs the room under the feet, from a quarter of the way down
    // to a quarter of the way up: elsewhere its box clear is enough, so that a player jumping
    // off the edge of a ledge swings away from it at once, and one swinging up to a ledge lands
    // on it
    let passes = |length: f32, steps: usize| {
        (0..=steps).all(|k| {
            let direction = if k <= 8 {
                start.lerp(Vec3::NEG_Y, k as f32 / 8.0)
            } else {
                Vec3::NEG_Y.lerp(mirror, (k - 8) as f32 / 8.0)
            };
            let at = anchor + direction.normalize_or(Vec3::NEG_Y) * length;
            if !(3..=10).contains(&k) {
                !world_map.collides(&at, player)
            } else {
                clear(at)
            }
        })
    };
    for steps in [16, 8] {
        let mut shorter = length;
        while shorter >= GRAPPLE_MIN_SWING {
            if passes(shorter, steps) {
                return (shorter < length - 0.1).then_some(shorter);
            }
            shorter -= 0.5;
        }
    }
    None
}

/// Where `player` stands, the centre of its box in the frame, once a pull sets it down on the
/// block `cell` a hook caught at `anchor` on the face `face` (all of the frame): on top of it,
/// when the hook caught on its top, or on its side within `GRAPPLE_LEDGE_LIP` under the top of
/// its column; if its box fits there.
pub fn ledge_stand(
    player: &Player,
    world_map: &Turned,
    anchor: Vec3,
    cell: IVec3,
    face: Vec3,
) -> Option<Vec3> {
    let solid = |cell: IVec3| {
        world_map
            .get_block(cell)
            .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None))
    };
    // A hook on the very edge of a lip may be said to be under the block: under a block that
    // stands on another, it is on its side
    let side = face.y.abs() < 0.5 || (face.y < -0.5 && solid(cell - IVec3::Y));
    let feet = if face.y > 0.5 {
        anchor
    } else if side {
        let mut top = cell.y;
        while solid(cell.with_y(top + 1)) {
            top += 1;
            if top > cell.y + 3 {
                return None;
            }
        }
        let feet = Vec3::new(cell.x as f32 + 0.5, (top + 1) as f32, cell.z as f32 + 0.5);
        if feet.y - anchor.y > GRAPPLE_LEDGE_LIP {
            return None;
        }
        feet
    } else {
        return None;
    };
    let stand = feet + Vec3::Y * (player.height / 2.0 + 0.01);
    (!world_map.collides(&stand, player)).then_some(stand)
}

/// How fast a pull takes the chain in after `pull_ms` of it, in blocks/s.
fn pull_rate(pull_ms: u32) -> f32 {
    let ramp = (pull_ms as f32 / GRAPPLE_PULL_RAMP_MS as f32).min(1.0);
    GRAPPLE_PULL_START + (GRAPPLE_PULL_TOP - GRAPPLE_PULL_START) * ramp
}

/// Takes the chain in or lets it out by `delta` seconds, and returns how fast it pulls the player
/// in, in blocks/s: held past `GRAPPLE_HOLD_MS`, the key of the accessory pulls, from
/// `GRAPPLE_PULL_START` to `GRAPPLE_PULL_TOP` over `GRAPPLE_PULL_RAMP_MS`, down to
/// `ROPE_MIN_LENGTH`; else a chain caught too long for its swing takes itself in at
/// `GRAPPLE_LIFT` (`Rope::lift_to`); else sneak held in the air lets it out at
/// `GRAPPLE_LET_OUT`, up to the reach of its grapple. Taken in from where the player is if it
/// hangs nearer than the chain is long.
pub fn reel(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    delta: f32,
    delta_ms: u32,
) -> f32 {
    settle(player, world_map);
    let position = player.position;
    let pulls = player.footwork.grapple_held_ms > GRAPPLE_HOLD_MS;
    let lets_out = action.is_pressed(NetworkAction::SneakOrFlyDown) && !player.on_ground;
    let footwork = &mut player.footwork;
    let Some(rope) = &mut footwork.rope else {
        footwork.pull_ms = 0;
        return 0.0;
    };
    let slack = rope.length.min(rope.anchor.distance(position));
    if pulls {
        footwork.pull_ms = footwork.pull_ms.saturating_add(delta_ms);
        let rate = pull_rate(footwork.pull_ms);
        rope.lift_to = None;
        rope.length = (slack - rate * delta).max(ROPE_MIN_LENGTH);
        return rate;
    }
    footwork.pull_ms = 0;
    if let Some(to) = rope.lift_to {
        rope.length = (slack - GRAPPLE_LIFT * delta).max(to);
        if rope.length <= to {
            rope.lift_to = None;
        }
        return GRAPPLE_LIFT;
    }
    if lets_out {
        let reach = GrappleTier::of_rope(rope).reach;
        rope.length = (rope.length + GRAPPLE_LET_OUT * delta).min(reach);
    }
    0.0
}

/// Pushes the swing of a player hanging in the air by `delta` seconds: `push`, the way the
/// movement keys lead across the frame (of length 1 or 0), along the arc of the chain, never
/// along the chain, and only while the player does not go against it, so that a key held grows
/// the swing toward where it leads (`GRAPPLE_PUMP`); `steady`, the back key held, calms the
/// swing (`GRAPPLE_STEADY`).
pub fn swing(player: &mut Player, push: Vec3, steady: bool, delta: f32) {
    let Some(rope) = player.footwork.rope else {
        return;
    };
    if player.on_ground {
        return;
    }
    let out = (player.position - rope.anchor).normalize_or_zero();
    let along = push - out * push.dot(out);
    let length = along.length();
    if length > 1e-3 && player.velocity.dot(along / length) > -0.5 {
        player.velocity += along * (GRAPPLE_PUMP * delta);
    }
    if steady {
        let radial = out * player.velocity.dot(out);
        let keep = (1.0 - GRAPPLE_STEADY * delta).max(0.0);
        player.velocity = radial + (player.velocity - radial) * keep;
    }
}

/// Holds the velocity of the player within the chain, for a move of `delta` seconds, the chain
/// pulling it in at `pull` blocks/s (`reel`): what would take it further from the hook than the
/// chain is long is taken away, and a player beyond it is pulled back, at most `ROPE_MAX_PULL`,
/// or `pull` if faster. What goes along the chain's circle is kept: that is the swing. A pull
/// takes the player in at its speed, no faster, and once it stops, it holds the player where it
/// is: the speed toward the hook it gave goes.
pub fn hold_rope(player: &mut Player, delta: f32, pull: f32) {
    let was_pulling = player.footwork.pulling;
    player.footwork.pulling = pull > 0.0;
    let Some(rope) = player.footwork.rope else {
        return;
    };
    let offset = player.position - rope.anchor;
    let distance = offset.length();
    if distance < 1e-4 || delta <= 0.0 {
        return;
    }
    let out = offset / distance;
    let outward = player.velocity.dot(out);
    let most = ((rope.length - distance) / delta).max(-ROPE_MAX_PULL.max(pull));
    if outward > most {
        player.velocity -= out * (outward - most);
    }
    let outward = player.velocity.dot(out);
    if pull > 0.0 && outward < -pull {
        player.velocity += out * (-pull - outward);
    } else if was_pulling && pull == 0.0 && outward < 0.0 {
        player.velocity -= out * outward;
    }
}

/// Puts a player that its move took beyond the chain back within it, along the chain, unless a
/// block is in the way or the step is longer than a block's half; and takes away its velocity
/// away from the hook, which the chain stops.
pub fn tighten_rope(player: &mut Player, world_map: &Turned) {
    let Some(rope) = player.footwork.rope else {
        return;
    };
    let offset = player.position - rope.anchor;
    let distance = offset.length();
    if distance <= rope.length || distance < 1e-4 {
        return;
    }
    let out = offset / distance;
    let back = rope.anchor + out * rope.length;
    if distance - rope.length <= 0.5 && !world_map.collides(&back, player) {
        player.position = back;
    }
    let outward = player.velocity.dot(out);
    if outward > 0.0 {
        player.velocity -= out * outward;
    }
}

/// Sets a player that a pull brought within `GRAPPLE_VAULT_REACH` of a hook holding a ledge
/// (`Rope::ledge`) down on it, as a mantle does (`Footwork::mantle`): up, then onto it, the
/// chain let go. Only a pull does, the key of the accessory held: a swing never lands the player
/// where it did not ask to go.
pub fn vault(player: &mut Player, world_map: &Turned) {
    let Some(rope) = player.footwork.rope else {
        return;
    };
    let Some(ledge) = rope.ledge else {
        return;
    };
    if player.footwork.grapple_held_ms <= GRAPPLE_HOLD_MS
        || player.position.distance(rope.anchor) > GRAPPLE_VAULT_REACH
    {
        return;
    }
    // Straight up to the top, then across: nothing in the way
    let stand = world_map.to_local(ledge);
    let raised = player.position.with_y(stand.y);
    let halfway = player.position.lerp(raised, 0.5);
    if world_map.collides(&raised, player) || world_map.collides(&halfway, player) {
        return;
    }
    let toward = (stand - player.position).xz().normalize_or_zero();
    player.footwork.mantle = Some(Mantle {
        from: world_map.to_world(player.position),
        to: ledge,
        elapsed_ms: 0,
        exit: toward * GRAPPLE_VAULT_EXIT,
    });
    drop_chain(player);
    player.velocity = Vec3::ZERO;
}

#[cfg(test)]
mod tests;
