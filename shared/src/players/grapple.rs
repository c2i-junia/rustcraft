//! The chain grapple, worn in the active slot (`accessories::ACTIVE_SLOT`): the key of the
//! accessory (`NetworkAction::UseAccessory`) pressed throws its hook along the look, which
//! catches on the first block a player cannot walk through within `GRAPPLE_REACH`; held, the
//! chain holds the player within its length of the hook, and it swings under it; let go, it
//! flies on with the speed of the swing. The hook catches at once, so that the client and the
//! server agree on where.
//!
//! The light tether is the grapple's later tier (`GrappleTier`): the same hook and swing, a
//! reach of `TETHER_REACH` and a reel of `TETHER_REEL`, its chain a beam of light
//! (`Rope::light`).
//!
//! The rope is part of the movement (`Footwork::rope`), which the client predicts and replays:
//! everything here is arithmetic and square roots, over ms of input.
//!
//! The hook is thrown and holds in the world (`update_grapple`); the chain swings the player in
//! the frame of its gravity (`reel`, `pump`, `hold_rope`, `tighten_rope`), the anchor turned into
//! it with the player (`Turned::enter`), so that a player on a wall or a ceiling of the gravity
//! crystals swings under its hook along its own down.

use bevy::prelude::*;

use super::{
    accessories::AccessoryMove,
    constants::{
        GRAPPLE_PUMP, GRAPPLE_REACH, GRAPPLE_THROW_MS, ROPE_MAX_PULL, ROPE_MIN_LENGTH, ROPE_REEL,
        TETHER_REACH, TETHER_REEL,
    },
    turned::Turned,
    Player,
};
use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    players::ViewMode,
    world::{raycast::raycast_colliding, BlockHitbox, ChunkMap, ItemId},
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
    /// Whether it is the beam of a light tether (`GrappleTier::TETHER`), which reels faster and
    /// is drawn as light.
    #[serde(default)]
    pub light: bool,
}

/// What a grapple reaches and how fast it reels: the chain grapple's, and the light tether's,
/// its later tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrappleTier {
    /// How far the hook reaches from the eyes, in blocks.
    pub reach: f32,
    /// How fast forward reels in, in blocks/s.
    pub reel: f32,
    pub light: bool,
}

