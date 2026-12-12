//! The model of a player: a body of six boxes (head, torso, two arms, two legs) cut from a skin,
//! and how it moves. A skin is a 64x64 image laid out as the skins of block games usually are
//! (`tools/assetgen/generate_skins.py` draws the ones shipped), each box with a second, slightly larger
//! layer over it (hat, jacket, sleeves, trousers) that is transparent where the skin leaves it
//! empty.
//!
//! The animation is computed, not played from clips: the legs and arms swing with the speed on
//! the ground, the head follows the look of the player and the body follows the head, an arm
//! that holds an item is raised a little to hold it out, the right arm strikes while the player
//! swings, the arm of the hand used by a right click strikes once (`hands::HandUses`), both arms
//! come up with the weapon across the body while it guards (`Fencing::guard_ms`), the torso
//! leans while it sneaks, a swimmer lies flat, a player rolling out of a hard landing tucks and
//! turns once over forward, a slider leans back with a leg ahead, a player mantling a ledge
//! reaches over it with a knee up, one kicking off a wall spreads out, a climber faces its wall
//! with its ice axes up, one arm over the other at each bite, and a sleeper lies on its back in
//! its bed. The left arm moves as the
//! mirror of the right one (`mirrored_angles`).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::RenderLayers,
    ecs::entity::EntityHashSet,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use shared::gravity::Gravity;
use shared::players::constants::ROLL_MS;
use shared::players::hands::{Hand, HandUses};
use shared::players::hunger::{BITE_MS, FIRST_BITE_MS};
use shared::players::sleeping::Rest;
use shared::players::{Player, ViewMode};
use shared::world::decor::BED_HEIGHT;

use crate::camera::{view_rotation, CameraController, EyeThroughPortal};
use crate::ui::hud::UIMode;

use super::hand::{mirrored, sprite_grip, third_person_blade, Grip, HeldItem, ItemHolder};
use super::interpolation::RemoteMotion;
use super::off_hand::{OffHandHolder, OffHandItem};
use super::CurrentPlayerMarker;

/// Size of a skin, in pixels.
pub const SKIN_SIZE: u32 = 64;

/// Pixels of the skin's boxes from the soles to the top of the head.
pub(crate) const MODEL_PIXELS: f32 = 32.0;

/// By how many pixels the second layer stands out of the first, on each side.
pub(crate) const LAYER_INFLATE: f32 = 0.25;
/// The head's second layer (the hat) stands out more, so that hair and hats show.
const HAT_INFLATE: f32 = 0.5;

/// A part of the body.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyPart {
    Head,
    Torso,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
}

impl BodyPart {
    pub const ALL: [BodyPart; 6] = [
        BodyPart::Torso,
        BodyPart::Head,
        BodyPart::RightArm,
        BodyPart::LeftArm,
        BodyPart::RightLeg,
        BodyPart::LeftLeg,
    ];

    /// The size of the part in pixels (width along X, height, depth along Z).
    pub fn size(self) -> Vec3 {
        match self {
            BodyPart::Head => Vec3::splat(8.0),
            BodyPart::Torso => Vec3::new(8.0, 12.0, 4.0),
            _ => Vec3::new(4.0, 12.0, 4.0),
        }
    }

    /// Where the faces of the part's box start in the skin, for the first and the second layer.
    pub fn skin_origins(self) -> (UVec2, UVec2) {
        let (first, second) = match self {
            BodyPart::Head => ((0, 0), (32, 0)),
            BodyPart::Torso => ((16, 16), (16, 32)),
            BodyPart::RightArm => ((40, 16), (40, 32)),
            BodyPart::LeftArm => ((32, 48), (48, 48)),
            BodyPart::RightLeg => ((0, 16), (0, 32)),
            BodyPart::LeftLeg => ((16, 48), (0, 48)),
        };
        (UVec2::new(first.0, first.1), UVec2::new(second.0, second.1))
    }

    /// The joint the part turns about, in pixels from the feet of a model facing -Z, its right
    /// toward +X. The head and the arms hang from the torso, whose joint is the hips, and their
    /// joints are given from it.
    fn joint(self) -> Vec3 {
        match self {
            BodyPart::Torso => Vec3::new(0.0, 12.0, 0.0),
            BodyPart::Head => Vec3::new(0.0, 12.0, 0.0),
            BodyPart::RightArm => Vec3::new(6.0, 10.0, 0.0),
            BodyPart::LeftArm => Vec3::new(-6.0, 10.0, 0.0),
            BodyPart::RightLeg => Vec3::new(2.0, 12.0, 0.0),
            BodyPart::LeftLeg => Vec3::new(-2.0, 12.0, 0.0),
        }
    }

    /// Where the centre of the part's box is from its joint, in pixels.
    pub fn offset(self) -> Vec3 {
        match self {
            BodyPart::Torso => Vec3::new(0.0, 6.0, 0.0),
            BodyPart::Head => Vec3::new(0.0, 4.0, 0.0),
            BodyPart::RightArm | BodyPart::LeftArm => Vec3::new(0.0, -4.0, 0.0),
            BodyPart::RightLeg | BodyPart::LeftLeg => Vec3::new(0.0, -6.0, 0.0),
        }
    }

    fn hangs_from_torso(self) -> bool {
        matches!(
            self,
            BodyPart::Head | BodyPart::RightArm | BodyPart::LeftArm
        )
    }
}

/// The faces of a box, with the corners of each as the skin shows it: top left, top right,
/// bottom right, bottom left. `x` is right of a model facing -Z.
const FACES: [(Vec3, [Vec3; 4]); 6] = {
    const fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }
    [
        // Front, seen from -Z: its left is the model's right, +X
        (
            v(0., 0., -1.),
            [
                v(1., 1., -1.),
                v(-1., 1., -1.),
                v(-1., -1., -1.),
                v(1., -1., -1.),
            ],
        ),
        // Back
        (
            v(0., 0., 1.),
            [
                v(-1., 1., 1.),
                v(1., 1., 1.),
                v(1., -1., 1.),
                v(-1., -1., 1.),
            ],
        ),
        // Right, +X: from the back to the front
        (
            v(1., 0., 0.),
            [
                v(1., 1., 1.),
                v(1., 1., -1.),
                v(1., -1., -1.),
                v(1., -1., 1.),
            ],
        ),
        // Left, -X: from the front to the back
        (
            v(-1., 0., 0.),
            [
                v(-1., 1., -1.),
                v(-1., 1., 1.),
                v(-1., -1., 1.),
                v(-1., -1., -1.),
            ],
        ),
        // Top: the back at the top of the skin
        (
            v(0., 1., 0.),
            [
                v(1., 1., 1.),
                v(-1., 1., 1.),
                v(-1., 1., -1.),
                v(1., 1., -1.),
            ],
        ),
        // Bottom: the front at the top of the skin
        (
            v(0., -1., 0.),
            [
                v(1., -1., -1.),
                v(-1., -1., -1.),
                v(-1., -1., 1.),
                v(1., -1., 1.),
            ],
        ),
    ]
};

/// The rectangle of each face of a box of `size` pixels whose faces start at `origin` in the
/// skin, in the order of `FACES`: the usual cross, the top and the bottom above the front and
/// the left, the right, front, left and back side by side below.
pub fn face_rects(origin: UVec2, size: Vec3) -> [Rect; 6] {
    let (w, h, d) = (size.x, size.y, size.z);
    let (u, v) = (origin.x as f32, origin.y as f32);
    let rect = |x: f32, y: f32, fw: f32, fh: f32| Rect::new(x, y, x + fw, y + fh);
    [
        rect(u + d, v + d, w, h),
        rect(u + 2.0 * d + w, v + d, w, h),
        rect(u, v + d, d, h),
        rect(u + d + w, v + d, d, h),
        rect(u + d, v, w, d),
        rect(u + d + w, v, w, d),
    ]
}

