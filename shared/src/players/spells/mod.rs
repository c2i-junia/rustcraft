//! The spells of the wizards: a staff in hand, a player traces a glyph in the air
//! (`glyphs`) and the spell of that glyph goes where the glyph was traced. Its size picks the
//! power: a glyph traced across most of the view casts the **grand** spell, dearer and far
//! stronger (the firebolt becomes a meteor). Its precision makes it a little stronger. A click
//! of the left button casts a **spark**, a small bolt that needs no glyph.
//!
//! The ether pays for every spell: a pool of `MAX_ETHER` which comes back by itself a moment
//! after the last cast. A glyph must be known to be cast: every staff knows the novice glyphs
//! (`NOVICE`), the others are learned from the tablets the guardians keep (`Glyph::tablet`), the
//! storm under a thunderstorm. In creative every glyph is known and ether costs nothing.
//!
//! What a cast does to the caster (its ether, a shadow step, an updraft at its feet) is part of
//! the movement, simulated by the client and the server alike from the cast carried by the
//! input (`PlayerFrameInput::cast`). What it does to the world is the server's
//! (`server::spells`), which tells the clients what to show.

pub mod glyphs;

use bevy::math::{IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

pub use glyphs::{Glyph, GlyphSet, Reading};

use super::{
    ether::blink_along, movement::MAX_FRAME_DELTA_MS, turned::Turned,
    Player,
};
use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    world::{raycast::raycast_colliding, ChunkMap, EtherColumn, ItemId},
    MAX_INVENTORY_SLOTS,
};

/// The most ether a wizard holds.
pub const MAX_ETHER: f32 = 100.0;
/// How much ether comes back a second, once `ETHER_REST_MS` have passed since the last cast.
pub const ETHER_REGEN: f32 = 9.0;
/// How long the ether waits after a cast before it comes back, in ms.
pub const ETHER_REST_MS: u32 = 1200;
/// How long a cast of a glyph rests the staff before the next, in ms.
pub const GLYPH_COOLDOWN_MS: u32 = 350;
/// How long a spark rests the staff, in ms: a held button casts one each time.
pub const SPARK_COOLDOWN_MS: u32 = 260;
/// How much more a recast of the last glyph (`SpellCast::recast`) costs.
pub const RECAST_SURCHARGE: f32 = 1.25;
/// How far a spell may be traced, in blocks, from the eyes: its glyph is cast at the first
/// block (or water) its ray meets within this, or at this distance in the air.
pub const REACH: f32 = 72.0;
pub const GRAND_REACH: f32 = 110.0;
/// How far a shadow step goes at most, in blocks.
pub const BLINK_REACH: f32 = 18.0;
pub const GRAND_BLINK_REACH: f32 = 34.0;
/// An updraft traced within this many blocks of the caster's feet, across, rises under them.
pub const SELF_LIFT_REACH: f32 = 3.5;
/// How long an updraft lasts, and how high it carries, normal and grand.
pub const LIFT_MS: (u32, u32) = (3200, 5200);
pub const LIFT_HEIGHT: (f32, f32) = (8.0, 18.0);
/// The novice glyphs, which every staff knows.
pub const NOVICE: GlyphSet = GlyphSet(Glyph::Fire.bit() | Glyph::Gust.bit());

/// What a player casts in an input: the spark of a click, or a glyph it traced.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Spell {
    Spark,
    Glyph(Glyph),
}

impl Spell {
    /// The ether the spell costs, normal or grand.
    pub fn cost(self, grand: bool) -> f32 {
        let (normal, large) = match self {
            Self::Spark => (3.0, 3.0),
            Self::Glyph(Glyph::Fire) => (14.0, 48.0),
            Self::Glyph(Glyph::Wall) => (14.0, 38.0),
            Self::Glyph(Glyph::Frost) => (14.0, 40.0),
            Self::Glyph(Glyph::Storm) => (18.0, 58.0),
            Self::Glyph(Glyph::Blink) => (10.0, 24.0),
            Self::Glyph(Glyph::Bloom) => (12.0, 40.0),
            Self::Glyph(Glyph::Lift) => (10.0, 28.0),
            Self::Glyph(Glyph::Gust) => (8.0, 26.0),
        };
        if grand {
            large
        } else {
            normal
        }
    }
}

/// A cast carried by an input (`PlayerFrameInput::cast`): the spell, whether its glyph was
/// traced large, how precisely (0 to 1), and the direction from the eyes toward where it was
/// traced.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct SpellCast {
    pub spell: Spell,
    pub grand: bool,
    pub precision: f32,
    pub aim: Vec3,
    /// Whether it casts the last glyph again by its key, untraced: it costs `RECAST_SURCHARGE`
    /// more.
    pub recast: bool,
}