impl GrappleTier {
    pub const CHAIN: Self = Self {
        reach: GRAPPLE_REACH,
        reel: ROPE_REEL,
        light: false,
    };
    pub const TETHER: Self = Self {
        reach: TETHER_REACH,
        reel: TETHER_REEL,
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

/// Where a hook thrown from `origin` along `direction` catches: the first block a player cannot
/// walk through (a vine, a flower or water let it through) within `reach` of `origin` (the
/// tier's, `GrappleTier::reach`), and the point of its box hit.
pub fn hook_ray(
    world_map: &ChunkMap,
    origin: Vec3,
    direction: Vec3,
    reach: f32,
) -> Option<(IVec3, Vec3)> {
    let (block, point) = raycast_colliding(world_map, origin, direction, reach)?;
    (point.distance(origin) <= reach).then_some((block, point))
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
/// looking as `look` in `view_mode`: the client's hint on the reticle.
pub fn aimed_anchor(
    player: &Player,
    world_map: &ChunkMap,
    look: &Transform,
    view_mode: ViewMode,
    tier: GrappleTier,
) -> Option<Vec3> {
    let (origin, direction) = throw_ray(player, look, view_mode);
    hook_ray(world_map, origin, direction, tier.reach).map(|(_, anchor)| anchor)
}

/// Whether the hook of `rope` still holds: its block is loaded, and a player still cannot walk
/// through it. The server breaks or replaces the block; the client learns it with the chunk.
fn holds(rope: &Rope, world_map: &ChunkMap) -> bool {
    world_map
        .get_block(rope.block)
        .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None))
}

/// Throws the hook of the grapple worn in the active slot, or lets it go, by the key of the
/// accessory in `action` (`NetworkAction::UseAccessory`). A press throws it once: it catches or
/// misses, and the press is spent until it is let go. The chain is let go when the key is, when
/// the grapple leaves the active slot, when its block goes, in flight, in creative flight, or
/// when a rule forbids it (`Player::may`, the rule `grappling`).
pub fn update_grapple(player: &mut Player, world_map: &ChunkMap, action: &PlayerFrameInput) {
    let delta_ms = action.delta_ms.min(super::movement::MAX_FRAME_DELTA_MS) as u32;
    let footwork = &mut player.footwork;
    footwork.throw_ms = footwork.throw_ms.saturating_sub(delta_ms);
    let pressed = action.is_pressed(NetworkAction::UseAccessory);
    let tier = player.inventory.active().and_then(GrappleTier::of);
    let may = pressed
        && tier.is_some()
        && !player.is_flying
        && player.may(AccessoryMove::Grapple)
        && player.riding.is_none()
        && player.sitting.is_none()
        && player.sleeping.is_none();
    let footwork = &mut player.footwork;
    footwork.grapple_spent &= pressed;
    if let Some(rope) = footwork.rope {
        // A grapple of another tier put in the active slot lets the chain go
        let same = tier.is_some_and(|tier| tier.light == rope.light);
        if !may || !same || !holds(&rope, world_map) {
            footwork.rope = None;
        }
        return;
    }
    let Some(tier) = tier.filter(|_| may) else {
        return;
    };
    if footwork.grapple_spent {
        return;
    }
    footwork.grapple_spent = true;
    footwork.throw_ms = GRAPPLE_THROW_MS;
    let (origin, direction) = throw_ray(player, &action.camera, action.view_mode);
    let Some((block, anchor)) = hook_ray(world_map, origin, direction, tier.reach) else {
        return;
    };
    player.footwork.rope = Some(Rope {
        anchor,
        block,
        length: anchor.distance(player.position).max(ROPE_MIN_LENGTH),
        light: tier.light,
    });
    // The chain takes the player out of its glide: it opens again with a press of jump
    player.is_gliding = false;
    player.footwork.dive_ms = 0;
}

/// Reels the chain in by `delta` seconds of forward held, toward `ROPE_MIN_LENGTH`, at the
/// speed of its tier (`GrappleTier::reel`): from where the player is if it hangs nearer than the
/// chain is long.
pub fn reel(player: &mut Player, action: &PlayerFrameInput, delta: f32) {
    let position = player.position;
    let Some(rope) = &mut player.footwork.rope else {
        return;
    };
    let reels = action.is_pressed(NetworkAction::MoveForward)
        && !action.is_pressed(NetworkAction::MoveBackward);
    if reels {
        let slack = rope.length.min(rope.anchor.distance(position));
        let speed = GrappleTier::of_rope(rope).reel;
        rope.length = (slack - speed * delta).max(ROPE_MIN_LENGTH);
    }
}

/// Pumps the swing of a player hanging in the air: the strafe keys, in `strafe` (horizontal,
/// of length 1 or 0), push it that way by `GRAPPLE_PUMP` for `delta` seconds.
pub fn pump(player: &mut Player, strafe: Vec3, delta: f32) {
    if player.footwork.rope.is_some() && !player.on_ground {
        player.velocity += strafe * (GRAPPLE_PUMP * delta);
    }
}

/// Holds the velocity of the player within the chain, for a move of `delta` seconds: what would
/// take it further from the hook than the chain is long is taken away, and a player beyond it
/// (the chain reeled in, or a swing that drifted out) is pulled back, at most `ROPE_MAX_PULL`.
/// What goes along the chain's circle is kept: that is the swing.
pub fn hold_rope(player: &mut Player, delta: f32) {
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
    let most = ((rope.length - distance) / delta).max(-ROPE_MAX_PULL);
    if outward > most {
        player.velocity -= out * (outward - most);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        messages::PlayerId,
        players::{
            accessories::ACTIVE_SLOT,
            constants::GRAVITY,
            movement::{simulate_player_movement, MovementOutcome},
            MovementState,
        },
        world::{BlockData, BlockDirection, BlockId, ItemStack},
    };

    /// A stone ceiling from y = 90 to 91 over x and z in -40..=40, loaded from y = 48 to 111,
    /// with a stone floor from y = 60 to 63.
    fn ceiling_world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-48, 48, -48), IVec3::new(47, 111, 47));
        world.fill_box(
            IVec3::new(-40, 60, -40),
            IVec3::new(40, 63, 40),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(-40, 90, -40),
            IVec3::new(40, 91, 40),
            BlockId::Stone,
        );
        world
    }

    /// A player wearing a chain grapple in its active slot, at `position`, in the air.
    fn grappler(position: Vec3) -> Player {
        let id: PlayerId = 1;
        let mut player = Player::new(id, "grappler".into(), position, Transform::default());
        let item_id = ItemId::ChainGrapple;
        player.inventory.inner.insert(
            ACTIVE_SLOT,
            ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            },
        );
        player.on_ground = false;
        player
    }

    /// An input of `delta_ms` with `actions` held, the player looking along `look`.
    fn input(actions: &[NetworkAction], look: Vec3, delta_ms: u64) -> PlayerFrameInput {
        PlayerFrameInput {
            delta_ms,
            inputs: actions.iter().cloned().collect(),
            camera: Transform::default().looking_to(look, Vec3::Y),
            ..default()
        }
    }

    fn run(
        player: &mut Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
        look: Vec3,
        frames: u32,
    ) -> Vec<MovementOutcome> {
        let input = input(actions, look, 16);
        (0..frames)
            .map(|_| simulate_player_movement(player, world, &input))
            .collect()
    }

    /// A player 12 blocks under the ceiling and 6 to its side of the point it hooks.
    fn hooked(world: &ChunkMap) -> Player {
        let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
        let look = (Vec3::new(6.5, 90.0, 0.5) - player.eye_position()).normalize();
        run(&mut player, world, &[NetworkAction::UseAccessory], look, 1);
        assert!(player.footwork.rope.is_some(), "{:?}", player.footwork);
        player
    }

    #[test]
    fn the_hook_catches_on_the_first_solid_block_within_reach_and_misses_beyond() {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-8, 48, -48), IVec3::new(7, 111, 7));
        // A vine and tall grass do not stop it; a stone wall 10 blocks ahead does
        world.set_block(
            IVec3::new(0, 70, -4),
            BlockData::new(BlockId::Vine, BlockDirection::Front),
        );
        world.fill_box(
            IVec3::new(-2, 69, -10),
            IVec3::new(2, 72, -10),
            BlockId::Stone,
        );
        let eye = Vec3::new(0.5, 70.5, 0.5);
        let (block, point) = hook_ray(&world, eye, Vec3::NEG_Z, GRAPPLE_REACH).expect("a hit");
        assert_eq!(block, IVec3::new(0, 70, -10));
        assert!(
            (point - Vec3::new(0.5, 70.5, -9.0)).length() < 1e-4,
            "{point}"
        );
        // Moved back, the wall is 20 blocks away: out of reach
        let far = eye + Vec3::Z * 10.0;
        assert_eq!(hook_ray(&world, far, Vec3::NEG_Z, GRAPPLE_REACH), None);
        // Just within it
        let near = Vec3::new(0.5, 70.5, -9.0 + GRAPPLE_REACH - 0.01);
        assert!(hook_ray(&world, near, Vec3::NEG_Z, GRAPPLE_REACH).is_some());
    }

    #[test]
    fn a_press_throws_once_and_a_miss_is_spent_until_let_go() {
        let world = ceiling_world();
        let mut player = grappler(Vec3::new(0.5, 70.0, 0.5));
        // Looking at the horizon, nothing within reach: a miss, and the press is spent
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            3,
        );
        assert_eq!(player.footwork.rope, None);
        assert!(player.footwork.grapple_spent && player.footwork.throw_ms > 0);
        // Still held and turned up toward the ceiling, 20 blocks up: out of reach anyway
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::Y,
            1,
        );
        assert_eq!(player.footwork.rope, None);
        // Let go and pressed again, from under the ceiling
        player.position.y = 80.0;
        run(&mut player, &world, &[], Vec3::Y, 1);
        assert!(!player.footwork.grapple_spent);
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::Y,
            1,
        );
        let rope = player.footwork.rope.expect("hooked");
        assert_eq!(rope.block.y, 90);
        assert!((rope.anchor.y - 90.0).abs() < 1e-4);
    }

    #[test]
    fn no_hook_goes_through_a_block() {
        let mut world = ceiling_world();
        // A slab of glass between the player and the ceiling
        world.fill_box(IVec3::new(-4, 84, -4), IVec3::new(4, 84, 4), BlockId::Glass);
        let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::Y,
            1,
        );
        assert_eq!(
            player.footwork.rope.expect("hooked").block,
            IVec3::new(0, 84, 0)
        );
        // A player wearing no grapple throws nothing
        let mut empty = grappler(Vec3::new(0.5, 78.0, 0.5));
        empty.inventory.inner.clear();
        run(
            &mut empty,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::Y,
            1,
        );
        assert!(empty.footwork.rope.is_none());
    }

    #[test]
    fn only_the_key_of_the_accessory_throws_and_only_from_the_active_slot() {
        let world = ceiling_world();
        let throws = |player: &mut Player, actions: &[NetworkAction]| {
            run(player, &world, actions, Vec3::Y, 1);
            player.footwork.rope.is_some()
        };
        let under = Vec3::new(0.5, 80.0, 0.5);
        // Worn, the use button throws nothing, the key does
        let mut worn = grappler(under);
        assert!(!throws(&mut worn, &[NetworkAction::RightClick]));
        assert!(throws(&mut worn, &[NetworkAction::UseAccessory]));
        // Held in the hand, neither does
        let mut held = grappler(under);
        let grapple = held.inventory.inner.remove(&ACTIVE_SLOT).unwrap();
        held.inventory.inner.insert(0, grapple);
        assert!(!throws(&mut held, &[NetworkAction::RightClick]));
        assert!(!throws(&mut held, &[NetworkAction::UseAccessory]));
        // Worn, where the rule forbids it
        let mut forbidden = grappler(under);
        forbidden.forbidden_moves.grappling = true;
        assert!(!throws(&mut forbidden, &[NetworkAction::UseAccessory]));
        // Taken out of the slot, the chain is let go
        let mut player = grappler(under);
        assert!(throws(&mut player, &[NetworkAction::UseAccessory]));
        player.inventory.inner.remove(&ACTIVE_SLOT);
        assert!(!throws(&mut player, &[NetworkAction::UseAccessory]));
    }

    #[test]
    fn the_chain_holds_its_length_through_a_swing_that_passes_under_the_hook() {
        let world = ceiling_world();
        let mut player = hooked(&world);
        let rope = player.footwork.rope.unwrap();
        let start = player.position;
        let (mut lowest, mut farthest_x, mut longest) = (f32::MAX, f32::MIN, 0.0_f32);
        for _ in 0..200 {
            run(
                &mut player,
                &world,
                &[NetworkAction::UseAccessory],
                Vec3::X,
                1,
            );
            let length = player.position.distance(rope.anchor);
            longest = longest.max(length);
            lowest = lowest.min(player.position.y);
            farthest_x = farthest_x.max(player.position.x);
        }
        assert!(player.footwork.rope.is_some());
        assert!(
            longest < rope.length + 0.05,
            "{longest} for {}",
            rope.length
        );
        // It went under the hook, at the bottom of the circle, and up the other side
        assert!(lowest < rope.anchor.y - rope.length + 0.1, "{lowest}");
        assert!(farthest_x > rope.anchor.x + 3.0, "{farthest_x}");
        // No energy came from nowhere: never higher than it started
        assert!(player.position.y < start.y + 0.1);
    }

    #[test]
    fn a_swing_keeps_most_of_its_energy_and_never_grows() {
        let world = ceiling_world();
        let mut player = hooked(&world);
        let rope = player.footwork.rope.unwrap();
        let energy = |player: &Player| {
            player.velocity.length_squared() / 2.0 - GRAVITY * (player.position.y - rope.anchor.y)
        };
        let start = energy(&player);
        // On the far side, the highest point of the first swing
        let mut high = f32::MIN;
        for frame in 0..400 {
            run(
                &mut player,
                &world,
                &[NetworkAction::UseAccessory],
                Vec3::X,
                1,
            );
            assert!(
                energy(&player) < start + 0.5,
                "frame {frame}: {}",
                energy(&player)
            );
            if player.position.x > rope.anchor.x {
                high = high.max(player.position.y);
            }
        }
        // The swing rose on the other side to most of its height, 78
        assert!(high > 76.5, "it rose to {high} only");
    }

    #[test]
    fn forward_reels_the_chain_in_to_its_least_length() {
        let world = ceiling_world();
        let mut player = hooked(&world);
        let before = player.footwork.rope.unwrap().length;
        let actions = [NetworkAction::UseAccessory, NetworkAction::MoveForward];
        run(&mut player, &world, &actions, Vec3::X, 60);
        let rope = player.footwork.rope.unwrap();
        assert!(
            rope.length < before - ROPE_REEL * 0.8,
            "{} from {before}",
            rope.length
        );
        run(&mut player, &world, &actions, Vec3::X, 200);
        let rope = player.footwork.rope.unwrap();
        assert_eq!(rope.length, ROPE_MIN_LENGTH);
        assert!(player.position.distance(rope.anchor) < ROPE_MIN_LENGTH + 0.1);
    }

    #[test]
    fn letting_go_flies_on_with_the_speed_of_the_swing() {
        let world = ceiling_world();
        let mut player = hooked(&world);
        // Swung down to the bottom of the circle, fast
        let mut frames = 0;
        while player.position.x < player.footwork.rope.unwrap().anchor.x {
            run(
                &mut player,
                &world,
                &[NetworkAction::UseAccessory],
                Vec3::X,
                1,
            );
            frames += 1;
            assert!(frames < 200);
        }
        let swing = player.velocity;
        assert!(swing.x > 8.0, "{swing}");
        run(&mut player, &world, &[], Vec3::X, 1);
        assert_eq!(player.footwork.rope, None);
        assert!(
            (player.velocity.x - swing.x).abs() < 0.5,
            "{} from {swing}",
            player.velocity
        );
        // It flies on with it, the air keeps it
        let x = player.position.x;
        run(&mut player, &world, &[], Vec3::X, 30);
        assert!(
            player.position.x - x > swing.x * 0.45,
            "{}",
            player.position.x - x
        );
    }

    #[test]
    fn a_hook_folds_the_wings_and_a_player_let_go_opens_them_again() {
        let world = ceiling_world();
        let mut player = grappler(Vec3::new(0.5, 78.0, 0.5));
        let elytra = ItemId::Elytra;
        player.inventory.inner.insert(
            crate::players::accessories::BACK_SLOT,
            ItemStack {
                item_id: elytra,
                item_type: elytra.get_default_type(),
                nb: 1,
            },
        );
        run(&mut player, &world, &[], Vec3::X, 5);
        run(&mut player, &world, &[NetworkAction::Glide], Vec3::X, 1);
        assert!(player.is_gliding);
        // A hook caught folds them, and a press of jump on the chain opens nothing
        let up = (Vec3::new(6.5, 90.0, 0.5) - player.eye_position()).normalize();
        run(&mut player, &world, &[NetworkAction::UseAccessory], up, 1);
        assert!(player.footwork.rope.is_some() && !player.is_gliding);
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            30,
        );
        let both = [NetworkAction::UseAccessory, NetworkAction::Glide];
        run(&mut player, &world, &both, Vec3::X, 1);
        assert!(!player.is_gliding && player.footwork.rope.is_some());
        // Let go, a press of jump opens them on the speed of the swing
        run(&mut player, &world, &[], Vec3::X, 1);
        let swing = player.velocity;
        run(&mut player, &world, &[NetworkAction::Glide], Vec3::X, 1);
        assert!(player.is_gliding);
        assert!(
            player.velocity.xz().length() > swing.xz().length() * 0.8,
            "{}",
            player.velocity
        );
    }

    #[test]
    fn the_chain_breaks_when_its_block_goes() {
        let mut world = ceiling_world();
        let mut player = hooked(&world);
        let rope = player.footwork.rope.unwrap();
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            5,
        );
        assert!(player.footwork.rope.is_some());
        world.set_block(
            rope.block,
            BlockData::new(BlockId::Vine, BlockDirection::Front),
        );
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            1,
        );
        assert_eq!(player.footwork.rope, None);
        // Held on, the press is spent: no hook again until it is let go
        world.set_block(
            rope.block,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        run(
            &mut player,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            5,
        );
        assert_eq!(player.footwork.rope, None);
    }

    #[test]
    fn the_chain_is_let_go_in_flight_on_a_mount_and_when_forbidden() {
        let world = ceiling_world();
        let mut flyer = hooked(&world);
        flyer.game_mode = crate::players::game_mode::GameMode::Creative;
        flyer.is_flying = true;
        run(
            &mut flyer,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            1,
        );
        assert_eq!(flyer.footwork.rope, None);
        let mut forbidden = hooked(&world);
        forbidden.forbidden_moves.grappling = true;
        run(
            &mut forbidden,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            1,
        );
        assert_eq!(forbidden.footwork.rope, None);
        let mut dead = hooked(&world);
        dead.health = 0;
        run(
            &mut dead,
            &world,
            &[NetworkAction::UseAccessory],
            Vec3::X,
            1,
        );
        assert_eq!(dead.footwork.rope, None);
    }

    #[test]
    fn a_landing_from_a_swing_hurts_by_its_speed() {
        let mut world = ceiling_world();
        // A floor over the bottom of the circle, 9.5 under the hook: the swing goes into it
        world.fill_box(
            IVec3::new(-40, 64, -40),
            IVec3::new(40, 79, 40),
            BlockId::Stone,
        );
        let mut player = grappler(Vec3::new(-8.5, 87.0, 0.5));
        let look = (Vec3::new(0.5, 90.0, 0.5) - player.eye_position()).normalize();
        run(&mut player, &world, &[NetworkAction::UseAccessory], look, 1);
        assert!(player.footwork.rope.is_some());
        let mut fallen = None;
        for _ in 0..200 {
            let outcome = run(
                &mut player,
                &world,
                &[NetworkAction::UseAccessory],
                Vec3::X,
                1,
            )[0];
            fallen = fallen.or(outcome.fallen);
        }
        // It went down 6 blocks along the circle, and lands by the speed it hits the floor at
        let fallen = fallen.expect("it landed");
        assert!(fallen < 6.0 && fallen > 0.1, "{fallen}");
    }

    /// The swing of `the_chain_holds_its_length_...`, in inputs of `delta_ms`, the player rebuilt
    /// from its `MovementState` (as a client takes its server's) at input `handover`.
    fn the_swing(delta_ms: u64, handover: Option<usize>) -> Vec<MovementState> {
        let world = ceiling_world();
        let mut player = hooked(&world);
        let actions = |i: usize| -> Vec<NetworkAction> {
            let mut held = vec![NetworkAction::UseAccessory];
            if (1000..1400).contains(&(i * delta_ms as usize)) {
                held.push(NetworkAction::MoveForward);
            }
            if (1600..2000).contains(&(i * delta_ms as usize)) {
                held.push(NetworkAction::MoveRight);
            }
            held
        };
        let frames = 3000 / delta_ms as usize;
        (0..frames)
            .map(|i| {
                if handover == Some(i) {
                    let state = player.movement_state();
                    let mut rebuilt = grappler(Vec3::ZERO);
                    rebuilt.set_movement_state(state);
                    player = rebuilt;
                }
                let held = actions(i);
                let input = input(&held, Vec3::X, delta_ms);
                simulate_player_movement(&mut player, &world, &input);
                player.movement_state()
            })
            .collect()
    }

    #[test]
    fn a_player_rebuilt_from_its_state_mid_swing_swings_the_same() {
        let whole = the_swing(16, None);
        let rebuilt = the_swing(16, Some(70));
        assert_eq!(whole, rebuilt);
        assert!(whole[70].footwork.rope.is_some());
    }

    #[test]
    fn other_frame_splits_swing_close() {
        let fine = the_swing(10, None);
        let coarse = the_swing(50, None);
        // At 1.5 s, the same moment
        let (fine, coarse) = (&fine[150], &coarse[30]);
        assert!(fine.footwork.rope.is_some() && coarse.footwork.rope.is_some());
        let apart = fine.position.distance(coarse.position);
        assert!(apart < 1.0, "{} and {}", fine.position, coarse.position);
    }
}
