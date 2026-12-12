//! What a player holds in its hand. In first person the player sees, in the lower right of the
//! screen, its right arm and the item of its selected hotbar slot (the view model): they bob
//! while it walks, strike while the left button is held, push forward when the right hand places
//! a block or uses an item (`hands::HandUses`), and go down and up again when the item in the
//! hand changes. The others, and the player itself in third person, see the item in the right
//! hand of its model, which follows the arm. An enchanted item glints in either
//! (`dropped_items::glint`).
//!
//! Everything here is placed for the right hand; the left one, which holds the off hand's item
//! (`off_hand`), is its mirror across the middle of the body or of the screen (`mirrored`,
//! `mirrored_item`), never a placement of its own.
//!
//! The view model is a child of the player's camera, on a layer that only that camera draws
//! (`VIEW_MODEL_LAYER`): no portal shows it. It is drawn small and close to the eye, nearer
//! than any wall can be to a player's eye (half of `PLAYER_WIDTH`), so it never sinks into one.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI, TAU};

use super::compass::{CompassNeedle, HomeNeedle};
use bevy::{
    asset::AssetId,
    camera::visibility::RenderLayers,
    light::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
};
use shared::players::bow::{full_draw_ms, power_of};
use shared::players::hands::Hand;
use shared::players::{Held, Inventory, Player, ViewMode};
use shared::world::{CombatStyle, ItemId, ItemStack};

use crate::camera::{CameraController, FOV_DEGREES};
use crate::dropped_items::glint::Glints;
use crate::dropped_items::mesh::{ItemLook, ItemLooks};
use crate::portal::VIEW_MODEL_LAYER;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
use crate::world::MaterialResource;

use super::model::{box_mesh, BodyPart, PlayerAnimation, HOLD_RAISE, LAYER_INFLATE, MODEL_PIXELS};
use super::CurrentPlayerMarker;

/// The materials the arm and the pictures of the view model are drawn with: a copy of each,
/// unlit, dimmed as a whole with the light of the day (`light_the_view_model`). The world's own
/// materials would leave the hand in the dark whenever the sun is ahead of the eye.
#[derive(Resource, Default)]
pub struct ViewModelMaterials(HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>);

impl ViewModelMaterials {
    /// The unlit copy of `material`, made the first time it is asked for.
    pub(super) fn unlit(
        &mut self,
        material: &Handle<StandardMaterial>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(copy) = self.0.get(&material.id()) {
            return copy.clone();
        }
        let Some(lit) = materials.get(material) else {
            return material.clone();
        };
        let copy = materials.add(StandardMaterial {
            unlit: true,
            ..lit.clone()
        });
        self.0.insert(material.id(), copy.clone());
        copy
    }

    /// Lets go of the copy of `material`, which nothing is drawn with any more.
    pub(super) fn forget(&mut self, material: &Handle<StandardMaterial>) {
        self.0.remove(&material.id());
    }
}

/// The item a player holds: that of its selected hotbar slot. The local player's follows its
/// hotbar (`track_the_local_held_item`), the others' the server (`PlayerStateView::held`).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HeldItem(pub Option<Held>);

impl HeldItem {
    /// The item held, if any.
    pub fn item(self) -> Option<ItemId> {
        self.0.map(|held| held.item)
    }
}

/// The material of a player's skin, which its model and its arm in first person are drawn with.
#[derive(Component, Debug, Clone)]
pub struct SkinMaterial(pub Handle<StandardMaterial>);

/// Where an item is held, which decides where and how big it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// In the view model, seen from the eye.
    FirstPerson,
    /// In a hand of a player's model.
    ThirdPerson,
}

/// An entity that draws an item in a hand as its child (`HeldItemMesh`): in the right hand of
/// a model, or in the view model.
#[derive(Component, Debug)]
pub struct ItemHolder {
    pub grip: Grip,
    /// The item to draw, if any: `draw_held_items` follows it.
    pub wanted: Option<ItemId>,
    /// How far the bow in it is drawn, if it is (`bow::draw_stage`), or where the needle of the
    /// compass in it points (`compass::CompassNeedle`).
    pub draw: Option<u8>,
    /// Whether the item is enchanted, which draws its glint (`glint`).
    pub enchanted: bool,
}

impl ItemHolder {
    pub fn new(grip: Grip) -> Self {
        Self {
            grip,
            wanted: None,
            draw: None,
            enchanted: false,
        }
    }
}

/// The mesh of the item drawn by an `ItemHolder`, how far drawn a bow it shows, and whether it
/// glints.
#[derive(Component, Debug)]
pub struct HeldItemMesh(pub ItemId, pub Option<u8>, pub bool);

/// The frame the view model hangs from, the child of the player's camera: it stretches with the
/// field of view (`frame_scale`), so that the hand stays the same on screen while the player
/// sprints or zooms.
#[derive(Component, Debug)]
pub struct ViewModelFrame;

/// The root of the view model, a child of its frame, moved by its `HandMotion`.
#[derive(Component, Debug)]
pub struct ViewModel;

/// The arm of the view model.
#[derive(Component, Debug)]
pub struct ViewModelArm;

/// Seconds the hand takes to go down out of sight, or up again, when the item in it changes.
const EQUIP_SECONDS: f32 = 0.15;
/// Seconds of the push of the hand when a block is placed or an item used.
const USE_SECONDS: f32 = 0.25;

/// What moves the view model from one frame to the next, besides the walk and the strike, which
/// it reads from the player's `PlayerAnimation`.
#[derive(Component, Debug, Default, Clone, PartialEq)]
pub struct HandMotion {
    /// The item in the view model: the one held, once the hand went down to change it.
    pub shown: Option<ItemId>,
    /// Whether the item shown is enchanted: that of the one held, once it is shown.
    pub enchanted: bool,
    /// From 0, the hand raised, to 1, out of sight below the screen.
    pub lowered: f32,
    /// Where the hand is in its push, from 0 to 1, while it pushes.
    pub using: Option<f32>,
    /// From 0, the shield in it at rest, to 1, raised before the eye (`raise_the_shield`).
    pub shield: f32,
}

impl HandMotion {
    /// Moves the hand `delta` seconds forward, the player holding `held` and having just placed
    /// a block or used an item if `used`. Another item lowers the hand, which takes it at the
    /// bottom and comes up with it.
    pub fn advance(&mut self, held: Option<ItemId>, used: bool, delta: f32) {
        self.using = match self.using {
            _ if used => Some(0.0),
            Some(t) if t + delta / USE_SECONDS < 1.0 => Some(t + delta / USE_SECONDS),
            _ => None,
        };
        let step = delta / EQUIP_SECONDS;
        if held != self.shown {
            self.lowered = (self.lowered + step).min(1.0);
            if self.lowered >= 1.0 {
                self.shown = held;
            }
        } else {
            self.lowered = (self.lowered - step).max(0.0);
        }
    }

    /// Brings the shield in the hand up before the eye while it is `raised`, or down again,
    /// `delta` seconds on: as fast as the shield rises in the game (`shield::RAISE_MS`), a
    /// little faster down.
    pub fn raise_shield(&mut self, raised: bool, delta: f32) {
        self.shield = if raised {
            (self.shield + delta / SHIELD_UP_SECONDS).min(1.0)
        } else {
            (self.shield - delta / SHIELD_DOWN_SECONDS).max(0.0)
        };
    }
}

/// Seconds the shield in the view model takes to come up before the eye, and to go down.
const SHIELD_UP_SECONDS: f32 = shared::players::shield::RAISE_MS as f32 / 1000.0 * 0.6;
const SHIELD_DOWN_SECONDS: f32 = 0.12;