/// The mesh of a box of `size` pixels, `inflate` more on each side, each pixel `scale` metres,
/// centred on its origin, its faces cut from the skin at `origin`.
pub fn box_mesh(origin: UVec2, size: Vec3, inflate: f32, scale: f32) -> Mesh {
    let half = (size / 2.0 + Vec3::splat(inflate)) * scale;
    let rects = face_rects(origin, size);
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for ((normal, corners), rect) in FACES.iter().zip(rects) {
        let base = positions.len() as u32;
        let uv_corners = [
            Vec2::new(rect.min.x, rect.min.y),
            Vec2::new(rect.max.x, rect.min.y),
            Vec2::new(rect.max.x, rect.max.y),
            Vec2::new(rect.min.x, rect.max.y),
        ];
        for (corner, uv) in corners.iter().zip(uv_corners) {
            positions.push((*corner * half).to_array());
            normals.push(normal.to_array());
            uvs.push((uv / SKIN_SIZE as f32).to_array());
        }
        // Counter-clockwise seen from outside
        indices.extend([base, base + 3, base + 2, base, base + 2, base + 1]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// The root of a player's model, a child of its `PlayerBody`, at the feet, turned to where the
/// body faces.
#[derive(Component)]
pub struct PlayerModelRoot;

/// What the animation of a player keeps from one frame to the next.
#[derive(Component, Debug, Default, Clone)]
pub struct PlayerAnimation {
    /// Where the legs are in their swing, in radians.
    pub walk_phase: f32,
    /// How wide the legs swing, from 0 to 1, eased toward the speed.
    pub walk_amount: f32,
    /// The way the body faces, as a yaw: it follows the head.
    pub body_yaw: f32,
    /// Where the right arm is in its strike, from 0 to 1, while it strikes with the left button.
    pub swing: Option<f32>,
    /// Where the arm of each hand (`Hand::index`) is in the strike of a use, from 0 to 1, while
    /// it strikes.
    pub use_swings: [Option<f32>; 2],
    /// The uses of the hands of the player last seen (`Player::hand_uses`).
    pub uses_seen: Option<HandUses>,
    /// The blows of the duel last seen (`Fencing::blows`): a blow struck after the button was let
    /// go (a held blow, a lunge or a finisher) still swings the arm.
    pub blows_seen: Option<u8>,
    /// Which hands (`Hand::index`) were used since the frame before.
    pub used: [bool; 2],
    /// From 0, standing, to 1, lying flat to swim.
    pub swim: f32,
    /// From 0, standing, to 1, lying along the look to glide.
    pub glide: f32,
    /// From 0, standing, to 1, leaning back low with a leg ahead to slide.
    pub slide: f32,
    /// From 0, standing, to 1, the arms up over a ledge and a knee on it, to mantle.
    pub mantle: f32,
    /// From 0, standing, to 1, spread out to kick off a wall.
    pub kick: f32,
    /// From 0, standing, to 1, facing a wall with the arms up, to climb it with ice axes.
    pub climb: f32,
    /// From 0, the arms down, to 1, the weapon held across the body to guard.
    pub guard: f32,
    /// From 0, the arms down, to 1, the shield held up before the body, in the hand
    /// `shield_hand`.
    pub shield: f32,
    pub shield_hand: Option<Hand>,
    /// Where the body is in its roll, from 0 to 1, while it rolls.
    pub roll: Option<f32>,
    /// Whether the player was seen rolling the frame before: a roll starts once.
    pub rolling_seen: bool,
    /// Where the player was the frame before, which its speed is read from.
    pub last_position: Option<Vec3>,
    /// The horizontal velocity, in blocks per second, smoothed: the other players move by the
    /// ticks of the server, not by the frames.
    pub velocity: Vec2,
}

/// How fast the measured velocity follows the moves, as an exponential rate.
const VELOCITY_SMOOTHING: f32 = 12.0;
/// A move longer than this in a frame is a jump through a portal or a teleport, not a walk.
const TELEPORT: f32 = 2.0;

/// The look of a player: where its head turns, in radians.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    /// About Y, 0 facing -Z, growing toward the left.
    pub yaw: f32,
    /// Positive looking down.
    pub pitch: f32,
}

impl Look {
    /// The look of a camera turned by `rotation`, in the world, as a body turned by `body` (the
    /// rotation of the frame of its gravity, or on its way to it) sees it.
    pub fn relative_to(body: Quat, rotation: Quat) -> Self {
        Self::of_rotation(body.inverse() * rotation)
    }

    /// The look of a camera turned by `rotation`.
    pub fn of_rotation(rotation: Quat) -> Self {
        let forward = rotation * Vec3::NEG_Z;
        Self {
            yaw: f32::atan2(-forward.x, -forward.z),
            pitch: -forward.y.clamp(-1.0, 1.0).asin(),
        }
    }
}

/// What a player does, as its animation reads it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Motion {
    pub look: Look,
    /// The horizontal velocity, in blocks per second.
    pub velocity: Vec2,
    pub on_ground: bool,
    pub is_sneaking: bool,
    pub is_swimming: bool,
    /// Whether the player glides on its elytra: it lies along where it looks.
    pub is_gliding: bool,
    /// Whether the player rolls out of a hard landing (`Footwork::roll_ms`).
    pub is_rolling: bool,
    /// Whether the player slides (`Footwork::sliding`).
    pub is_sliding: bool,
    /// Whether the player climbs onto a ledge (`Footwork::mantle`).
    pub is_mantling: bool,
    /// Whether the player just kicked off a wall (`Footwork::kick_ms`).
    pub is_kicking: bool,
    /// The wall a player climbs with its ice axes, if it does (`Cling::wall`, in the frame of its
    /// gravity), and the bites of its axes so far (`Footwork::bites`): it faces the wall, and
    /// each bite puts the other arm up.
    pub climbing: Option<(Vec3, u8)>,
    pub is_flying: bool,
    pub is_swinging: bool,
    /// Whether the player draws a bow.
    pub is_drawing: bool,
    /// Whether the player guards with its weapon (`Fencing::guard_ms`).
    pub is_guarding: bool,
    /// The hand whose shield the player raises, if it does (`hand::shield_hand`).
    pub shielding: Option<Hand>,
    /// Where the hook of the player's grapple holds, seen from its right shoulder, if it does
    /// (`Footwork::rope`): the right arm reaches up the chain.
    pub reach: Option<Vec3>,
    /// How long the player has been eating (`Player::eat_ms`), 0 while it eats nothing.
    pub eat_ms: u32,
    /// The heading of the mount the player rides (`Riding::heading`), if it rides one: it sits
    /// facing where the mount goes.
    pub mount_heading: Option<f32>,
    /// The heading of the sleeper (`Rest::heading`), if it lies in a bed: on its back, its head
    /// that way.
    pub lying: Option<f32>,
    /// Whether each hand (`Hand::index`) holds an item.
    pub holds: [bool; 2],
    /// Whether each hand (`Hand::index`) was used since the frame before.
    pub used: [bool; 2],
}

/// The angles of each joint, in radians, as Euler angles (X, Y, Z), and the lean of the whole
/// model.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pose {
    pub head: Vec3,
    pub torso: Vec3,
    pub right_arm: Vec3,
    pub left_arm: Vec3,
    pub right_leg: Vec3,
    pub left_leg: Vec3,
    /// The yaw of the whole body.
    pub body_yaw: f32,
    /// The pitch of the whole body, lying forward while it swims, back while it sleeps.
    pub body_pitch: f32,
    /// Where the feet of the model are from the player, in place of under its box: those of a
    /// sleeper (`lying_feet`).
    pub feet: Option<Vec3>,
    /// How far through a roll forward the whole body is, from 0 to 1: it turns once over about
    /// its middle, low to the ground.
    pub tumble: f32,
}

impl Pose {
    pub fn of(&self, part: BodyPart) -> Vec3 {
        match part {
            BodyPart::Head => self.head,
            BodyPart::Torso => self.torso,
            BodyPart::RightArm => self.right_arm,
            BodyPart::LeftArm => self.left_arm,
            BodyPart::RightLeg => self.right_leg,
            BodyPart::LeftLeg => self.left_leg,
        }
    }
}

/// Speed, in blocks per second, at which the limbs swing their widest.
const FULL_SWING_SPEED: f32 = 4.3;
/// Radians of swing per block walked.
const STRIDE: f32 = 2.0;
/// Widest angle of a leg's swing, in radians.
const LEG_SWING: f32 = 0.9;
/// How far the head turns from the body before the body follows it, in radians.
const MAX_HEAD_TURN: f32 = 0.87;
/// How fast the body turns to the head while the player moves, as an exponential rate.
const BODY_FOLLOW: f32 = 8.0;
/// Seconds of a strike of the arm.
const SWING_SECONDS: f32 = 0.3;
/// How fast the swim pose and the swing width ease, as an exponential rate.
const POSE_EASING: f32 = 10.0;
/// How fast the poses of the short moves ease, a mantle and a wall-kick, as an exponential
/// rate: they last a fifth of a second.
const QUICK_POSE_EASING: f32 = 25.0;
/// How far up the arms of a climber hold its ice axes, in radians: the arm of the last bite
/// higher, over the head, the other at the height of the head.
const CLIMB_HIGH_ARM: f32 = -2.9;
const CLIMB_LOW_ARM: f32 = -2.2;
/// The arms of a guard, as in `Pose`, from where the head looks: the right one out ahead of the
/// chest, the left one below the blade, which it must not hide.
const GUARD_RIGHT_ARM: Vec3 = Vec3::new(1.2, 0.0, 0.0);
const GUARD_LEFT_ARM: Vec3 = Vec3::new(0.5, -0.6, 0.0);
/// The way the blade points in a guard, from the hand, in the frame of the look: across the
/// chest to the left shoulder and up, square to who faces the player.
const GUARD_BLADE: Vec3 = Vec3::new(-0.88, 0.47, 0.0);
/// How far back a sliding body leans, in radians.
const SLIDE_LEAN: f32 = 0.9;
/// Seconds of a roll out of a hard landing.
const ROLL_SECONDS: f32 = ROLL_MS as f32 / 1000.0;
/// How far toward the ground the middle of a rolling body goes, at the middle of the roll, for
/// a body 1 high: it is tucked into a ball.
const ROLL_DIP: f32 = 0.2;

/// How far the torso leans forward while sneaking, in radians.
const SNEAK_LEAN: f32 = 0.5;
/// How far forward an arm that holds an item is raised, in radians: the item is held out ahead
/// of the body, as in Minecraft (π/10).
pub const HOLD_RAISE: f32 = PI / 10.0;
/// How much of the swing of the walk an arm that holds an item keeps.
const HOLD_SWAY: f32 = 0.5;
/// How far forward the right arm is raised at the top of a strike, in radians, and how far it
/// is turned in across the body.
const STRIKE_RAISE: f32 = 1.4;
const STRIKE_ACROSS: f32 = 0.4;
/// How far the torso turns with a strike of the right arm, in radians.
const STRIKE_TORSO_TURN: f32 = 0.25;

