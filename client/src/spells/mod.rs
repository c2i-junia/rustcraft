//! The spells as the players see them (`shared::players::spells`): a staff in hand, one glyph is
//! ready, shown under the crosshair (`wheel`); the right button draws it in the air (`ring`,
//! `ink`) and, released, its spell goes where the crosshair points, grand if it was held. The
//! spell wheel (R) changes the ready glyph: a tap swaps back to the one before, a hold shows the
//! wheel of the eight glyphs (`wheel`, `icons`), picked with the mouse, the mouse wheel or the
//! keys 1 to 8. The left button casts
//! sparks. Every player near sees the glyph flare before the caster, the bolts fly, the circles
//! of the grand spells open, and hears them (`fx`), as the server tells (`SpellSeen`,
//! `SpellImpact`). The mobs held in a hex show it (`hexes`); the ether shows over the hearts
//! (`hud`).

mod fx;
mod hexes;
mod hud;
mod icons;
mod ink;
mod ring;
mod wheel;

use bevy::prelude::*;
use shared::features::ids;
use shared::players::spells::{Casting, Glyph, SpellImpact, SpellSeen};

use crate::features::feature_enabled;
use crate::state::{GameSet, GameState};

#[cfg(test)]
pub(crate) use ring::Phase;
pub use ring::Ring;
#[cfg(test)]
pub(crate) use wheel::WheelPlaque;

/// How much the spells widen or narrow the field of view (`fov_system`): a grand glyph charged
/// narrows it, a cast kicks it, and it eases back to 1.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct SpellFov(pub f32);

impl Default for SpellFov {
    fn default() -> Self {
        Self(1.0)
    }
}

/// A spell the local player's prediction cast this frame (`player_movement_system`).
#[derive(Message, Debug, Clone, Copy)]
pub struct LocalCast(pub Casting);

/// A spell cast near, as the server told (`ServerToClientMessage::SpellCast`).
#[derive(Message, Debug, Clone, Copy)]
pub struct SeenCast(pub SpellSeen);

/// A moment of a spell near, as the server told (`ServerToClientMessage::SpellImpact`).
#[derive(Message, Debug, Clone, Copy)]
pub struct SeenImpact(pub SpellImpact);

/// A glyph the local player just learned (`ServerToClientMessage::GlyphLearned`).
#[derive(Message, Debug, Clone, Copy)]
pub struct LearnedGlyph(pub Glyph);

/// The colour of the ink and the light of `glyph`; of a glyph not read yet, and of a spark,
/// the ether's teal, as the runes'.
pub fn glyph_colour(glyph: Option<Glyph>) -> LinearRgba {
    match glyph {
        Some(Glyph::Fire) => LinearRgba::rgb(1.0, 0.42, 0.08),
        Some(Glyph::Wall) => LinearRgba::rgb(1.0, 0.78, 0.36),
        Some(Glyph::Frost) => LinearRgba::rgb(0.45, 0.82, 1.0),
        Some(Glyph::Storm) => LinearRgba::rgb(0.72, 0.68, 1.0),
        Some(Glyph::Blink) => LinearRgba::rgb(0.62, 0.25, 1.0),
        Some(Glyph::Bloom) => LinearRgba::rgb(0.42, 1.0, 0.38),
        Some(Glyph::Lift) => LinearRgba::rgb(0.75, 1.0, 0.95),
        Some(Glyph::Gust) => LinearRgba::rgb(0.82, 0.98, 0.9),
        None => LinearRgba::rgb(0.3, 0.9, 0.85),
    }
}

/// The name of the sounds of `glyph`, `spells/glyph_<name>`.
pub fn glyph_sound(glyph: Glyph) -> &'static str {
    match glyph {
        Glyph::Fire => "spells/glyph_fire",
        Glyph::Wall => "spells/glyph_wall",
        Glyph::Frost => "spells/glyph_frost",
        Glyph::Storm => "spells/glyph_storm",
        Glyph::Blink => "spells/glyph_blink",
        Glyph::Bloom => "spells/glyph_bloom",
        Glyph::Lift => "spells/glyph_lift",
        Glyph::Gust => "spells/glyph_gust",
    }
}

pub fn spells_plugin(app: &mut App) {
    app.add_message::<LocalCast>()
        .add_message::<SeenCast>()
        .add_message::<SeenImpact>()
        .add_message::<LearnedGlyph>()
        .init_resource::<Ring>()
        .init_resource::<SpellFov>()
        .add_plugins(ink::ink_plugin)
        .add_plugins(fx::fx_plugin)
        .add_plugins(wheel::wheel_plugin)
        .add_systems(Startup, icons::make_glyph_icons)
        .add_systems(
            Update,
            ring::cast_with_ring
                .after(GameSet::Input)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game))
                .run_if(feature_enabled(ids::MAGIC)),
        )
        .add_systems(
            Update,
            ring::queue_cast
                .after(ring::cast_with_ring)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game))
                .run_if(feature_enabled(ids::MAGIC))
                .run_if(crate::player::local_player_is_simulated),
        )
        .add_systems(
            Update,
            (
                hexes::show_hexes,
                hud::update_ether_bar,
                hud::tell_learned,
                ring::show_learned,
                wheel::draw_spell_wheel,
                wheel::draw_ready_crest,
                wheel::fade_text_shadows
                    .after(wheel::draw_spell_wheel)
                    .after(wheel::draw_ready_crest),
                kick_fov,
            )
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            crate::ui::hud::SpawnHud,
            (
                hud::spawn_ether_bar.after(crate::ui::hud::setup_inventory),
                wheel::spawn_spell_wheel,
            ),
        )
        .add_systems(
            OnExit(GameState::Game),
            |mut ring: ResMut<Ring>, mut fov: ResMut<SpellFov>| {
                *ring = Ring::default();
                *fov = SpellFov::default();
            },
        );
}

/// Narrows the view a little while a glyph is charged grand, and kicks it at each cast of the
/// local player: in for a grand spell, out for a shadow step; then eases it back.
fn kick_fov(
    mut casts: MessageReader<LocalCast>,
    ring: Res<Ring>,
    time: Res<Time>,
    mut fov: ResMut<SpellFov>,
) {
    for LocalCast(casting) in casts.read() {
        fov.0 = match (casting.spell, casting.grand) {
            (shared::players::spells::Spell::Glyph(Glyph::Blink), _) => 1.15,
            (_, true) => 0.86,
            (shared::players::spells::Spell::Spark, _) => fov.0,
            _ => 0.97,
        };
    }
    let rest = if ring.grand() { 0.95 } else { 1.0 };
    let t = 1.0 - (-time.delta_secs() * 5.0).exp();
    let eased = fov.0 + (rest - fov.0) * t;
    if (eased - fov.0).abs() > 1e-5 {
        fov.0 = if (eased - rest).abs() < 1e-4 {
            rest
        } else {
            eased
        };
    }
}