/// The hand that holds the shield `player` raises, if it raises one: the main one if it holds a
/// shield (`main`), else the off hand (`off`). The others' shields are seen raised as their
/// movement says (`Player::shield_ms`), as the local player's is predicted.
pub fn shield_hand(player: &Player, main: Option<ItemId>, off: Option<ItemId>) -> Option<Hand> {
    if player.shield_ms == 0 || player.is_dead() {
        None
    } else if main == Some(ItemId::Shield) {
        Some(Hand::Main)
    } else if off == Some(ItemId::Shield) {
        Some(Hand::Off)
    } else {
        None
    }
}

/// An easing out of `t`, from 0 to 1: quick at first, settling at the end.
fn ease_out(t: f32) -> f32 {
    let left = 1.0 - t.clamp(0.0, 1.0);
    1.0 - left * left * left
}

/// Where the hand goes as it raises the shield `raised` of the way: in toward the middle of the
/// screen and up, behind the shield.
pub fn raise_the_shield(raised: f32) -> HandOffset {
    HandOffset {
        translation: SHIELD_HAND * ease_out(raised),
        rotation: Quat::IDENTITY,
    }
}

/// How far the hand moves from its rest to hold the shield up, before it is shrunk.
const SHIELD_HAND: Vec3 = Vec3::new(-0.5, 0.25, 0.0);
/// Where the shield raised stands in the view, in the space of the frame of the view model: on
/// the side of its hand and below the crosshair, which it leaves clear, near enough to hide a
/// part of the screen, as in the block games; its face to the eye, turned a little to show it is a shield and
/// not a picture.
const SHIELD_RAISED_AT: Vec3 = Vec3::new(0.055, -0.05, -0.17);
const SHIELD_RAISED_SIZE: f32 = 0.115;
const SHIELD_RAISED_TURN: (f32, f32) = (-0.18, -0.08);

/// The place of the holder of the shield in the right hand of the view model at `root`, raised
/// `raised` of the way: from its place in the fist (none), to where the shield faces the eye
/// before the middle of the screen (`SHIELD_RAISED_AT`). The left hand's is its mirror.
pub fn raised_shield_holder(root: Transform, raised: f32) -> Transform {
    let raised = ease_out(raised);
    if raised <= 0.0 {
        return Transform::IDENTITY;
    }
    let target = Transform::from_translation(SHIELD_RAISED_AT)
        .with_rotation(
            Quat::from_rotation_y(SHIELD_RAISED_TURN.0)
                * Quat::from_rotation_x(SHIELD_RAISED_TURN.1),
        )
        .with_scale(Vec3::splat(SHIELD_RAISED_SIZE));
    let grip = sprite_grip(Grip::FirstPerson);
    let holder =
        root.compute_affine().inverse() * target.compute_affine() * grip.compute_affine().inverse();
    let holder = Transform::from_matrix(holder.into());
    Transform {
        translation: Vec3::ZERO.lerp(holder.translation, raised),
        rotation: Quat::IDENTITY.slerp(holder.rotation, raised),
        scale: Vec3::ONE.lerp(holder.scale, raised),
    }
}

/// How the picture of a tool is placed in the right hand when held by `grip` (`right_grip`).
pub fn sprite_grip(grip: Grip) -> Transform {
    match grip {
        Grip::FirstPerson => held_by_the_handle(
            on_its_side(FIRST_PERSON_TILT, FIRST_PERSON_YAW),
            FIRST_PERSON_SIZE,
            FIRST_PERSON_GRIP,
        ),
        Grip::ThirdPerson => held_by_the_handle(
            on_its_side(THIRD_PERSON_TILT, 0.0),
            THIRD_PERSON_SIZE,
            Vec3::ZERO,
        ),
    }
}

/// A move of the hand from where it rests: an offset in the space of the camera, in metres of the
/// view model before it is shrunk (`VIEW_MODEL_SCALE`), and a turn about the hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandOffset {
    pub translation: Vec3,
    pub rotation: Quat,
}

impl HandOffset {
    pub const NONE: HandOffset = HandOffset {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
    };

    /// This move, then `other` from where it leaves the hand.
    pub fn then(self, other: HandOffset) -> HandOffset {
        HandOffset {
            translation: self.translation + other.translation,
            rotation: self.rotation * other.rotation,
        }
    }
}

/// How far the hand sways sideways and dips at each step of a walk at full speed.
const BOB_SWAY: f32 = 0.11;
const BOB_DIP: f32 = 0.15;

/// The bob of the hand of a player whose legs are at `walk_phase` of their swing, `walk_amount`
/// wide (`PlayerAnimation`): it sways from side to side once a stride, and dips at each step.
pub fn bob(walk_phase: f32, walk_amount: f32) -> HandOffset {
    let swing = walk_phase.sin();
    HandOffset {
        translation: Vec3::new(BOB_SWAY * swing, -BOB_DIP * swing.abs(), 0.0) * walk_amount,
        rotation: Quat::IDENTITY,
    }
}

/// The hand at `t`, from 0 to 1, of a strike: thrown forward and to the left, it comes down across
/// the screen and back, quick at first.
pub fn strike(t: f32) -> HandOffset {
    let root = t.sqrt();
    let arc = (root * PI).sin();
    HandOffset {
        translation: Vec3::new(
            -0.45 * arc,
            0.2 * (root * TAU).sin(),
            -0.55 * (t * PI).sin(),
        ),
        rotation: Quat::from_rotation_y(0.4 * (t * t * PI).sin())
            * Quat::from_rotation_z(0.25 * arc)
            * Quat::from_rotation_x(-0.55 * arc),
    }
}

/// The hand at `t`, from 0 to 1, of a use: a short push forward and up, and back.
pub fn push(t: f32) -> HandOffset {
    let arc = (t * PI).sin();
    HandOffset {
        translation: Vec3::new(-0.15, 0.18, -0.6) * arc,
        rotation: Quat::from_rotation_x(0.35 * arc),
    }
}

/// The hand `lowered` of the way down out of sight, from 0 to 1.
pub fn lowering(lowered: f32) -> HandOffset {
    HandOffset {
        translation: Vec3::new(0.0, -1.5 * lowered, 0.0),
        rotation: Quat::from_rotation_x(-0.4 * lowered),
    }
}

/// Where the hand goes as a bow is drawn to `power` of the way: the bow is raised ahead of the eye,
/// and trembles once it is fully drawn.
pub fn draw_bow(power: f32, time: f32) -> HandOffset {
    let raised = (power * 4.0).min(1.0);
    let tremble = if power >= 1.0 {
        (time * 45.0).sin() * 0.008
    } else {
        0.0
    };
    HandOffset {
        translation: Vec3::new(-0.5, 0.45, 0.15) * raised + Vec3::Y * tremble,
        rotation: Quat::from_rotation_z(0.12 * raised),
    }
}

/// Where the hand goes as it holds the chain of the grapple worn whose hook caught: raised ahead
/// and up, whatever it holds tipped up the chain.
pub fn hold_the_chain() -> HandOffset {
    HandOffset {
        translation: Vec3::new(-0.35, 0.55, -0.25),
        rotation: Quat::from_rotation_x(0.45),
    }
}