/// The mirror of the angles (X, Y, Z, as in `Pose`) of a joint across the middle plane of the
/// body: the angles of the left arm doing what the right one does with `angles`.
pub fn mirrored_angles(angles: Vec3) -> Vec3 {
    Vec3::new(angles.x, -angles.y, -angles.z)
}

/// The right arm at `t`, from 0 to 1, of a strike of a player looking `pitch` up or down:
/// raised forward and brought down across the body. Its angles, and the turn of the torso.
fn strike(t: f32, pitch: f32) -> (Vec3, f32) {
    let arc = (t * PI).sin();
    let arm = Vec3::new(
        STRIKE_RAISE * arc - 0.3 * pitch.min(0.0),
        STRIKE_ACROSS * arc,
        0.0,
    );
    (arm, STRIKE_TORSO_TURN * arc)
}

/// A strike `swing` that goes on `delta` seconds: to its end, started again by a `used` hand at
/// once, or by a button `held` once it ended.
fn advance_swing(swing: Option<f32>, held: bool, used: bool, delta: f32) -> Option<f32> {
    match swing {
        _ if used => Some(0.0),
        Some(t) if t + delta / SWING_SECONDS < 1.0 => Some(t + delta / SWING_SECONDS),
        _ if held => Some(0.0),
        _ => None,
    }
}

/// The angle from `a` to `b`, between -π and π.
fn angle_between(a: f32, b: f32) -> f32 {
    (b - a + PI).rem_euclid(TAU) - PI
}

impl PlayerAnimation {
    /// Takes the position of the player this frame, `delta` seconds after the last, and gives
    /// its velocity across the up of its `gravity`.
    pub fn measure(&mut self, position: Vec3, gravity: Gravity, delta: f32) -> Vec2 {
        if let Some(last) = self.last_position.replace(position) {
            let moved = gravity.to_local(position - last).xz();
            if delta > 0.0 && moved.length() < TELEPORT {
                let t = 1.0 - (-delta * VELOCITY_SMOOTHING).exp();
                self.velocity = self.velocity.lerp(moved / delta, t);
            }
        }
        self.velocity
    }

    /// Whether `hand` was used since the frame before.
    pub fn used(&self, hand: Hand) -> bool {
        self.used[hand.index()]
    }

    /// Takes the uses of the hands of the player this frame, and gives which were used since the
    /// last (none the first time they are seen).
    pub fn see_uses(&mut self, uses: HandUses) -> [bool; 2] {
        let seen = self.uses_seen.replace(uses);
        Hand::BOTH.map(|hand| seen.is_some_and(|seen| uses.used_since(seen, hand)))
    }

    /// Takes the blow counter of the player's fencing this frame (`Fencing::blows`), and gives
    /// whether a blow was struck since the last (false the first time it is seen).
    pub fn see_blow(&mut self, blows: u8) -> bool {
        self.blows_seen
            .replace(blows)
            .is_some_and(|seen| seen != blows)
    }

    /// Moves the animation `delta` seconds forward for a player doing `motion`, and gives its
    /// pose.
    pub fn advance(&mut self, motion: Motion, delta: f32, time: f32) -> Pose {
        let ease = 1.0 - (-delta * POSE_EASING).exp();
        let speed = motion.velocity.length();
        let walking = motion.on_ground || motion.is_swimming;
        let target = if walking {
            (speed / FULL_SWING_SPEED).min(1.0)
        } else {
            0.0
        };
        self.walk_amount += (target - self.walk_amount) * ease;
        if walking {
            self.walk_phase = (self.walk_phase + speed * delta * STRIDE).rem_euclid(TAU);
        }
        self.swim += (f32::from(motion.is_swimming) - self.swim) * ease;
        self.glide += (f32::from(motion.is_gliding) - self.glide) * ease;
        self.slide += (f32::from(motion.is_sliding) - self.slide) * ease;
        let quick = 1.0 - (-delta * QUICK_POSE_EASING).exp();
        self.mantle += (f32::from(motion.is_mantling) - self.mantle) * quick;
        self.kick += (f32::from(motion.is_kicking) - self.kick) * quick;
        self.climb += (f32::from(motion.climbing.is_some()) - self.climb) * quick;
        self.guard += (f32::from(motion.is_guarding) - self.guard) * quick;
        if !motion.is_guarding && self.guard < 1e-3 {
            self.guard = 0.0;
        }
        // A shield comes up in the hand that holds it, and goes down in the same one
        if motion.shielding.is_some() {
            self.shield_hand = motion.shielding;
        }
        self.shield += (f32::from(motion.shielding.is_some()) - self.shield) * quick;
        if motion.shielding.is_none() && self.shield < 1e-3 {
            self.shield = 0.0;
            self.shield_hand = None;
        }
        // A roll runs its course at the frame rate, whatever the updates of the server
        if motion.is_rolling && !self.rolling_seen {
            self.roll = Some(0.0);
        }
        self.rolling_seen = motion.is_rolling;
        self.roll = self
            .roll
            .map(|t| t + delta / ROLL_SECONDS)
            .filter(|t| *t < 1.0);

        // The body follows the head: at once when it turns too far, and little by little while
        // the player moves
        let turn = angle_between(self.body_yaw, motion.look.yaw);
        if turn.abs() > MAX_HEAD_TURN {
            self.body_yaw += turn - MAX_HEAD_TURN * turn.signum();
        }
        if speed > 0.1 {
            let follow = 1.0 - (-delta * BODY_FOLLOW).exp();
            self.body_yaw += angle_between(self.body_yaw, motion.look.yaw) * follow;
        }
        // A guard is square to who the player looks at: no shoulder hides the blade
        self.body_yaw += angle_between(self.body_yaw, motion.look.yaw) * self.guard;
        // And so is a shield, square to what it meets
        self.body_yaw += angle_between(self.body_yaw, motion.look.yaw) * self.shield;
        // A climber faces its wall
        if let Some((wall, _)) = motion.climbing {
            self.body_yaw = f32::atan2(-wall.x, -wall.z);
        }
        // A rider faces where its mount goes, whose heading turns +Z where a look turns -Z
        if let Some(heading) = motion.mount_heading {
            self.body_yaw = heading + PI;
        }
        self.body_yaw = self.body_yaw.rem_euclid(TAU);

        // A strike runs to its end, and another starts while the button is held; a use strikes
        // with the arm of the hand used
        self.swing = advance_swing(self.swing, motion.is_swinging, false, delta);
        self.used = motion.used;
        for hand in Hand::BOTH {
            let i = hand.index();
            self.use_swings[i] = advance_swing(self.use_swings[i], false, motion.used[i], delta);
        }

        let swing = self.walk_phase.sin() * LEG_SWING * self.walk_amount;
        // The arms sway a little at rest
        let idle = (time * 1.2).sin() * 0.04;
        let mut pose = Pose {
            head: Vec3::new(
                -motion.look.pitch,
                angle_between(self.body_yaw, motion.look.yaw),
                0.0,
            ),
            right_leg: Vec3::new(swing, 0.0, 0.0),
            left_leg: Vec3::new(-swing, 0.0, 0.0),
            right_arm: Vec3::new(-swing * 0.8, 0.0, 0.05 + idle),
            left_arm: Vec3::new(swing * 0.8, 0.0, -0.05 - idle),
            torso: Vec3::ZERO,
            body_yaw: self.body_yaw,
            body_pitch: 0.0,
            feet: None,
            tumble: 0.0,
        };

        // An arm that holds an item holds it out ahead
        let [right, left] = motion.holds;
        for (arm, holds) in [(&mut pose.right_arm, right), (&mut pose.left_arm, left)] {
            if holds {
                arm.x = arm.x * HOLD_SWAY + HOLD_RAISE;
            }
        }

        if motion.is_sneaking && !motion.is_flying {
            pose.torso.x = -SNEAK_LEAN;
            pose.head.x += SNEAK_LEAN;
            pose.right_arm.x += SNEAK_LEAN * 0.8;
            pose.left_arm.x += SNEAK_LEAN * 0.8;
        }

        if self.swim > 0.0 {
            // Flat, face down, the head raised to look ahead, the arms in a crawl
            pose.body_pitch = -FRAC_PI_2 * self.swim;
            pose.head.x += FRAC_PI_2 * 0.8 * self.swim;
            let stroke = self.walk_phase;
            pose.right_arm.x = pose.right_arm.x.lerp(-PI + stroke.sin() * 0.6, self.swim);
            pose.left_arm.x = pose.left_arm.x.lerp(-PI - stroke.sin() * 0.6, self.swim);
        }

        if self.glide > 0.0 {
            // Stretched out along where it looks, face first, the head raised to look ahead,
            // the arms along the body and a little apart, the legs together
            let g = self.glide;
            pose.body_pitch = pose.body_pitch.lerp(-(FRAC_PI_2 + motion.look.pitch), g);
            pose.head.x = pose.head.x.lerp(FRAC_PI_2 * 0.8, g);
            pose.right_arm = pose.right_arm.lerp(Vec3::new(0.0, 0.0, 0.3), g);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(0.0, 0.0, -0.3), g);
            pose.right_leg = pose.right_leg.lerp(Vec3::new(0.0, 0.0, 0.05), g);
            pose.left_leg = pose.left_leg.lerp(Vec3::new(0.0, 0.0, -0.05), g);
        }