/// The wizardry of a player: its ether, the glyphs it knows, and the rests of its staff. Part
/// of the `MovementState`, so that the client predicts its casts; saved with the player.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct Spellbook {
    pub ether: f32,
    /// The glyphs learned, beside the novice ones every staff knows.
    pub known: GlyphSet,
    /// Left of the rest of the staff after a glyph, and after a spark, in ms of input.
    pub cooldown_ms: u32,
    pub spark_ms: u32,
    /// Left before the ether comes back, in ms of input.
    pub rest_ms: u32,
    /// Whether the player traces a glyph, its staff raised: the others see it.
    pub tracing: bool,
    /// How long the player has stood in a thunderstorm tracing, toward learning the storm, in ms.
    pub storm_ms: u32,
    /// Whether the right button was down in the last input, for a tablet to be read once.
    pub right_held: bool,
}

impl Default for Spellbook {
    fn default() -> Self {
        Self {
            ether: MAX_ETHER,
            known: GlyphSet::default(),
            cooldown_ms: 0,
            spark_ms: 0,
            rest_ms: 0,
            tracing: false,
            storm_ms: 0,
            right_held: false,
        }
    }
}

impl Spellbook {
    /// Whether `glyph` may be cast: learned, a novice glyph, or in creative.
    pub fn knows(&self, glyph: Glyph, creative: bool) -> bool {
        creative || NOVICE.contains(glyph) || self.known.contains(glyph)
    }

    /// Every glyph that may be cast.
    pub fn all_known(&self, creative: bool) -> GlyphSet {
        if creative {
            GlyphSet::ALL
        } else {
            GlyphSet(NOVICE.0 | self.known.0)
        }
    }
}

/// The staffs, which cast.
pub fn is_staff(item: ItemId) -> bool {
    item == ItemId::WizardStaff || item == ItemId::EmberSceptre
}

impl Glyph {
    /// The tablet that teaches the glyph: none for a novice glyph, which every staff knows.
    pub fn tablet(self) -> Option<ItemId> {
        match self {
            Self::Fire | Self::Gust => None,
            Self::Wall => Some(ItemId::WallTablet),
            Self::Frost => Some(ItemId::FrostTablet),
            Self::Storm => Some(ItemId::StormTablet),
            Self::Blink => Some(ItemId::BlinkTablet),
            Self::Bloom => Some(ItemId::BloomTablet),
            Self::Lift => Some(ItemId::LiftTablet),
        }
    }

    /// The glyph a tablet teaches, if `item` is one.
    pub fn of_tablet(item: ItemId) -> Option<Self> {
        Self::ALL.into_iter().find(|glyph| glyph.tablet() == Some(item))
    }
}

/// How strong a spell is from the precision of its glyph: 0.85 for a sloppy one, 1.15 for a
/// perfect one.
pub fn power_of(precision: f32) -> f32 {
    0.85 + 0.3 * precision.clamp(0.0, 1.0)
}

/// A spell a player cast, for the server to make it happen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Casting {
    pub caster: crate::messages::PlayerId,
    pub spell: Spell,
    pub grand: bool,
    pub power: f32,
    /// Where the spell leaves from (the eyes), and the direction it was traced in.
    pub from: Vec3,
    pub aim: Vec3,
    /// Where the spell goes: the point its ray met, and the block there, if any.
    pub target: Vec3,
    pub block: Option<IVec3>,
    /// The updraft raised, for the server to raise it and the client to raise it at once.
    pub raised: Option<EtherColumn>,
    /// Where a shadow step went from and to.
    pub stepped: Option<(Vec3, Vec3)>,
}

/// What the spells did in an input: the cast, and the glyph learned from a tablet read.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpellOutcome {
    pub cast: Option<Casting>,
    pub learned: Option<Glyph>,
}

/// Where a spell traced from `from` along `aim` goes: the first block a player cannot walk
/// through, or the surface of a liquid, within `reach`, or the point at `reach` in the air.
/// The point is pulled back a little toward `from`, out of the block.
pub fn target(world: &ChunkMap, from: Vec3, aim: Vec3, reach: f32) -> (Vec3, Option<IVec3>) {
    let aim = aim.normalize_or_zero();
    if aim == Vec3::ZERO {
        return (from, None);
    }
    let hit = raycast_colliding(world, from, aim, reach);
    let solid = hit.map_or(reach, |(_, point)| point.distance(from));
    // a liquid's surface stops it before a block under it: the frost freezes the lake
    let mut t = 0.0;
    while t < solid {
        let point = from + aim * t;
        let cell = point.floor().as_ivec3();
        if world
            .get_block(cell)
            .is_some_and(|block| crate::world::liquid::Liquid::of(block.id).is_some())
        {
            return (point - aim * 0.05, Some(cell));
        }
        t += 0.25;
    }
    match hit {
        Some((cell, point)) => (point - aim * 0.05, Some(cell)),
        None => (from + aim * reach, None),
    }
}

/// Counts the rests of the staff and the ether down by `delta_ms`, and lets the ether come
/// back.
fn count_down(book: &mut Spellbook, delta_ms: u32) {
    book.cooldown_ms = book.cooldown_ms.saturating_sub(delta_ms);
    book.spark_ms = book.spark_ms.saturating_sub(delta_ms);
    if book.rest_ms > 0 {
        book.rest_ms = book.rest_ms.saturating_sub(delta_ms);
    } else {
        book.ether = (book.ether + ETHER_REGEN * delta_ms as f32 / 1000.0).min(MAX_ETHER);
    }
}