/// Where the hand goes as the held blow of the duel charges, `progress` of the way: drawn back
/// toward the eye, up and out, the weapon reared to thrust or chop; once `charged` it trembles
/// at `elapsed` seconds, as a bow fully drawn.
pub fn charge_melee(progress: f32, charged: bool, elapsed: f32) -> HandOffset {
    // Quick at first: the coil shows as soon as the charge starts
    let left = 1.0 - progress.clamp(0.0, 1.0);
    let coiled = 1.0 - left * left;
    let tremble = if charged {
        (elapsed * 45.0).sin() * 0.012
    } else {
        0.0
    };
    HandOffset {
        translation: Vec3::new(0.25, 0.28, 0.5) * coiled + Vec3::Y * tremble,
        rotation: Quat::from_rotation_z(-0.35 * coiled) * Quat::from_rotation_x(0.55 * coiled),
    }
}

/// Where the hand goes as it raises the guard of its weapon: up and toward the middle of the
/// screen, the weapon turned across it.
pub fn guard_melee() -> HandOffset {
    HandOffset {
        translation: Vec3::new(-0.65, 0.1, 0.0),
        rotation: Quat::from_rotation_y(0.9) * Quat::from_rotation_x(0.25),
    }
}

/// The whole move of the hand: lowered, bobbing, striking (`swing`) and pushing as `motion`
/// and the walk say.
pub fn hand_offset(
    motion: &HandMotion,
    swing: Option<f32>,
    walk_phase: f32,
    walk_amount: f32,
) -> HandOffset {
    let mut offset = HandOffset::NONE
        .then(lowering(motion.lowered))
        .then(bob(walk_phase, walk_amount));
    if let Some(t) = swing {
        offset = offset.then(strike(t));
    }
    if let Some(t) = motion.using {
        offset = offset.then(push(t));
    }
    offset
}

/// How much smaller than the arm of the player the view model is drawn, and as much nearer to
/// the eye: it looks the same, and stays nearer than a wall.
pub const VIEW_MODEL_SCALE: f32 = 0.1;
/// Where the hand rests in the space of the camera, before it is shrunk: in the lower right,
/// the fist above the hotbar's height, as in Minecraft (lower, it held the item by the bottom
/// edge of the screen, #186).
pub const HAND_REST: Vec3 = Vec3::new(1.0, -0.8, -2.2);

/// The place of the view model's root, the hand, moved by `offset`.
pub fn view_model_transform(offset: HandOffset) -> Transform {
    Transform {
        translation: (HAND_REST + offset.translation) * VIEW_MODEL_SCALE,
        rotation: offset.rotation,
        scale: Vec3::splat(VIEW_MODEL_SCALE),
    }
}

/// The mirror of `transform` across the plane x = 0: the middle plane of the body for a part of
/// a model, the middle of the screen for the view model. A frame placed for the right hand,
/// mirrored, is the left hand's. Nothing is scaled by -1, which would turn the meshes inside
/// out: the turn is mirrored instead (its axis keeps its x and flips its y and z).
pub fn mirrored(transform: Transform) -> Transform {
    let Transform {
        translation,
        rotation,
        scale,
    } = transform;
    Transform {
        translation: Vec3::new(-translation.x, translation.y, translation.z),
        rotation: Quat::from_xyzw(rotation.x, -rotation.y, -rotation.z, rotation.w),
        scale,
    }
}

/// The mirror of an item drawn at `transform` in the right hand, for the left hand. An item is
/// drawn the same in either hand, unlike a part of the skin, so it is first turned half about
/// its vertical: its front and its back trade places, which a picture one pixel thick or a
/// cube centred on the origin does not show, and the handle of a tool is back in the fist.
pub fn mirrored_item(transform: Transform) -> Transform {
    let mirror = mirrored(transform);
    mirror.with_rotation(mirror.rotation * Quat::from_rotation_y(PI))
}

/// What the view model is stretched by, across the view, for a camera whose field of view is
/// `fov` radians to show it as it does at `FOV_DEGREES`.
pub fn frame_scale(fov: f32) -> Vec3 {
    let across = (fov / 2.0).tan() / (FOV_DEGREES.to_radians() / 2.0).tan();
    Vec3::new(across, across, 1.0)
}

/// Whether the stack in the hand went from `before` to `after` by a use: some of it gone, as a
/// potion thrown, or another item in its place. The uses the simulation counts
/// (`Player::hand_uses`) are seen by the hand they were made with; this one, of the selected
/// slot, is the right hand's.
fn is_used_up(before: Option<&ItemStack>, after: Option<&ItemStack>) -> bool {
    let Some(before) = before else {
        return false;
    };
    after.is_none_or(|after| after.item_id != before.item_id || after.nb < before.nb)
}

/// The size of a pixel of the skin on a player's model, in metres.
fn pixel() -> f32 {
    shared::players::PLAYER_HEIGHT / MODEL_PIXELS
}

/// The way the arm of the view model goes, from the hand to the shoulder: back toward the eye,
/// down and to the right, out of the corner of the screen.
const ARM_TO_SHOULDER: Vec3 = Vec3::new(0.5, -0.95, 0.55);

/// How much longer than the player's the arm of the view model is, so that its shoulder stays
/// out of the screen wherever a strike takes the hand.
const ARM_STRETCH: f32 = 1.8;

/// The arm of the right hand's view model, its hand at the root: the joint of the arm is at the
/// shoulder, and the end of the arm 10 pixels below it. The left hand's is its mirror.
pub fn arm_transform() -> Transform {
    let rotation = Quat::from_rotation_arc(Vec3::Y, ARM_TO_SHOULDER.normalize())
        * Quat::from_rotation_y(-FRAC_PI_4);
    let scale = Vec3::new(1.0, ARM_STRETCH, 1.0);
    let hand = Vec3::new(0.0, -10.0, 0.0) * pixel() * scale;
    Transform::from_translation(-(rotation * hand))
        .with_rotation(rotation)
        .with_scale(scale)
}

/// The point of a picture one block wide where the hand holds it: low on the handle, which the
/// pictures of the tools draw from their bottom left corner up to their head at the top right.
const HANDLE: Vec3 = Vec3::new(-0.3, -0.3, 0.0);

/// How wide the picture of an item held in the hand of a model is, in blocks: about as
/// Minecraft draws it, a sword longer than the arm. At 0.5 a tool was a stub in the fist.
const THIRD_PERSON_SIZE: f32 = 0.8;
/// How far above the forward direction of the hand of a model its tool points, in radians: with
/// the arm raised to hold it (`model::HOLD_RAISE`), about 30° above the level, as Minecraft's.
const THIRD_PERSON_TILT: f32 = FRAC_PI_6 - HOLD_RAISE;
/// How wide a block held in the hand of a model is, in blocks.
const THIRD_PERSON_BLOCK_SIZE: f32 = 0.3;
/// Where the middle of a block held in the hand of a model is, from the hand: in the fist,
/// ahead of the end of the arm.
const THIRD_PERSON_BLOCK_AT: Vec3 = Vec3::new(0.0, -0.06, -0.14);
/// How far a block held in the hand of a model is tipped toward the front, in radians, after
/// being turned a corner forward: a small tilted cube, as in Minecraft.
const THIRD_PERSON_BLOCK_TIP: f32 = 0.35;