        if self.slide > 0.0 {
            // Leaning back low, the head up to look ahead, the leading leg stretched out ahead
            // and the other folded, an arm back for balance
            let s = self.slide;
            pose.body_pitch = pose.body_pitch.lerp(SLIDE_LEAN, s);
            pose.head.x -= SLIDE_LEAN * 0.8 * s;
            pose.torso = pose.torso.lerp(Vec3::ZERO, s);
            pose.right_leg = pose.right_leg.lerp(Vec3::new(-0.6, 0.0, 0.1), s);
            pose.left_leg = pose.left_leg.lerp(Vec3::new(0.5, 0.0, -0.1), s);
            pose.right_arm = pose.right_arm.lerp(Vec3::new(0.8, 0.0, 0.6), s);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(-1.2, 0.0, -0.2), s);
        }

        if self.mantle > 0.0 {
            // The arms up over the ledge, a knee up onto it, leaning into the wall
            let m = self.mantle;
            pose.body_pitch = pose.body_pitch.lerp(-0.25, m);
            pose.right_arm = pose.right_arm.lerp(Vec3::new(-2.6, 0.0, 0.2), m);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(-2.6, 0.0, -0.2), m);
            pose.right_leg = pose.right_leg.lerp(Vec3::new(-1.2, 0.0, 0.05), m);
            pose.left_leg = pose.left_leg.lerp(Vec3::new(0.3, 0.0, -0.05), m);
        }

        if self.kick > 0.0 {
            // Spread out off the wall: the arms flung up and apart, the legs split
            let k = self.kick;
            pose.torso.y += 0.3 * k;
            pose.right_arm = pose.right_arm.lerp(Vec3::new(-0.6, 0.0, 1.3), k);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(-0.6, 0.0, -1.3), k);
            pose.right_leg = pose.right_leg.lerp(Vec3::new(-1.0, 0.0, 0.2), k);
            pose.left_leg = pose.left_leg.lerp(Vec3::new(0.5, 0.0, -0.1), k);
        }

        if self.climb > 0.0 {
            // Facing the wall, leaning into it, both axes up and biting, one arm higher and its
            // knee lower, the other way round at each bite
            let c = self.climb;
            let bites = motion.climbing.map_or(0, |(_, bites)| bites);
            let side = if bites.is_multiple_of(2) { 1.0 } else { -1.0 };
            let (high, low) = (CLIMB_HIGH_ARM, CLIMB_LOW_ARM);
            let (right, left) = if side > 0.0 { (high, low) } else { (low, high) };
            pose.body_pitch = pose.body_pitch.lerp(-0.15, c);
            pose.head.x = pose.head.x.lerp(-0.4, c);
            pose.head.y = pose.head.y.lerp(0.0, c);
            pose.right_arm = pose.right_arm.lerp(Vec3::new(right, 0.0, 0.25), c);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(left, 0.0, -0.25), c);
            pose.right_leg = pose
                .right_leg
                .lerp(Vec3::new(-0.2 - 0.5 * (1.0 - side), 0.0, 0.1), c);
            pose.left_leg = pose
                .left_leg
                .lerp(Vec3::new(-0.2 - 0.5 * (1.0 + side), 0.0, -0.1), c);
        }

        if let Some(t) = self.roll {
            // Tucked into a ball, the chin in, turning once over forward
            let tuck = (t * PI).sin();
            pose.tumble = t;
            pose.head.x = pose.head.x.lerp(0.6, tuck);
            pose.torso.x = pose.torso.x.lerp(-0.4, tuck);
            pose.right_leg = pose.right_leg.lerp(Vec3::new(-1.7, 0.0, 0.1), tuck);
            pose.left_leg = pose.left_leg.lerp(Vec3::new(-1.7, 0.0, -0.1), tuck);
            pose.right_arm = pose.right_arm.lerp(Vec3::new(-1.2, 0.0, 0.3), tuck);
            pose.left_arm = pose.left_arm.lerp(Vec3::new(-1.2, 0.0, -0.3), tuck);
        }

        if motion.mount_heading.is_some() {
            // Seated: the legs bent forward and apart, the hands on the reins
            pose.right_leg = Vec3::new(-1.4, 0.0, 0.18);
            pose.left_leg = Vec3::new(-1.4, 0.0, -0.18);
            pose.right_arm = Vec3::new(-0.5, 0.0, 0.05);
            pose.left_arm = Vec3::new(-0.5, 0.0, -0.05);
        }

        if let Some(heading) = motion.lying {
            // On its back, still, its head toward the pillow: turned up, the model's top goes
            // to its back, +Z, which the yaw turns to the heading
            self.body_yaw = heading.rem_euclid(TAU);
            return Pose {
                right_arm: Vec3::new(0.0, 0.0, 0.05),
                left_arm: Vec3::new(0.0, 0.0, -0.05),
                body_yaw: self.body_yaw,
                body_pitch: FRAC_PI_2,
                ..default()
            };
        }

        if self.guard > 0.0 {
            // Both hands up before the chest; the wrist turns the blade across it
            // (`turn_the_guarding_wrists`)
            let turn = Vec3::Y * pose.head.y;
            let lean = Vec3::X * pose.torso.x;
            pose.right_arm = pose
                .right_arm
                .lerp(GUARD_RIGHT_ARM + turn - lean, self.guard);
            pose.left_arm = pose.left_arm.lerp(GUARD_LEFT_ARM + turn - lean, self.guard);
        }

        if let Some(hand) = self.shield_hand.filter(|_| self.shield > 0.0) {
            // The arm of the shield up before the chest, the shield across it
            // (`raise_the_shields`)
            let turn = Vec3::Y * pose.head.y;
            let lean = Vec3::X * pose.torso.x;
            let raised = shield_arm(hand) + turn - lean;
            match hand {
                Hand::Main => pose.right_arm = pose.right_arm.lerp(raised, self.shield),
                Hand::Off => pose.left_arm = pose.left_arm.lerp(raised, self.shield),
            }
        }

        if motion.is_drawing {
            // The right arm holds the bow out where the player looks, the left one the string
            let aim = FRAC_PI_2 - motion.look.pitch - pose.torso.x;
            pose.right_arm = Vec3::new(aim, pose.head.y, 0.0);
            pose.left_arm = Vec3::new(aim, pose.head.y - 0.7, 0.0);
        }

        if let Some(toward) = motion.reach.and_then(|toward| toward.try_normalize()) {
            // The right arm holds the chain up toward the hook, as a bow toward the look
            let yaw = (-toward.x).atan2(-toward.z);
            let pitch = -toward.y.clamp(-1.0, 1.0).asin();
            let aim = FRAC_PI_2 - pitch - pose.torso.x;
            pose.right_arm = Vec3::new(aim, angle_between(self.body_yaw, yaw), 0.0);
        }

        if motion.eat_ms > 0 {
            // The right hand brings the food to the mouth, and goes down a little at each bite
            let chewed = motion.eat_ms.saturating_sub(FIRST_BITE_MS) as f32 / BITE_MS as f32;
            let bob = (chewed * PI).cos().abs() * 0.15;
            let aim = FRAC_PI_2 - motion.look.pitch * 0.5 - pose.torso.x;
            pose.right_arm = Vec3::new(aim * 0.85 - bob, pose.head.y + 0.5, 0.0);
        }

        if let Some(t) = self.swing.or(self.use_swings[Hand::Main.index()]) {
            let (arm, turn) = strike(t, motion.look.pitch);
            (pose.right_arm.x, pose.right_arm.y) = (arm.x, arm.y);
            pose.torso.y += turn;
        }
        if let Some(t) = self.use_swings[Hand::Off.index()] {
            // The mirror of the right arm's
            let (arm, turn) = strike(t, motion.look.pitch);
            let arm = mirrored_angles(arm);
            (pose.left_arm.x, pose.left_arm.y) = (arm.x, arm.y);
            pose.torso.y -= turn;
        }
        pose
    }
}

/// The turn of the right hand of a model that guards, from its arm: what it holds goes from
/// pointing ahead to lying across the body, its flat side to who faces the player.
pub fn guarding_wrist(guard: f32) -> Quat {
    let arm = GUARD_RIGHT_ARM;
    let arm = Quat::from_euler(EulerRot::YXZ, arm.y, arm.x, arm.z);
    let frame = |side: Vec3, blade: Vec3| Mat3::from_cols(side, blade, side.cross(blade));
    let held = frame(Vec3::X, third_person_blade());
    let across = frame(Vec3::Z, GUARD_BLADE.normalize());
    let turned = Quat::from_mat3(&(across * held.transpose()));
    Quat::IDENTITY.slerp(arm.inverse() * turned, guard)
}

/// The arm of a shield raised, as in `Pose`, from where the head looks: out ahead of the chest
/// and in toward its middle, the right arm for the main hand, the left one for the off hand.
const SHIELD_ARM: Vec3 = Vec3::new(1.3, 0.7, 0.0);
/// Where the middle of the shield raised is, from the hand, in the frame of the body: a little
/// ahead of the fist that holds it from behind.
const SHIELD_FROM_HAND: Vec3 = Vec3::new(0.0, 0.05, -0.1);

/// The arm that raises a shield in `hand`, as in `Pose`.
pub fn shield_arm(hand: Hand) -> Vec3 {
    match hand {
        Hand::Main => SHIELD_ARM,
        Hand::Off => Vec3::new(SHIELD_ARM.x, -SHIELD_ARM.y, -SHIELD_ARM.z),
    }
}