/// The item in the hand of `player` for the input `action`.
fn in_hand(player: &Player, action: &PlayerFrameInput) -> Option<ItemId> {
    if action.hotbar_slot >= MAX_INVENTORY_SLOTS {
        return None;
    }
    Some(player.inventory.inner.get(&action.hotbar_slot)?.item_id)
}

/// Simulates the wizardry of `player` for its input `action`: the ether coming back, the trace
/// raised, a tablet read, and the cast the input carries, if the staff is in hand, the glyph
/// known, the staff rested and the ether enough. A shadow step moves the player at once; the
/// rest of a spell is the server's, from the `Casting` returned.
pub fn simulate_spells(
    player: &mut Player,
    world: &ChunkMap,
    action: &PlayerFrameInput,
) -> SpellOutcome {
    let delta_ms = action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32;
    count_down(&mut player.spellbook, delta_ms);
    let held = in_hand(player, action);
    let staff = held.is_some_and(is_staff);
    player.spellbook.tracing = staff && action.is_pressed(NetworkAction::Trace) && !player.is_dead();
    let mut outcome = SpellOutcome::default();
    // A tablet is read by a right click: its glyph is learned and the tablet crumbles
    let right = action.is_pressed(NetworkAction::RightClick);
    let pressed = right && !player.spellbook.right_held;
    player.spellbook.right_held = right;
    if pressed && !player.is_dead() {
        if let Some(glyph) = held.and_then(Glyph::of_tablet) {
            if player.spellbook.known.insert(glyph) {
                player.inventory.remove_item_from_stack(action.hotbar_slot, 1);
                outcome.learned = Some(glyph);
            }
        }
    }
    let Some(cast) = action.cast else {
        return outcome;
    };
    if !staff || player.is_dead() || !cast.aim.is_finite() || cast.aim == Vec3::ZERO {
        return outcome;
    }
    let creative = player.game_mode.is_creative();
    let grand = cast.grand && !matches!(cast.spell, Spell::Spark);
    if let Spell::Glyph(glyph) = cast.spell {
        if !player.spellbook.knows(glyph, creative) || player.spellbook.cooldown_ms > 0 {
            return outcome;
        }
    } else if player.spellbook.spark_ms > 0 {
        return outcome;
    }
    let surcharge = if cast.recast { RECAST_SURCHARGE } else { 1.0 };
    let cost = cast.spell.cost(grand) * surcharge;
    if !creative && player.spellbook.ether < cost {
        return outcome;
    }
    let from = action.camera.translation;
    let aim = cast.aim.normalize();
    let reach = if grand { GRAND_REACH } else { REACH };
    let (target, block) = target(world, from, aim, reach);
    let mut casting = Casting {
        caster: player.id,
        spell: cast.spell,
        grand,
        power: power_of(cast.precision) * if cast.recast { 0.9 } else { 1.0 },
        from,
        aim,
        target,
        block,
        raised: None,
        stepped: None,
    };
    match cast.spell {
        Spell::Glyph(Glyph::Blink) => {
            let reach = if grand { GRAND_BLINK_REACH } else { BLINK_REACH };
            let start = player.position;
            // toward the point traced, no further than it: traced on the top of a block, to
            // stand on it
            let on_top = block.is_some_and(|cell| target.y >= cell.y as f32 + 0.95);
            let spot = if on_top {
                target + Vec3::Y * (player.height / 2.0 + 0.02)
            } else {
                target
            };
            let toward = spot - player.position;
            let range = toward.length().min(reach);
            let turned = Turned::new(world, player.gravity);
            turned.enter(player);
            let stepped = blink_along(player, &turned, turned.to_local(toward), range);
            turned.leave(player);
            if !stepped {
                return outcome;
            }
            player.velocity = player.velocity.min(Vec3::splat(4.0)).max(Vec3::splat(-4.0));
            player.fall_distance = 0.0;
            casting.stepped = Some((start, player.position));
        }
        Spell::Glyph(Glyph::Lift) => {
            if player.gravity != Gravity::Down {
                return outcome;
            }
            let feet = player.position - Vec3::Y * (player.height / 2.0);
            let across = (target - feet).xz().length();
            // traced at its own feet, or into the air, the updraft rises under the caster
            let base = if across <= SELF_LIFT_REACH || block.is_none() {
                feet
            } else {
                target
            };
            let i = grand as usize;
            casting.raised = Some(EtherColumn {
                base,
                left_ms: [LIFT_MS.0, LIFT_MS.1][i],
                height: [LIFT_HEIGHT.0, LIFT_HEIGHT.1][i],
                caster: player.id,
                cast_ms: action.time_ms,
            });
        }
        _ => {}
    }
    if !creative {
        player.spellbook.ether -= cost;
    }
    player.spellbook.rest_ms = ETHER_REST_MS;
    match cast.spell {
        Spell::Spark => player.spellbook.spark_ms = SPARK_COOLDOWN_MS,
        Spell::Glyph(_) => player.spellbook.cooldown_ms = GLYPH_COOLDOWN_MS,
    }
    outcome.cast = Some(casting);
    outcome
}

#[cfg(test)]
mod tests;