/// How wide the picture of an item held in the view model is, in its metres.
const FIRST_PERSON_SIZE: f32 = 0.8;
/// Where the view model's hand holds a tool, from the end of the arm: a little back in the fist.
const FIRST_PERSON_GRIP: Vec3 = Vec3::new(0.02, -0.04, 0.02);
/// How far above the forward direction the tool in the view model points, in radians: its head
/// up and away from the eye.
const FIRST_PERSON_TILT: f32 = 0.7;
/// How far the tool in the view model is turned in toward the middle of the screen, in
/// radians: its head leans toward the crosshair, and its picture turns to the eye, seen from
/// its side rather than edge on.
const FIRST_PERSON_YAW: f32 = 0.55;
/// How wide a block held in the view model is.
const FIRST_PERSON_BLOCK_SIZE: f32 = 0.4;
/// Where the middle of a block held in the view model is, from the end of the arm: on the fist.
const FIRST_PERSON_BLOCK_AT: Vec3 = Vec3::new(-0.05, 0.12, -0.12);
/// How far a block held in the view model is tipped toward the eye, in radians, after being
/// turned a corner toward it (`FRAC_PI_4`): its top and two of its sides seen.
const FIRST_PERSON_BLOCK_TIP: f32 = 0.3;

/// The turn of a tool on its side, as a hand holds it: its picture upright in the plane of the
/// arm, its front outward (+X, to the right), and its blade (the diagonal from its handle to its
/// head) pointing forward (-Z), `tilt` radians up from the level; then turned `yaw` radians in
/// toward -X. A tool on its side seen from the outside of the right hand points its head
/// forward, as its picture draws it to the right.
fn on_its_side(tilt: f32, yaw: f32) -> Quat {
    // The angle of the picture's x axis from the forward direction, up: its blade is at 45°
    let phi = tilt - FRAC_PI_4;
    let x = Vec3::new(0.0, phi.sin(), -phi.cos());
    let y = Vec3::new(0.0, phi.cos(), phi.sin());
    Quat::from_rotation_y(yaw) * Quat::from_mat3(&Mat3::from_cols(x, y, Vec3::X))
}

/// The way the blade of a tool points in the right hand of a model, from its hand.
pub fn third_person_blade() -> Vec3 {
    Vec3::new(0.0, THIRD_PERSON_TILT.sin(), -THIRD_PERSON_TILT.cos())
}

/// A picture `size` wide turned by `rotation`, its handle (`HANDLE`) at `hand`.
fn held_by_the_handle(rotation: Quat, size: f32, hand: Vec3) -> Transform {
    Transform::from_translation(hand - rotation * (HANDLE * size))
        .with_rotation(rotation)
        .with_scale(Vec3::splat(size))
}

/// How an item is placed in the right hand when held by `grip`, from the hand, as `look` draws
/// it: a block as a small tilted cube, anything else as its picture on its side, held by its
/// handle (`HANDLE`).
fn right_grip(grip: Grip, item: ItemId, look: &ItemLook) -> Transform {
    if item == ItemId::Bow {
        // Held by the middle of its stave, which its picture has ahead, to the right
        let stave = Vec3::new(0.2, 0.0, 0.0);
        let (rotation, size) = match grip {
            // Upright, its string toward the eye, turned a little to be seen
            Grip::FirstPerson => (Quat::from_rotation_y(2.0), 1.0),
            // Its stave at the end of the arm, upright when the arm is raised ahead
            Grip::ThirdPerson => (
                Quat::from_mat3(&Mat3::from_cols(Vec3::NEG_Y, Vec3::NEG_Z, Vec3::X)),
                0.8,
            ),
        };
        return Transform::from_translation(-(rotation * (stave * size)))
            .with_rotation(rotation)
            .with_scale(Vec3::splat(size));
    }
    match (grip, look) {
        (Grip::FirstPerson, ItemLook::Cube(..)) => {
            Transform::from_translation(FIRST_PERSON_BLOCK_AT)
                .with_rotation(
                    Quat::from_rotation_x(FIRST_PERSON_BLOCK_TIP)
                        * Quat::from_rotation_y(FRAC_PI_4),
                )
                .with_scale(Vec3::splat(FIRST_PERSON_BLOCK_SIZE))
        }
        (Grip::FirstPerson, ItemLook::Sprite(..)) => sprite_grip(Grip::FirstPerson),
        (Grip::ThirdPerson, ItemLook::Cube(..)) => {
            Transform::from_translation(THIRD_PERSON_BLOCK_AT)
                .with_rotation(
                    Quat::from_rotation_x(-THIRD_PERSON_BLOCK_TIP)
                        * Quat::from_rotation_y(FRAC_PI_4),
                )
                .with_scale(Vec3::splat(THIRD_PERSON_BLOCK_SIZE))
        }
        // Pointing forward and up from the fist, as a tool is held, its picture seen whole by
        // the players beside it: one pixel thick, it shows its edge only from behind and ahead
        (Grip::ThirdPerson, ItemLook::Sprite(..)) => sprite_grip(Grip::ThirdPerson),
    }
}

/// How an item is placed in `hand` when held by `grip`, from the hand, as `look` draws it: the
/// left hand's is the mirror of the right one's (`mirrored_item`).
fn grip_transform(grip: Grip, item: ItemId, look: &ItemLook, hand: Hand) -> Transform {
    let right = right_grip(grip, item, look);
    match hand {
        Hand::Main => right,
        Hand::Off => mirrored_item(right),
    }
}

/// The local player holds the item of its selected hotbar slot, as its inventory predicts it.
pub fn track_the_local_held_item(
    inventory: Res<Inventory>,
    hotbar: Query<&Hotbar>,
    mut players: Query<&mut HeldItem, With<CurrentPlayerMarker>>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    let held = HeldItem(inventory.in_hand(hotbar.selected));
    for mut item in &mut players {
        item.set_if_neq(held);
    }
}

/// How far `player` draws the bow or loads the crossbow it holds in `held`, if it does
/// (`bow::draw_stage_of`).
fn draw_stage_of(player: &Player, held: Option<ItemId>) -> Option<u8> {
    shared::players::bow::draw_stage_of(held?, player.bow_draw_ms)
}

/// How far `player` draws what it holds in `held`, from 0 to 1.
fn power(player: &Player, held: Option<ItemId>) -> f32 {
    let full = held.and_then(full_draw_ms).unwrap_or(1000);
    power_of(player.bow_draw_ms, full)
}

/// Puts the item each player holds in the right hand of its model.
pub fn hold_items_in_hands(
    players: Query<(&Player, &HeldItem, &Children)>,
    children: Query<&Children>,
    mut holders: Query<&mut ItemHolder, Without<super::off_hand::OffHandHolder>>,
) {
    for (player, held, player_children) in &players {
        let wanted = (
            held.item(),
            draw_stage_of(player, held.item()),
            held.0.is_some_and(|held| held.enchanted),
        );
        for child in player_children {
            for descendant in children.iter_descendants(*child) {
                if let Ok(mut holder) = holders.get_mut(descendant) {
                    if holder.grip == Grip::ThirdPerson
                        && (holder.wanted, holder.draw, holder.enchanted) != wanted
                    {
                        (holder.wanted, holder.draw, holder.enchanted) = wanted;
                    }
                }
            }
        }
    }
}