/// The move of the holder of what the hand `hand` of a model holds from its place at the hand,
/// its shield raised `raised` of the way: from none to the shield upright before the body, its
/// face forward to who faces the player, held by its middle.
pub fn raised_shield_wrist(hand: Hand, raised: f32) -> Transform {
    if raised <= 0.0 {
        return Transform::IDENTITY;
    }
    let arm = shield_arm(hand);
    let arm = Quat::from_euler(EulerRot::YXZ, arm.y, arm.x, arm.z);
    let grip = match hand {
        Hand::Main => sprite_grip(Grip::ThirdPerson),
        Hand::Off => super::hand::mirrored_item(sprite_grip(Grip::ThirdPerson)),
    };
    // Its picture's front (+Z) forward (-Z), upright, read the right way round from ahead
    let facing = Quat::from_rotation_y(PI);
    let rotation = arm.inverse() * facing * grip.rotation.inverse();
    let translation = arm.inverse() * SHIELD_FROM_HAND - rotation * grip.translation;
    Transform {
        translation: Vec3::ZERO.lerp(translation, raised),
        rotation: Quat::IDENTITY.slerp(rotation, raised),
        scale: Vec3::ONE,
    }
}

/// Raises the shields in the hands of the models of the players before their bodies, and lowers
/// them again (`PlayerAnimation::shield`). After the guard of a weapon, which a shield never
/// raises with.
pub fn raise_the_shields(
    bodies: Query<(Entity, &PlayerAnimation)>,
    children: Query<&Children>,
    mut hands: Query<(&ItemHolder, Has<OffHandHolder>, &mut Transform)>,
    mut raised: Local<EntityHashSet>,
    mut rests: Local<bevy::ecs::entity::EntityHashMap<Vec3>>,
) {
    rests.retain(|holder, _| hands.contains(*holder));
    raised.retain(|body| bodies.contains(*body));
    for (body, animation) in &bodies {
        let shields = animation.shield > 0.0 && animation.shield_hand.is_some();
        if !shields && !raised.contains(&body) {
            continue;
        }
        for descendant in children.iter_descendants(body) {
            let Ok((holder, left, mut hand)) = hands.get_mut(descendant) else {
                continue;
            };
            if holder.grip != Grip::ThirdPerson {
                continue;
            }
            let this = if left { Hand::Off } else { Hand::Main };
            // where the hand is, kept from before the first raise
            let rest = *rests.entry(descendant).or_insert(hand.translation);
            let placed = match animation.shield_hand {
                Some(shield) if shield == this && shields => {
                    raised_shield_wrist(this, animation.shield)
                }
                // the other hand, or both once the shield is down
                _ if animation.guard > 0.0 && this == Hand::Main => continue,
                _ => Transform::IDENTITY,
            };
            hand.set_if_neq(placed.with_translation(rest + placed.translation));
        }
        if shields {
            raised.insert(body);
        } else {
            raised.remove(&body);
        }
    }
}

/// Turns what the models of the players and of the replays hold across their bodies as they
/// guard, and back.
pub fn turn_the_guarding_wrists(
    bodies: Query<(Entity, &PlayerAnimation)>,
    children: Query<&Children>,
    mut hands: Query<(&ItemHolder, &mut Transform), Without<OffHandHolder>>,
    mut turned: Local<EntityHashSet>,
) {
    turned.retain(|body| bodies.contains(*body));
    for (body, animation) in &bodies {
        let guards = animation.guard > 0.0;
        if !guards && !turned.contains(&body) {
            continue;
        }
        for descendant in children.iter_descendants(body) {
            if let Ok((holder, mut hand)) = hands.get_mut(descendant) {
                if holder.grip == Grip::ThirdPerson {
                    hand.rotation = guarding_wrist(animation.guard);
                }
            }
        }
        if guards {
            turned.insert(body);
        } else {
            turned.remove(&body);
        }
    }
}

/// Spawns the model of a player with the skin of `material`, under its `PlayerBody`, for a player
/// `height` metres high, every part on `layers`: the game's, or the preview's of the skin screen.
pub fn spawn_player_model(
    body: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    height: f32,
    layers: RenderLayers,
) {
    let scale = height / MODEL_PIXELS;
    body.spawn((
        PlayerModelRoot,
        Transform::from_translation(Vec3::Y * -height / 2.0),
        Visibility::default(),
        layers.clone(),
    ))
    .with_children(|root| {
        let mut part = |part| part_bundle(part, meshes, &material, scale, &layers);
        for leg in [BodyPart::RightLeg, BodyPart::LeftLeg] {
            root.spawn(part(leg));
        }
        root.spawn(part(BodyPart::Torso)).with_children(|torso| {
            for upper in BodyPart::ALL.into_iter().filter(|p| p.hangs_from_torso()) {
                let mut upper_part = torso.spawn(part(upper));
                if upper == BodyPart::RightArm {
                    // The item the player holds, in the hand, which follows the arm
                    upper_part.with_child((
                        ItemHolder::new(Grip::ThirdPerson),
                        Transform::from_translation(HAND * scale),
                        Visibility::default(),
                        layers.clone(),
                    ));
                }
                if upper == BodyPart::LeftArm {
                    // The item of the off hand, in the left hand (`off_hand`)
                    upper_part.with_child((
                        ItemHolder::new(Grip::ThirdPerson),
                        OffHandHolder,
                        // The mirror of the right hand's
                        mirrored(Transform::from_translation(HAND * scale)),
                        Visibility::default(),
                        layers.clone(),
                    ));
                }
            }
        });
    });
}

/// Where the right hand holds an item, in pixels from the joint of the arm: near the end of the
/// arm, at its front. The left hand holds one at its mirror.
const HAND: Vec3 = Vec3::new(0.0, -10.0, -1.0);

/// A part of the model at its joint, with the boxes of its two layers.
fn part_bundle(
    part: BodyPart,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    scale: f32,
    layers: &RenderLayers,
) -> impl Bundle {
    let (first, second) = part.skin_origins();
    let inflate = if part == BodyPart::Head {
        HAT_INFLATE
    } else {
        LAYER_INFLATE
    };
    let center = Transform::from_translation(part.offset() * scale);
    (
        part,
        Transform::from_translation(part.joint() * scale),
        Visibility::default(),
        layers.clone(),
        children![
            (
                Mesh3d(meshes.add(box_mesh(first, part.size(), 0.0, scale))),
                MeshMaterial3d(material.clone()),
                center,
                layers.clone(),
            ),
            (
                Mesh3d(meshes.add(box_mesh(second, part.size(), inflate, scale))),
                MeshMaterial3d(material.clone()),
                center,
                layers.clone(),
            )
        ],
    )
}

/// The material of a skin: drawn as its pixels, the transparent ones cut out.
pub fn skin_material(texture: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 1.0,
        reflectance: 0.1,
        ..default()
    }
}

/// Poses each player's model from what it does: the local player from its camera and its
/// buttons, the others from the last update of the server. The model looks and walks in the
/// frame its body is turned to (`stance::turn_bodies_to_their_gravity`). A pose held by a blow
/// (`blows::PoseHold`) stands still, then goes slowed, as its hold says.
#[allow(clippy::type_complexity)]
pub fn animate_players_system(
    time: Res<Time>,
    mut players: Query<
        (
            &Player,
            &mut PlayerAnimation,
            &Children,
            Has<CurrentPlayerMarker>,
            (Option<&HeldItem>, Option<&OffHandItem>),
            Option<&RemoteMotion>,
            &Transform,
            Option<&mut super::blows::PoseHold>,
        ),
        (Without<PlayerModelRoot>, Without<BodyPart>),
    >,
    camera: Query<&CameraController>,
    mouse: Res<ButtonInput<MouseButton>>,
    ui_mode: Res<UIMode>,
    children: Query<&Children>,
    mut roots: Query<&mut Transform, (With<PlayerModelRoot>, Without<BodyPart>)>,
    mut parts: Query<(&BodyPart, &mut Transform), Without<PlayerModelRoot>>,
) {
    let delta = time.delta_secs();
    for (player, mut animation, player_children, local, (held, off_hand), remote, body, hold) in
        &mut players
    {
        // The others as drawn, a little behind the server's latest (`interpolation`)
        let shown = remote.and_then(RemoteMotion::shown);
        let position = shown.map_or(player.position, |shown| shown.position);
        let gravity = shown.map_or(player.gravity, |shown| shown.gravity);
        let look = match (local, camera.single()) {
            (true, Ok(controller)) => {
                let look = Look {
                    yaw: controller.angle_x,
                    pitch: controller.angle_y,
                };
                // The camera's look is in the frame of its gravity, which the body may still
                // be turning to
                if body.rotation == controller.gravity.rotation() {
                    look
                } else {
                    let look = shared::players::movement::Look {
                        yaw: look.yaw,
                        pitch: look.pitch,
                    };
                    Look::relative_to(body.rotation, view_rotation(controller.gravity, look))
                }
            }
            _ => Look::relative_to(
                body.rotation,
                shown.map_or(player.camera_transform.rotation, |shown| shown.orientation),
            ),
        };
        let struck = animation.see_blow(player.fencing.blows)
            && player.combat == shared::world::CombatStyle::Crossed
            && !player.is_dead();
        let is_swinging = struck
            || if local {
                // A held blow charging is no swing of the arm (`fencing`)
                *ui_mode == UIMode::Closed
                    && mouse.pressed(MouseButton::Left)
                    && !player.is_dead()
                    && !player.fencing.charging()
            } else {
                player.is_swinging
            };
        let motion = Motion {
            look,
            velocity: animation.measure(position, gravity, delta),
            on_ground: player.on_ground,
            is_sneaking: player.is_sneaking,
            is_swimming: player.is_swimming,
            is_gliding: player.is_gliding,
            is_rolling: player.footwork.roll_ms > 0,
            is_sliding: player.footwork.sliding,
            is_mantling: player.footwork.mantle.is_some(),
            is_kicking: player.footwork.kick_ms > 0,
            climbing: player
                .footwork
                .cling
                .filter(|_| !player.is_dead())
                .map(|cling| (cling.wall, player.footwork.bites)),
            is_flying: player.is_flying,
            is_swinging,
            is_drawing: player.bow_draw_ms > 0 && !player.is_dead(),
            is_guarding: player.fencing.guard_ms > 0 && !player.is_dead(),
            shielding: super::hand::shield_hand(
                player,
                held.and_then(|held| held.item()),
                off_hand.and_then(|held| held.item()),
            ),
            reach: player
                .footwork
                .rope
                .filter(|_| !player.is_dead())
                .map(|rope| rope.anchor)
                // Hanging from a zipline, the arm holds the cable up the same way
                .or_else(|| super::zipline::hands_on_cable(player))
                .map(|hold| {
                    // In the frame of the body, turned to its gravity
                    let shoulder = super::grapple::shoulder(player, position, animation.body_yaw);
                    gravity.to_local(hold - shoulder)
                }),
            eat_ms: if player.is_dead() { 0 } else { player.eat_ms },
            mount_heading: player
                .riding
                .map(|riding| riding.heading)
                .or(player.sitting.map(|seat| seat.heading)),
            lying: player.sleeping.map(|rest| rest.heading()),
            holds: [
                held.is_some_and(|held| held.0.is_some()),
                off_hand.is_some_and(|held| held.0.is_some()),
            ],
            used: animation.see_uses(player.hand_uses),
        };
        let posed = hold.map_or(delta, |mut hold| hold.0.advance(delta));
        let mut pose = animation.advance(motion, posed, time.elapsed_secs());
        if let Some(rest) = player.sleeping {
            pose.feet = Some(lying_feet(&rest, player.height) - position);
        }
        apply_pose(
            &pose,
            player.height,
            player_children,
            &children,
            &mut roots,
            &mut parts,
        );
    }
}