/// Gives the player's camera its view model, once the local player, whose skin the arm is cut
/// from, is there.
pub fn spawn_view_model(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut unlit: ResMut<ViewModelMaterials>,
    existing: Query<(), With<ViewModel>>,
    camera: Query<Entity, With<CameraController>>,
    player: Query<&SkinMaterial, With<CurrentPlayerMarker>>,
) {
    if !existing.is_empty() {
        return;
    }
    let (Ok(camera), Ok(skin)) = (camera.single(), player.single()) else {
        return;
    };
    // Those of the session before, whose skin is gone
    unlit.0.clear();
    let skin = unlit.unlit(&skin.0, &mut materials);
    let layers = RenderLayers::layer(VIEW_MODEL_LAYER);
    let arm = view_model_arm(
        BodyPart::RightArm,
        arm_transform(),
        &mut meshes,
        &skin,
        &layers,
    );
    let frame = commands
        .spawn((
            ViewModelFrame,
            Transform::from_scale(frame_scale(FOV_DEGREES.to_radians())),
            Visibility::default(),
            layers.clone(),
        ))
        .id();
    commands.entity(camera).add_child(frame);
    commands.entity(frame).with_children(|frame| {
        frame
            .spawn((
                ViewModel,
                HandMotion::default(),
                view_model_transform(lowering(1.0)),
                Visibility::Hidden,
                layers.clone(),
            ))
            .with_children(|root| {
                root.spawn((ViewModelArm, arm));
                root.spawn((
                    ItemHolder::new(Grip::FirstPerson),
                    Transform::default(),
                    Visibility::default(),
                    layers.clone(),
                ));
            });
    });
}

/// The arm of a view model at `transform` from its hand, with the two layers of `part` of the
/// skin, drawn with `skin` on `layers`.
pub fn view_model_arm(
    part: BodyPart,
    transform: Transform,
    meshes: &mut Assets<Mesh>,
    skin: &Handle<StandardMaterial>,
    layers: &RenderLayers,
) -> impl Bundle {
    let (first, second) = part.skin_origins();
    let size = part.size();
    let centre = Transform::from_translation(Vec3::new(0.0, -4.0, 0.0) * pixel());
    let mut layer = |mesh: Mesh| {
        (
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(skin.clone()),
            centre,
            layers.clone(),
            NotShadowCaster,
            NotShadowReceiver,
        )
    };
    let inner = layer(box_mesh(first, size, 0.0, pixel()));
    let outer = layer(box_mesh(second, size, LAYER_INFLATE, pixel()));
    (
        transform,
        Visibility::default(),
        layers.clone(),
        children![inner, outer],
    )
}