/// How far the middle of the head of the model is from its soles, for a body 1 high.
const HEAD_FROM_FEET: f32 = 28.0 / MODEL_PIXELS;
/// How far above the mattress the middle of a sleeper's body is: its head sinks into the pillow.
const LYING_HEIGHT: f32 = 0.2;
/// How far toward the head board from the middle of the head of a bed the head of its sleeper is:
/// on the pillow.
const PILLOW_FROM_MIDDLE: f32 = 0.25;

/// Where the feet of the model of a player `height` high are as it lies in the bed `rest`, its
/// head on the pillow: the whole model is then in the bed, turned about them (`Pose::feet`).
pub fn lying_feet(rest: &Rest, height: f32) -> Vec3 {
    let toward = rest.toward_head();
    let head = rest.head.as_vec3()
        + Vec3::new(0.5, BED_HEIGHT + LYING_HEIGHT, 0.5)
        + toward * PILLOW_FROM_MIDDLE;
    head - toward * HEAD_FROM_FEET * height
}

/// Turns the model under `model_children`, the children of a player or of a ghost, to `pose`,
/// for a body `height` metres high.
pub fn apply_pose(
    pose: &Pose,
    height: f32,
    model_children: &Children,
    children: &Query<&Children>,
    roots: &mut Query<&mut Transform, (With<PlayerModelRoot>, Without<BodyPart>)>,
    parts: &mut Query<(&BodyPart, &mut Transform), Without<PlayerModelRoot>>,
) {
    for body in model_children {
        for descendant in children.iter_descendants(*body) {
            if let Ok(mut root) = roots.get_mut(descendant) {
                root.rotation =
                    Quat::from_rotation_y(pose.body_yaw) * Quat::from_rotation_x(pose.body_pitch);
                // Lying down, the swimmer turns about its middle
                let lift = height / 2.0 * (pose.body_pitch.abs() / FRAC_PI_2);
                root.translation = match pose.feet {
                    Some(feet) => feet,
                    None => Vec3::new(0.0, -height / 2.0 + lift * 0.5, 0.0),
                };
                if pose.tumble > 0.0 {
                    // Rolling, it turns about its middle, which dips toward the ground
                    let t = pose.tumble;
                    let turn = t * t * (3.0 - 2.0 * t) * TAU;
                    root.rotation =
                        Quat::from_rotation_y(pose.body_yaw) * Quat::from_rotation_x(-turn);
                    let middle = Vec3::Y * (-ROLL_DIP * height * (t * PI).sin());
                    root.translation = middle - root.rotation * (Vec3::Y * height / 2.0);
                }
            }
            if let Ok((part, mut transform)) = parts.get_mut(descendant) {
                let angles = pose.of(*part);
                transform.rotation = Quat::from_euler(EulerRot::YXZ, angles.y, angles.x, angles.z);
            }
        }
    }
}