/// Moves the view model: down and up to change the item, with the walk, the strike of the arm
/// and the push of a use of the right hand (`PlayerAnimation::used`): a block placed from the
/// off hand pushes the left one (`off_hand`). It is seen in first person only, while the player
/// lives.
#[allow(clippy::too_many_arguments)]
pub fn move_the_hand(
    time: Res<Time>,
    player: Query<(&Player, &PlayerAnimation, &HeldItem), With<CurrentPlayerMarker>>,
    (inventory, hotbar, needle, home, away): (
        Res<Inventory>,
        Query<&Hotbar>,
        Res<CompassNeedle>,
        Res<HomeNeedle>,
        Res<crate::camera::staging::CameraAway>,
    ),
    mut last_stack: Local<Option<(u32, Option<ItemStack>)>>,
    mouse: Res<ButtonInput<MouseButton>>,
    ui_mode: Res<UIMode>,
    view_mode: Res<ViewMode>,
    mut roots: Query<
        (&mut HandMotion, &mut Transform, &mut Visibility, &Children),
        With<ViewModel>,
    >,
    mut holders: Query<(&mut ItemHolder, &mut Transform), Without<ViewModel>>,
    viewfinder: Option<Res<crate::photo::Viewfinder>>,
    off_hand: Query<&super::off_hand::OffHandItem, With<CurrentPlayerMarker>>,
) {
    let mut used = false;
    if let Ok(hotbar) = hotbar.single() {
        let stack = inventory.inner.get(&hotbar.selected);
        if let Some((slot, before)) = &*last_stack {
            used |= *slot == hotbar.selected && is_used_up(before.as_ref(), stack);
        }
        *last_stack = Some((hotbar.selected, stack.cloned()));
    }
    let Ok((player, animation, held)) = player.single() else {
        return;
    };
    let alive = !player.is_dead();
    used &= alive && *ui_mode == UIMode::Closed && mouse.pressed(MouseButton::Right);
    used |= animation.used(Hand::Main);
    for (mut motion, mut transform, mut visibility, children) in &mut roots {
        // away from the eyes, the camera has no hand, nor in bed, nor behind a photo camera
        let raised = viewfinder
            .as_ref()
            .is_some_and(|viewfinder| viewfinder.raised());
        let shown = alive && player.sleeping.is_none() && !away.0 && !raised;
        visibility.set_if_neq(if shown && *view_mode == ViewMode::FirstPerson {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        motion.advance(held.item(), used, time.delta_secs());
        if let Some(held) = held.0.filter(|held| Some(held.item) == motion.shown) {
            motion.enchanted = held.enchanted;
        }
        let offset = hand_offset(
            &motion,
            animation.swing,
            animation.walk_phase,
            animation.walk_amount,
        );
        let draw = draw_stage_of(player, motion.shown);
        let offset = match draw {
            Some(_) => offset.then(draw_bow(power(player, motion.shown), time.elapsed_secs())),
            None => offset,
        };
        let fencing = &player.fencing;
        let offset = match player.combat {
            CombatStyle::Crossed if fencing.charging() && draw.is_none() => {
                offset.then(charge_melee(
                    fencing.charge_progress(),
                    fencing.charged(),
                    time.elapsed_secs(),
                ))
            }
            CombatStyle::Crossed if fencing.guard_ms > 0 => offset.then(guard_melee()),
            _ => offset,
        };
        // The grapple is worn, not held: the hand follows its chain whatever it holds
        let offset = if player.footwork.rope.is_some() {
            offset.then(hold_the_chain())
        } else {
            offset
        };
        // A shield in this hand comes up before the eye while it is raised
        let off = off_hand.single().ok().and_then(|held| held.item());
        let shielding = shield_hand(player, held.item(), off) == Some(Hand::Main)
            && motion.shown == Some(ItemId::Shield);
        motion.raise_shield(shielding, time.delta_secs());
        let offset = offset.then(raise_the_shield(motion.shield));
        let draw = match motion.shown {
            Some(ItemId::DepthsCompass) => Some(needle.0),
            Some(ItemId::Compass) => Some(home.0),
            _ => draw,
        };
        *transform = view_model_transform(offset);
        let shield = raised_shield_holder(*transform, motion.shield);
        let mut holders = holders.iter_many_mut(children);
        while let Some((mut holder, mut placed)) = holders.fetch_next() {
            let wanted = (motion.shown, draw, motion.enchanted);
            if (holder.wanted, holder.draw, holder.enchanted) != wanted {
                (holder.wanted, holder.draw, holder.enchanted) = wanted;
            }
            placed.set_if_neq(shield);
        }
    }
}

/// Keeps the view model the same on screen as the field of view of the camera changes.
pub fn stretch_the_view_model(
    camera: Query<&Projection, With<CameraController>>,
    mut frames: Query<&mut Transform, With<ViewModelFrame>>,
) {
    let Ok(Projection::Perspective(perspective)) = camera.single() else {
        return;
    };
    for mut transform in &mut frames {
        let scale = frame_scale(perspective.fov);
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}

/// The ambient light of a clear day, at which the hand has its full colour, and how bright it
/// stays in the dark.
const FULL_AMBIENT: f32 = 400.0;
const DARKEST: f32 = 0.35;

/// How bright the unlit hand is drawn under an ambient light of `brightness`. Stepped, so that
/// its materials change a few times at dusk rather than on every frame.
fn hand_brightness(brightness: f32) -> f32 {
    let light = (brightness / FULL_AMBIENT).clamp(0.0, 1.0);
    let light = DARKEST + (1.0 - DARKEST) * light;
    (light * 64.0).round() / 64.0
}

/// Dims the unlit materials of the view model with the light of the day.
pub fn light_the_view_model(
    ambient: Res<GlobalAmbientLight>,
    unlit: Res<ViewModelMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let light = hand_brightness(ambient.brightness);
    let color = Color::linear_rgb(light, light, light);
    for handle in unlit.0.values() {
        if materials
            .get(handle)
            .is_some_and(|material| material.base_color != color)
        {
            if let Some(mut material) = materials.get_mut(handle) {
                material.base_color = color;
            }
        }
    }
}

/// Draws in each `ItemHolder` the item it wants, on its layers, once the atlases the looks of
/// the items are made from are there.
#[allow(clippy::too_many_arguments)]
pub fn draw_held_items(
    mut commands: Commands,
    holders: Query<(
        Entity,
        &ItemHolder,
        Has<super::off_hand::OffHandHolder>,
        Option<&RenderLayers>,
        Option<&Children>,
    )>,
    drawn: Query<&HeldItemMesh>,
    mut looks: ResMut<ItemLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard_materials: ResMut<Assets<StandardMaterial>>,
    mut unlit: ResMut<ViewModelMaterials>,
    mut glints: ResMut<Glints>,
    materials: Res<MaterialResource>,
    images: Res<Assets<Image>>,
) {
    for (entity, holder, left, layers, children) in &holders {
        let shown = children
            .into_iter()
            .flatten()
            .find_map(|child| drawn.get(*child).ok())
            .map(|mesh| (mesh.0, mesh.1, mesh.2));
        let wanted = holder
            .wanted
            .map(|item| (item, holder.draw, holder.enchanted));
        if shown == wanted {
            continue;
        }
        for child in children.into_iter().flatten() {
            if drawn.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        // A look that is not there yet is tried again on the next frame
        let Some((shown, look)) = wanted.and_then(|shown| {
            let look = looks.get_drawn((shown.0, shown.1), &materials, &mut meshes, &images)?;
            Some((shown, look))
        }) else {
            continue;
        };
        let layers = layers.cloned().unwrap_or_default();
        let hand = if left { Hand::Off } else { Hand::Main };
        let transform = grip_transform(holder.grip, shown.0, &look, hand);
        let glint = shown
            .2
            .then(|| glints.of(&look, layers.clone(), &mut standard_materials))
            .flatten();
        let mut mesh = match look {
            ItemLook::Cube(mesh, material) => {
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform, layers))
            }
            ItemLook::Sprite(mesh, material) => {
                let material = match holder.grip {
                    Grip::FirstPerson => unlit.unlit(&material, &mut standard_materials),
                    Grip::ThirdPerson => material,
                };
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform, layers))
            }
        };
        mesh.insert((
            HeldItemMesh(shown.0, shown.1, shown.2),
            Name::new("Held item"),
        ));
        if let Some(glint) = glint {
            mesh.with_child(glint);
        }
        if holder.grip == Grip::FirstPerson {
            mesh.insert((NotShadowCaster, NotShadowReceiver));
        }
        let mesh = mesh.id();
        commands.entity(entity).add_child(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    const FRAME: f32 = 1.0 / 60.0;

    fn run(motion: &mut HandMotion, held: Option<ItemId>, seconds: f32) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            motion.advance(held, false, FRAME);
        }
    }

    /// The front of the picture of an item at `transform` (+Z of its picture), as it is drawn.
    fn picture_front(transform: &Transform) -> Vec3 {
        transform.rotation * Vec3::Z
    }

    #[test]
    fn a_raised_shield_faces_the_eye_before_the_middle_of_the_screen_and_goes_down_again() {
        let mut motion = HandMotion::default();
        // where the shield is drawn in the frame of the view, its front, and its middle
        let drawn = |motion: &HandMotion| {
            let root = view_model_transform(raise_the_shield(motion.shield));
            let holder = raised_shield_holder(root, motion.shield);
            let item = Transform::from_matrix(
                (root.compute_affine()
                    * holder.compute_affine()
                    * sprite_grip(Grip::FirstPerson).compute_affine())
                .into(),
            );
            (picture_front(&item), item.translation, item.scale.x)
        };
        let (rest_front, rest_at, rest_size) = drawn(&motion);
        assert!(
            rest_front.z < 0.5,
            "at rest, seen from its side: {rest_front}"
        );
        for _ in 0..60 {
            motion.raise_shield(true, FRAME);
        }
        assert_eq!(motion.shield, 1.0, "up within a second");
        let (front, at, size) = drawn(&motion);
        assert!(front.z > 0.9, "its face to the eye: {front}");
        assert!(
            at.x.abs() < rest_at.x.abs(),
            "nearer the middle: {at} {rest_at}"
        );
        assert!(at.y > rest_at.y, "higher: {at} {rest_at}");
        assert!(at.z < 0.0, "ahead of the eye");
        assert!(size >= rest_size, "as big or bigger");
        let mut frames = 0;
        while motion.shield > 0.0 {
            motion.raise_shield(false, FRAME);
            frames += 1;
        }
        assert!(frames < 60, "down within a second");
        assert_eq!(
            raised_shield_holder(Transform::IDENTITY, 0.0),
            Transform::IDENTITY
        );
    }

    #[test]
    fn the_shield_raised_is_the_one_in_the_hand_and_none_while_down_or_dead() {
        let mut player = Player::new(1, "p".into(), Vec3::ZERO, Transform::default());
        let shield = Some(ItemId::Shield);
        let sword = Some(ItemId::IronSword);
        assert_eq!(shield_hand(&player, shield, None), None, "down");
        player.shield_ms = 10;
        assert_eq!(shield_hand(&player, shield, None), Some(Hand::Main));
        assert_eq!(shield_hand(&player, sword, shield), Some(Hand::Off));
        assert_eq!(shield_hand(&player, sword, None), None);
        player.health = 0;
        assert_eq!(shield_hand(&player, shield, None), None, "dead");
    }

    fn close(a: HandOffset, b: HandOffset) -> bool {
        (a.translation - b.translation).length() < 1e-4
            && a.rotation.angle_between(b.rotation) < 1e-3
    }

    #[test]
    fn standing_still_the_hand_does_not_bob_and_walking_it_dips_at_each_step() {
        for phase in [0.0, 1.0, 2.5, 4.0] {
            assert_eq!(bob(phase, 0.0), HandOffset::NONE);
        }
        let mut lowest: f32 = 0.0;
        for step in 0..=64 {
            let offset = bob(step as f32 / 64.0 * TAU, 1.0).translation;
            assert!(
                offset.y <= 0.0,
                "the hand never rises above its rest: {offset}"
            );
            lowest = lowest.min(offset.y);
        }
        assert!((lowest + BOB_DIP).abs() < 1e-3, "{lowest}");
        // Back up between the steps, at either end of the stride, and to either side midway
        assert!(bob(0.0, 1.0).translation.length() < 1e-6);
        assert!(bob(PI, 1.0).translation.length() < 1e-6);
        assert!(bob(FRAC_PI_2, 1.0).translation.x > 0.0);
        assert!(bob(3.0 * FRAC_PI_2, 1.0).translation.x < 0.0);
    }

    #[test]
    fn a_strike_goes_forward_and_comes_back_to_rest() {
        assert!(close(strike(0.0), HandOffset::NONE));
        assert!(close(strike(1.0), HandOffset::NONE));
        let middle = strike(0.5);
        assert!(middle.translation.z < -0.5, "forward: {middle:?}");
        assert!(middle.translation.x < 0.0, "across the screen: {middle:?}");
        assert!(middle.rotation.angle_between(Quat::IDENTITY) > 0.5);
        // Quick at first: a quarter of the way in, the hand is already well across
        assert!(strike(0.25).translation.x < -0.35);
    }

    #[test]
    fn a_use_pushes_the_hand_forward_and_back() {
        assert!(close(push(0.0), HandOffset::NONE));
        assert!(close(push(1.0), HandOffset::NONE));
        assert!(push(0.5).translation.z < -0.5);
        assert!(push(0.25).translation.z > push(0.5).translation.z);
    }

    #[test]
    fn a_new_item_lowers_the_hand_which_takes_it_at_the_bottom_and_comes_back_up() {
        let mut motion = HandMotion::default();
        run(&mut motion, None, 0.5);
        assert_eq!(motion, HandMotion::default(), "an empty hand stays up");

        let pickaxe = Some(ItemId::WoodenPickaxe);
        run(&mut motion, pickaxe, EQUIP_SECONDS / 2.0);
        assert!(motion.lowered > 0.3 && motion.lowered < 0.7, "{motion:?}");
        assert_eq!(motion.shown, None, "the old item until the hand is down");
        run(&mut motion, pickaxe, EQUIP_SECONDS / 2.0 + FRAME);
        assert_eq!(motion.shown, pickaxe);
        run(&mut motion, pickaxe, EQUIP_SECONDS + FRAME);
        assert_eq!(motion.lowered, 0.0, "up again with it");

        // Changing back halfway down only goes down and up again
        run(&mut motion, Some(ItemId::Dirt), EQUIP_SECONDS / 2.0);
        run(&mut motion, pickaxe, EQUIP_SECONDS);
        assert_eq!(motion.shown, pickaxe);
        assert_eq!(motion.lowered, 0.0);
        // Lowered, the hand is out of sight
        assert!(
            (HAND_REST + lowering(1.0).translation).y < -2.0,
            "{:?}",
            lowering(1.0)
        );
    }

    #[test]
    fn a_use_runs_to_its_end_and_another_starts_it_again() {
        let mut motion = HandMotion::default();
        motion.advance(None, true, FRAME);
        assert_eq!(motion.using, Some(0.0));
        run(&mut motion, None, USE_SECONDS / 2.0);
        let halfway = motion.using.unwrap();
        assert!((halfway - 0.5).abs() < 0.05, "{halfway}");
        motion.advance(None, true, FRAME);
        assert_eq!(motion.using, Some(0.0), "a new use starts over");
        run(&mut motion, None, USE_SECONDS + FRAME);
        assert_eq!(motion.using, None);
    }

    #[test]
    fn using_up_some_of_the_stack_in_the_hand_is_a_use_and_picking_up_is_not() {
        let stack = |item_id: ItemId, nb| ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        };
        let (one, two) = (stack(ItemId::Dirt, 1), stack(ItemId::Dirt, 2));
        assert!(is_used_up(Some(&two), Some(&one)));
        assert!(is_used_up(Some(&one), None));
        assert!(is_used_up(Some(&one), Some(&stack(ItemId::Stick, 1))));
        assert!(!is_used_up(Some(&one), Some(&two)), "picked up");
        assert!(!is_used_up(None, Some(&one)), "picked up");
    }

    #[test]
    fn the_hand_keeps_its_place_on_screen_whatever_the_field_of_view() {
        let on_screen = |fov: f32| {
            let point = frame_scale(fov) * (HAND_REST * VIEW_MODEL_SCALE);
            point.xy() / (-point.z * (fov / 2.0).tan())
        };
        let usual = on_screen(FOV_DEGREES.to_radians());
        assert_eq!(frame_scale(FOV_DEGREES.to_radians()), Vec3::ONE);
        for fov in [0.25, 0.5, 1.15, 110.0 / 60.0 * 1.1] {
            let there = on_screen(FOV_DEGREES.to_radians() * fov);
            assert!((there - usual).length() < 1e-5, "{there} {usual}");
        }
    }

    #[test]
    fn the_hand_dims_in_the_dark_and_never_goes_black() {
        assert_eq!(hand_brightness(FULL_AMBIENT), 1.0);
        assert_eq!(hand_brightness(10.0 * FULL_AMBIENT), 1.0);
        let night = hand_brightness(60.0);
        assert!(night > 0.3 && night < 0.6, "{night}");
    }

    #[test]
    fn the_moves_of_the_hand_add_up() {
        let motion = HandMotion {
            lowered: 0.5,
            using: Some(0.5),
            ..default()
        };
        let offset = hand_offset(&motion, Some(0.5), FRAC_PI_2, 1.0);
        let expected = lowering(0.5).translation
            + bob(FRAC_PI_2, 1.0).translation
            + strike(0.5).translation
            + push(0.5).translation;
        assert!((offset.translation - expected).length() < 1e-6);
        assert_eq!(
            hand_offset(&HandMotion::default(), None, 0.0, 0.0),
            HandOffset::NONE
        );
    }

    #[test]
    fn a_held_blow_coils_the_hand_back_up_and_out_and_trembles_once_charged() {
        assert!(close(charge_melee(0.0, false, 1.0), HandOffset::NONE));
        let half = charge_melee(0.5, false, 1.0);
        let full = charge_melee(1.0, false, 1.0);
        for (from, to) in [(HandOffset::NONE, half), (half, full)] {
            let moved = to.translation - from.translation;
            assert!(moved.x > 0.0 && moved.y > 0.0 && moved.z > 0.0, "{moved}");
        }
        // Well on its way at half the charge, and the head of the weapon reared up
        assert!(half.translation.z > 0.7 * full.translation.z);
        assert!((full.rotation * Vec3::NEG_Z).y > 0.4);
        // Still until charged, then trembling
        assert_eq!(full, charge_melee(1.0, false, 2.0));
        assert_ne!(
            charge_melee(1.0, true, 1.0).translation,
            charge_melee(1.0, true, 1.07).translation
        );
        assert!((charge_melee(1.0, true, 1.0).translation - full.translation).length() < 0.02);
    }

    #[test]
    fn a_guard_brings_the_weapon_up_and_across_the_screen() {
        let guard = guard_melee();
        assert!(guard.translation.x < -0.5 && guard.translation.y > 0.0);
        // The blade, which points ahead of the fist, turns across to the left
        let sprite = ItemLook::Sprite(Handle::default(), Handle::default());
        let held = grip_transform(Grip::FirstPerson, ItemId::IronSword, &sprite, Hand::Main);
        let blade = held.rotation * Vec3::new(1.0, 1.0, 0.0).normalize();
        let guarded = guard.rotation * blade;
        assert!(guarded.x < -0.6 && guarded.y > 0.4, "{guarded}");
    }

    /// The moves of the held blow and of the guard, as far as they take the hand.
    fn fencing_moves() -> [HandOffset; 3] {
        [
            charge_melee(0.5, false, 0.0),
            // At the top of its tremble
            charge_melee(1.0, true, FRAC_PI_2 / 45.0),
            guard_melee(),
        ]
    }

    #[test]
    fn the_view_model_stays_nearer_to_the_eye_than_a_wall_can_be() {
        // A wall is at least half the width of a player from its eye
        let wall = shared::players::PLAYER_WIDTH / 2.0;
        // The hand, and the shoulder end of the arm, wherever the moves take them
        let arm = arm_transform();
        let shoulder = arm.transform_point(Vec3::new(0.0, 2.0, 0.0) * pixel());
        for t in [0.0, 0.25, 0.5, 0.75] {
            let moves = [strike(t), push(t), bob(t * TAU, 1.0)];
            for offset in moves.into_iter().chain(fencing_moves()) {
                let root = view_model_transform(offset);
                for point in [Vec3::ZERO, shoulder, Vec3::new(-0.4, 0.5, -0.3)] {
                    let seen = root.transform_point(point);
                    assert!(seen.length() < wall, "{t} {offset:?}: {seen}");
                }
            }
        }
    }

    #[test]
    fn the_shoulder_never_comes_on_screen() {
        let tan = (FOV_DEGREES.to_radians() / 2.0).tan();
        let arm = arm_transform();
        for step in 0..=40 {
            let t = step as f32 / 40.0;
            let moves = [strike(t), push(t), bob(t * TAU, 1.0)];
            // The poses of the duel are held while walking too
            let fencing = fencing_moves().map(|pose| bob(t * TAU, 1.0).then(pose));
            for offset in moves.into_iter().chain(fencing) {
                let root = view_model_transform(offset);
                for (x, z) in [(-2.0, -2.0), (-2.0, 2.0), (2.0, -2.0), (2.0, 2.0)] {
                    let corner = arm.transform_point(Vec3::new(x, 2.0, z) * pixel());
                    let seen = root.transform_point(corner);
                    // Below the screen, or to the right of it, 16 wide by 9 high
                    let below = seen.y < tan * seen.z;
                    let right = seen.x > -tan * seen.z * 16.0 / 9.0;
                    assert!(below || right, "{t} {offset:?}: {seen}");
                }
            }
        }
    }

    #[test]
    fn no_portal_camera_draws_the_view_model() {
        use crate::portal::{camera_layers, OwnView};
        let view_model = RenderLayers::layer(VIEW_MODEL_LAYER);
        for own in [OwnView::Deeper(1), OwnView::Colour, OwnView::Hidden] {
            for slot in 0..4 {
                assert!(!camera_layers(slot, own, 0..4).intersects(&view_model));
            }
        }
    }

    /// The mirror of a point across the plane x = 0.
    fn mirror(point: Vec3) -> Vec3 {
        Vec3::new(-point.x, point.y, point.z)
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn a_tool_is_held_by_its_handle_on_its_side_pointing_forward_and_up() {
        let sprite = ItemLook::Sprite(Handle::default(), Handle::default());
        let head = Vec3::new(0.4, 0.4, 0.0);
        for (grip, hand) in [
            (Grip::FirstPerson, FIRST_PERSON_GRIP),
            (Grip::ThirdPerson, Vec3::ZERO),
        ] {
            let transform = grip_transform(grip, ItemId::Stick, &sprite, Hand::Main);
            let handle = transform.transform_point(HANDLE);
            assert!(near(handle, hand), "{grip:?}: the handle at {handle}");
            // The head ahead of the fist and above it
            let to_head = transform.transform_point(head) - handle;
            assert!(to_head.z < -0.1 && to_head.y > 0.1, "{grip:?}: {to_head}");
        }
        // On the model, the picture stands upright in the plane of the arm, its face outward:
        // seen whole from beside the player (#186)
        let third = grip_transform(Grip::ThirdPerson, ItemId::Stick, &sprite, Hand::Main);
        let facing = third.rotation * Vec3::Z;
        assert!(near(facing, Vec3::X), "{facing}");
        let blade = third.rotation * Vec3::new(1.0, 1.0, 0.0).normalize();
        let raised = blade.y.atan2(-blade.z);
        assert!((raised - THIRD_PERSON_TILT).abs() < 1e-4, "{raised}");
        // In the view model, the head leans in toward the crosshair, and the picture turns
        // toward the eye rather than its edge
        let first = grip_transform(Grip::FirstPerson, ItemId::Stick, &sprite, Hand::Main);
        let to_head = first.transform_point(head) - first.transform_point(HANDLE);
        assert!(to_head.x < 0.0, "{to_head}");
        let to_eye = -(HAND_REST + FIRST_PERSON_GRIP).normalize();
        let seen = (first.rotation * Vec3::Z).dot(to_eye).abs();
        assert!(seen > 0.4, "the picture seen edge on: {seen}");
    }

    #[test]
    fn a_block_is_held_as_a_small_tilted_cube() {
        let cube = ItemLook::Cube(Handle::default(), Handle::default());
        for grip in [Grip::FirstPerson, Grip::ThirdPerson] {
            let transform = grip_transform(grip, ItemId::Dirt, &cube, Hand::Main);
            assert!(transform.scale.x < 0.5, "{grip:?}: {transform:?}");
            // A corner forward, and its top tipped: no face square to the eye or level
            let top = transform.rotation * Vec3::Y;
            let side = transform.rotation * Vec3::X;
            assert!(top.y < 0.99 && top.y > 0.8, "{grip:?}: {top}");
            assert!(side.x.abs() < 0.9, "{grip:?}: {side}");
        }
    }

    #[test]
    fn the_left_hand_holds_its_item_as_the_mirror_of_the_right_hand() {
        let sprite = ItemLook::Sprite(Handle::default(), Handle::default());
        let cube = ItemLook::Cube(Handle::default(), Handle::default());
        let points = [
            HANDLE,
            Vec3::new(0.4, 0.4, 0.0),
            Vec3::new(0.5, -0.5, 0.03),
            Vec3::new(-0.5, 0.5, -0.5),
            Vec3::ONE * 0.5,
        ];
        for grip in [Grip::FirstPerson, Grip::ThirdPerson] {
            for (item, look) in [
                (ItemId::Stick, &sprite),
                (ItemId::Dirt, &cube),
                (ItemId::Bow, &sprite),
            ] {
                let right = grip_transform(grip, item, look, Hand::Main);
                let left = grip_transform(grip, item, look, Hand::Off);
                assert_eq!(left.scale, right.scale, "never scaled by -1");
                for point in points {
                    // Its front and back traded places: a picture, centred on its middle plane,
                    // or a cube shows the same
                    let back = Vec3::new(point.x, point.y, -point.z);
                    let mirrored = mirror(right.transform_point(back));
                    let held = left.transform_point(point);
                    assert!(near(mirrored, held), "{grip:?} {item:?} {point}: {held}");
                }
            }
        }
        // The handle of a tool in the left fist, as in the right one
        for (grip, hand) in [
            (Grip::FirstPerson, FIRST_PERSON_GRIP),
            (Grip::ThirdPerson, Vec3::ZERO),
        ] {
            let left = grip_transform(grip, ItemId::Stick, &sprite, Hand::Off);
            assert!(near(left.transform_point(HANDLE), mirror(hand)), "{grip:?}");
        }
    }

    #[test]
    fn a_frame_mirrored_places_everything_at_the_mirror_of_where_it_placed_it() {
        let frames = [
            view_model_transform(strike(0.3)),
            arm_transform(),
            Transform::from_xyz(0.3, -0.2, 0.7).with_rotation(Quat::from_euler(
                EulerRot::YXZ,
                0.4,
                -1.1,
                0.25,
            )),
        ];
        for frame in frames {
            assert_eq!(mirrored(mirrored(frame)), frame);
            for point in [
                Vec3::X,
                Vec3::new(0.2, -0.7, 0.4),
                Vec3::new(-1.0, 0.5, -2.0),
            ] {
                let there = mirrored(frame).transform_point(mirror(point));
                assert!(
                    near(there, mirror(frame.transform_point(point))),
                    "{frame:?}"
                );
            }
        }
    }
}