/// Hides the other players who are spectators: no one sees them (`GameMode::Spectator`).
pub fn hide_the_spectators(mut players: Query<(&Player, &mut Visibility), With<RemoteMotion>>) {
    for (player, mut visibility) in &mut players {
        visibility.set_if_neq(if player.game_mode.is_spectator() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

/// Hides the model of a player who is dead: it burst where it died (`burst`), and lies nowhere
/// until it comes back. Hides the local player's model in first person, too, while its camera is
/// drawn from the other side of a portal (`EyeThroughPortal`): the eye is then out of the head,
/// and would see the body below it in the picture through the portal, where a player never sees
/// itself.
pub fn hide_bodies(
    eye: Res<EyeThroughPortal>,
    view_mode: Res<ViewMode>,
    players: Query<(&Player, &Children, Has<CurrentPlayerMarker>)>,
    children: Query<&Children>,
    mut roots: Query<&mut Visibility, With<PlayerModelRoot>>,
) {
    let through = eye.is_through() && *view_mode == ViewMode::FirstPerson;
    for (player, player_children, local) in &players {
        let visibility = if player.is_dead() || (local && through) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for body in player_children {
            for descendant in children.iter_descendants(*body) {
                if let Ok(mut root) = roots.get_mut(descendant) {
                    root.set_if_neq(visibility);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_faces_of_the_head_lie_where_the_skins_put_them() {
        let (first, second) = BodyPart::Head.skin_origins();
        let rects = face_rects(first, BodyPart::Head.size());
        // Front, back, right, left, top, bottom
        assert_eq!(rects[0], Rect::new(8.0, 8.0, 16.0, 16.0));
        assert_eq!(rects[1], Rect::new(24.0, 8.0, 32.0, 16.0));
        assert_eq!(rects[2], Rect::new(0.0, 8.0, 8.0, 16.0));
        assert_eq!(rects[3], Rect::new(16.0, 8.0, 24.0, 16.0));
        assert_eq!(rects[4], Rect::new(8.0, 0.0, 16.0, 8.0));
        assert_eq!(rects[5], Rect::new(16.0, 0.0, 24.0, 8.0));
        assert_eq!(
            face_rects(second, BodyPart::Head.size())[0].min,
            Vec2::new(40.0, 8.0)
        );
    }

    #[test]
    fn every_face_of_every_part_lies_inside_the_skin_and_none_overlap() {
        let mut taken = vec![false; (SKIN_SIZE * SKIN_SIZE) as usize];
        for part in BodyPart::ALL {
            let (first, second) = part.skin_origins();
            for origin in [first, second] {
                for rect in face_rects(origin, part.size()) {
                    assert!(rect.max.x <= SKIN_SIZE as f32 && rect.max.y <= SKIN_SIZE as f32);
                    for y in rect.min.y as u32..rect.max.y as u32 {
                        for x in rect.min.x as u32..rect.max.x as u32 {
                            let cell = &mut taken[(y * SKIN_SIZE + x) as usize];
                            assert!(!*cell, "{part:?} overlaps at {x}, {y}");
                            *cell = true;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_box_faces_outward_and_is_as_large_as_its_pixels() {
        let mesh = box_mesh(UVec2::ZERO, Vec3::new(8.0, 12.0, 4.0), 0.0, 0.1);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        let max = positions
            .iter()
            .fold(Vec3::ZERO, |m, p| m.max(Vec3::from_array(*p)));
        assert!((max - Vec3::new(0.4, 0.6, 0.2)).length() < 1e-6);
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("no indices");
        };
        // Each triangle turns counter-clockwise about its outward normal
        for (face, tri) in indices.chunks(3).enumerate() {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(positions[tri[i] as usize]));
            let normal = (b - a).cross(c - a).normalize();
            assert!(
                (normal - FACES[face / 2].0).length() < 1e-5,
                "face {}: {normal}",
                face / 2
            );
        }
    }

    #[test]
    fn the_front_of_the_face_looks_toward_minus_z_with_its_left_eye_at_plus_x() {
        // The left of the front in the skin is the model's right, +X
        let (normal, corners) = FACES[0];
        assert_eq!(normal, Vec3::NEG_Z);
        assert!(corners[0].x > 0.0 && corners[1].x < 0.0);
    }

    #[test]
    fn a_look_is_read_back_from_a_camera_rotation() {
        let rotation = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.3);
        let look = Look::of_rotation(rotation);
        assert!((look.yaw - 0.7).abs() < 1e-5, "{look:?}");
        assert!((look.pitch - 0.3).abs() < 1e-5, "{look:?}");
    }

    /// A body turned to its gravity reads the look of a camera of the world in its frame.
    #[test]
    fn a_turned_body_looks_in_the_frame_of_its_gravity() {
        let look = shared::players::movement::Look {
            yaw: 0.7,
            pitch: 0.3,
        };
        for gravity in Gravity::ALL {
            let camera = view_rotation(gravity, look);
            let read = Look::relative_to(gravity.rotation(), camera);
            assert!((read.yaw - 0.7).abs() < 1e-5, "{gravity:?} {read:?}");
            assert!((read.pitch - 0.3).abs() < 1e-5, "{gravity:?} {read:?}");
        }
        // Under the world's gravity, the look of before
        let camera = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.3);
        assert_eq!(
            Look::relative_to(Gravity::Down.rotation(), camera),
            Look::of_rotation(camera)
        );
    }

    #[test]
    fn walking_on_a_wall_is_measured_across_its_up() {
        let mut animation = PlayerAnimation::default();
        let position = Vec3::new(0.5, 70.0, 0.5);
        animation.measure(position, Gravity::East, 1.0 / 60.0);
        // Along the wall, up the world's y: across the east gravity's up (-X)
        let mut velocity = Vec2::ZERO;
        for i in 1..=120 {
            let at = position + Vec3::Y * (i as f32 * 0.05);
            velocity = animation.measure(at, Gravity::East, 1.0 / 60.0);
        }
        assert!((velocity.length() - 3.0).abs() < 0.05, "{velocity}");
    }

    fn walk(animation: &mut PlayerAnimation, motion: Motion, seconds: f32) -> Pose {
        let mut pose = Pose::default();
        for frame in 0..(seconds * 60.0) as u32 {
            pose = animation.advance(motion, 1.0 / 60.0, frame as f32 / 60.0);
        }
        pose
    }

    #[test]
    fn a_raised_shield_stands_up_before_the_body_its_face_forward_in_either_hand() {
        for hand in Hand::BOTH {
            let mut animation = PlayerAnimation::default();
            let standing = Motion {
                on_ground: true,
                ..default()
            };
            let raising = Motion {
                shielding: Some(hand),
                ..standing
            };
            let pose = walk(&mut animation, raising, 0.3);
            assert!(animation.shield > 0.95, "{hand:?} up within the raise");
            let arm = match hand {
                Hand::Main => pose.right_arm,
                Hand::Off => pose.left_arm,
            };
            let arm = Quat::from_euler(EulerRot::YXZ, arm.y, arm.x, arm.z);
            // where the hand is from the shoulder: ahead of the body, toward its middle
            let reach = arm * Vec3::NEG_Y;
            assert!(reach.z < -0.6, "{hand:?} ahead: {reach}");
            let inward = match hand {
                Hand::Main => -reach.x,
                Hand::Off => reach.x,
            };
            assert!(inward > 0.1, "{hand:?} toward the middle: {reach}");
            // the shield, upright, its face to who stands ahead of the player
            let grip = match hand {
                Hand::Main => sprite_grip(Grip::ThirdPerson),
                Hand::Off => super::super::hand::mirrored_item(sprite_grip(Grip::ThirdPerson)),
            };
            let wrist = raised_shield_wrist(hand, animation.shield);
            let shield = arm * wrist.rotation * grip.rotation;
            let front = shield * Vec3::Z;
            assert!(front.z < -0.9, "{hand:?} its face forward: {front}");
            assert!((shield * Vec3::Y).y > 0.9, "{hand:?} upright");
            let middle = arm * (wrist.translation + wrist.rotation * grip.translation);
            assert!(middle.z < 0.0, "{hand:?} ahead of the hand: {middle}");
            // and down again, the hand empty of it
            walk(&mut animation, standing, 0.5);
            assert_eq!(animation.shield, 0.0);
            assert_eq!(animation.shield_hand, None);
        }
    }

    #[test]
    fn a_rider_sits_its_legs_forward_facing_where_its_mount_goes() {
        let mut animation = PlayerAnimation::default();
        let motion = Motion {
            velocity: Vec2::new(0.0, 8.0),
            on_ground: true,
            mount_heading: Some(0.0),
            ..default()
        };
        let pose = walk(&mut animation, motion, 0.5);
        assert_eq!(pose.right_leg.x, pose.left_leg.x);
        assert!(pose.right_leg.x < -1.0, "{pose:?}");
        assert!((pose.body_yaw - PI).abs() < 1e-4, "{pose:?}");
    }

    #[test]
    fn a_sleeper_lies_on_its_back_in_its_bed_its_head_on_the_pillow_whichever_way_it_is_turned() {
        use shared::world::BlockDirection;
        let height = shared::players::PLAYER_HEIGHT;
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let toward = shared::world::decor::bed_head_step(direction);
            let rest = Rest {
                foot: IVec3::new(10, 4, -3),
                head: IVec3::new(10, 4, -3) + toward,
                direction,
                slept_ms: 0,
            };
            let mut animation = PlayerAnimation::default();
            let motion = Motion {
                lying: Some(rest.heading()),
                ..default()
            };
            let pose = walk(&mut animation, motion, 0.2);
            assert_eq!(pose.body_pitch, FRAC_PI_2);
            let root =
                Quat::from_rotation_y(pose.body_yaw) * Quat::from_rotation_x(pose.body_pitch);
            // the top of the model toward the head of the bed, its face up
            assert!(
                (root * Vec3::Y).distance(toward.as_vec3()) < 1e-5,
                "{direction:?}"
            );
            assert!(
                (root * Vec3::NEG_Z).distance(Vec3::Y) < 1e-5,
                "{direction:?}"
            );
            // its head on the pillow of the head of the bed, its feet in the foot
            let feet = lying_feet(&rest, height);
            let head = feet + root * Vec3::Y * HEAD_FROM_FEET * height;
            assert_eq!(head.floor().as_ivec3(), rest.head, "{direction:?} {head}");
            assert_eq!(feet.floor().as_ivec3(), rest.foot, "{direction:?} {feet}");
            assert!(head.y > rest.head.y as f32 + BED_HEIGHT, "{head}");
        }
    }

    #[test]
    fn a_walker_swings_its_legs_and_arms_against_each_other() {
        let mut animation = PlayerAnimation::default();
        let motion = Motion {
            velocity: Vec2::new(0.0, -4.3),
            on_ground: true,
            ..default()
        };
        let mut widest: f32 = 0.0;
        for frame in 0..120 {
            let pose = animation.advance(motion, 1.0 / 60.0, frame as f32 / 60.0);
            assert!((pose.right_leg.x + pose.left_leg.x).abs() < 1e-5);
            assert!(pose.right_leg.x * pose.right_arm.x <= 1e-4);
            widest = widest.max(pose.right_leg.x.abs());
        }
        assert!(widest > 0.6, "{widest}");

        // Standing still, the legs come back together
        let pose = walk(
            &mut animation,
            Motion {
                on_ground: true,
                ..default()
            },
            1.0,
        );
        assert!(pose.right_leg.x.abs() < 0.05, "{pose:?}");
    }

    #[test]
    fn the_body_follows_a_head_that_turns_too_far() {
        let mut animation = PlayerAnimation::default();
        let look = Look {
            yaw: 0.5,
            pitch: 0.0,
        };
        let pose = walk(&mut animation, Motion { look, ..default() }, 0.5);
        assert_eq!(
            pose.body_yaw, 0.0,
            "a small turn of the head is the head's alone"
        );
        assert!((pose.head.y - 0.5).abs() < 1e-5);

        let look = Look {
            yaw: 2.0,
            pitch: 0.4,
        };
        let pose = walk(&mut animation, Motion { look, ..default() }, 0.1);
        assert!((pose.head.y - MAX_HEAD_TURN).abs() < 1e-4, "{pose:?}");
        assert!(
            (pose.head.x + 0.4).abs() < 1e-5,
            "looking down tips the head forward"
        );

        // Moving, the body turns to face where the player looks
        let moving = Motion {
            look,
            velocity: Vec2::new(1.0, 0.0),
            on_ground: true,
            ..default()
        };
        let pose = walk(&mut animation, moving, 2.0);
        assert!(pose.head.y.abs() < 0.01, "{pose:?}");
    }

    /// How far ahead of its shoulder the hand of an arm at `angles` is, in arms.
    fn ahead(angles: Vec3) -> f32 {
        let arm = Quat::from_euler(EulerRot::YXZ, angles.y, angles.x, angles.z);
        (arm * Vec3::NEG_Y).dot(Vec3::NEG_Z)
    }

    #[test]
    fn a_swinging_player_strikes_with_its_right_arm_until_the_strike_ends() {
        let mut animation = PlayerAnimation::default();
        let swinging = Motion {
            is_swinging: true,
            ..default()
        };
        let pose = walk(&mut animation, swinging, SWING_SECONDS / 2.0);
        assert!(ahead(pose.right_arm) > 0.8, "{pose:?}");
        let pose = walk(&mut animation, Motion::default(), SWING_SECONDS);
        assert!(animation.swing.is_none());
        assert!(pose.right_arm.x.abs() < 0.1, "{pose:?}");
    }

    #[test]
    fn a_use_strikes_with_the_arm_of_the_hand_used_the_left_one_as_the_mirror_of_the_right() {
        let pose_after_a_use_of = |hand: Hand| {
            let mut animation = PlayerAnimation::default();
            let mut used = [false; 2];
            used[hand.index()] = true;
            let holds = [true, true];
            animation.advance(
                Motion {
                    used,
                    holds,
                    ..default()
                },
                1.0 / 60.0,
                0.0,
            );
            walk(
                &mut animation,
                Motion { holds, ..default() },
                SWING_SECONDS / 2.0,
            )
        };
        let right = pose_after_a_use_of(Hand::Main);
        let left = pose_after_a_use_of(Hand::Off);
        assert!(ahead(right.right_arm) > 0.8, "{right:?}");
        assert!(ahead(left.left_arm) > 0.8, "{left:?}");
        assert_eq!(left.left_arm, mirrored_angles(right.right_arm));
        assert_eq!(left.right_arm, mirrored_angles(right.left_arm));
        assert_eq!(left.torso.y, -right.torso.y);
        // The mirrored angles turn the arm as the mirror of the right one's turn
        let turn = |angles: Vec3| Quat::from_euler(EulerRot::YXZ, angles.y, angles.x, angles.z);
        let (r, l) = (turn(right.right_arm), turn(left.left_arm));
        assert!(l.angle_between(Quat::from_xyzw(r.x, -r.y, -r.z, r.w)) < 1e-5);
    }

    #[test]
    fn an_arm_that_holds_an_item_holds_it_out_ahead() {
        let mut animation = PlayerAnimation::default();
        let pose = animation.advance(
            Motion {
                holds: [false, true],
                ..default()
            },
            1.0 / 60.0,
            0.0,
        );
        assert!(ahead(pose.left_arm) > 0.2, "{pose:?}");
        assert_eq!(pose.right_arm.x, 0.0);
    }

    #[test]
    fn the_speed_is_read_from_the_moves_and_a_teleport_is_not_one() {
        let mut animation = PlayerAnimation::default();
        let mut position = Vec3::ZERO;
        for _ in 0..60 {
            position.z -= 4.0 / 60.0;
            animation.measure(position, Gravity::Down, 1.0 / 60.0);
        }
        assert!((animation.velocity - Vec2::new(0.0, -4.0)).length() < 0.01);
        let before = animation.velocity;
        animation.measure(position + Vec3::X * 50.0, Gravity::Down, 1.0 / 60.0);
        assert_eq!(animation.velocity, before);
    }

    #[test]
    fn a_swimmer_lies_flat_and_a_sneaker_leans() {
        let mut animation = PlayerAnimation::default();
        let swimming = Motion {
            is_swimming: true,
            ..default()
        };
        let pose = walk(&mut animation, swimming, 1.0);
        assert!((pose.body_pitch + FRAC_PI_2).abs() < 0.01, "{pose:?}");

        let mut animation = PlayerAnimation::default();
        let sneaking = Motion {
            is_sneaking: true,
            on_ground: true,
            ..default()
        };
        let pose = walk(&mut animation, sneaking, 0.2);
        assert_eq!(pose.torso.x, -SNEAK_LEAN);
        assert_eq!(pose.body_pitch, 0.0);
    }

    #[test]
    fn a_glider_lies_along_where_it_looks() {
        for pitch in [0.0, 0.5] {
            let mut animation = PlayerAnimation::default();
            let gliding = Motion {
                is_gliding: true,
                look: Look { yaw: 0.0, pitch },
                ..default()
            };
            let pose = walk(&mut animation, gliding, 1.0);
            let lying = -(FRAC_PI_2 + pitch);
            assert!((pose.body_pitch - lying).abs() < 0.01, "{pose:?}");
        }
    }

    #[test]
    fn a_roll_tucks_the_body_turns_it_over_once_and_ends() {
        let mut animation = PlayerAnimation::default();
        let rolling = Motion {
            is_rolling: true,
            on_ground: true,
            ..default()
        };
        let start = walk(&mut animation, rolling, 0.05);
        assert!(start.tumble > 0.0 && start.tumble < 0.2, "{start:?}");
        let middle = walk(&mut animation, rolling, ROLL_SECONDS / 2.0 - 0.05);
        assert!((middle.tumble - 0.5).abs() < 0.05, "{middle:?}");
        assert!(middle.right_leg.x < -1.5, "the knees up: {middle:?}");
        // Still seen rolling by a late update, it rolls once only
        let after = walk(&mut animation, rolling, ROLL_SECONDS);
        assert_eq!(after.tumble, 0.0);
        let still = walk(&mut animation, Motion::default(), 0.1);
        assert_eq!(still.tumble, 0.0);
    }

    #[test]
    fn a_slider_leans_back_a_mantler_reaches_up_and_a_kicker_spreads_out() {
        let mut animation = PlayerAnimation::default();
        let sliding = Motion {
            is_sliding: true,
            is_sneaking: true,
            on_ground: true,
            velocity: Vec2::new(0.0, -7.0),
            ..default()
        };
        let pose = walk(&mut animation, sliding, 0.5);
        assert!((pose.body_pitch - SLIDE_LEAN).abs() < 0.01, "{pose:?}");
        assert!(pose.right_leg.x < -0.5 && pose.left_leg.x > 0.4, "{pose:?}");
        // It stands up again as the slide ends
        let pose = walk(&mut animation, Motion::default(), 0.5);
        assert!(pose.body_pitch.abs() < 0.01, "{pose:?}");

        let mut animation = PlayerAnimation::default();
        let mantling = Motion {
            is_mantling: true,
            ..default()
        };
        let pose = walk(&mut animation, mantling, 0.2);
        assert!(
            pose.right_arm.x < -2.4 && pose.left_arm.x < -2.4,
            "{pose:?}"
        );
        assert!(pose.right_leg.x < -1.0, "{pose:?}");

        let mut animation = PlayerAnimation::default();
        let kicking = Motion {
            is_kicking: true,
            ..default()
        };
        let pose = walk(&mut animation, kicking, 0.2);
        assert!(pose.right_arm.z > 1.2 && pose.left_arm.z < -1.2, "{pose:?}");
        let pose = walk(&mut animation, Motion::default(), 0.3);
        assert!(pose.right_arm.z < 0.2, "{pose:?}");
    }

    #[test]
    fn a_climber_faces_its_wall_axes_up_and_bites_with_one_arm_then_the_other() {
        let mut animation = PlayerAnimation::default();
        // Looking away from the wall, at +X
        let look = Look {
            yaw: -FRAC_PI_2,
            pitch: 0.0,
        };
        let climbing = |bites| Motion {
            climbing: Some((Vec3::NEG_Z, bites)),
            look,
            ..default()
        };
        let pose = walk(&mut animation, climbing(4), 0.3);
        assert!(pose.body_yaw.abs() < 1e-4, "faces the wall at -Z: {pose:?}");
        assert!(
            pose.right_arm.x < -2.8 && pose.left_arm.x < -2.1,
            "{pose:?}"
        );
        assert!(pose.right_arm.x < pose.left_arm.x, "{pose:?}");
        let pose = walk(&mut animation, climbing(5), 0.3);
        assert!(
            pose.left_arm.x < pose.right_arm.x,
            "the other arm: {pose:?}"
        );
        let pose = walk(&mut animation, Motion::default(), 0.3);
        assert!(pose.right_arm.x > -0.5, "{pose:?}");
    }

    #[test]
    fn a_guard_holds_the_blade_up_across_the_body_and_lowers_it_again() {
        // The way the blade points, and where the hand is from the joint of the arm
        let held = |animation: &PlayerAnimation, pose: &Pose| {
            let arm = pose.right_arm;
            let arm = Quat::from_euler(EulerRot::YXZ, arm.y, arm.x, arm.z);
            let blade = arm * guarding_wrist(animation.guard) * third_person_blade();
            (blade, arm * Vec3::NEG_Y)
        };
        let mut animation = PlayerAnimation::default();
        let holds = [true, false];
        let standing = Motion {
            holds,
            on_ground: true,
            ..default()
        };
        let pose = walk(&mut animation, standing, 0.5);
        let (carried, _) = held(&animation, &pose);
        assert!(carried.x.abs() < 0.1, "carried ahead: {carried}");
        let guarding = Motion {
            is_guarding: true,
            ..standing
        };
        // Up within the time of a perfect parry
        let pose = walk(&mut animation, guarding, 0.15);
        let (blade, hand) = held(&animation, &pose);
        assert!(
            blade.x < -0.6 && blade.y > 0.3 && blade.z.abs() < 0.3,
            "{blade}"
        );
        assert!(hand.z < -0.6, "the hand out ahead of the body: {hand}");
        let pose = walk(&mut animation, standing, 0.5);
        assert!(held(&animation, &pose).0.distance(carried) < 0.1);
        assert_eq!(animation.guard, 0.0);
    }

    #[test]
    fn a_fencing_blow_struck_on_release_starts_a_swing_once() {
        let mut animation = PlayerAnimation::default();
        // First time seen: no phantom swing
        assert!(!animation.see_blow(3));
        assert!(!animation.see_blow(3));
        // A held blow or finisher increments the counter: starts a strike
        assert!(animation.see_blow(4));
        animation.advance(
            Motion {
                is_swinging: true,
                ..default()
            },
            0.05,
            0.05,
        );
        assert!(animation.swing.is_some());
        assert!(!animation.see_blow(4));
    }
}
