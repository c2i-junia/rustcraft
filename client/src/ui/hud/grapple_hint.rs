//! The hint of the chain grapple on the reticle: four small squares at its corners while the local
//! player wears a grapple in its active slot, may throw it (`Player::may`), its hook would catch
//! where it aims (`grapple::aimed_anchor`), and its chain is not already out. Shown and hidden
//! with the reticle.

use bevy::prelude::*;
use shared::players::accessories::AccessoryMove;
use shared::players::grapple::{aimed_anchor, GrappleTier};
use shared::players::{Player, ViewMode};

use super::reticle::Reticle;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::theme;
use crate::world::ClientWorldMap;

/// How far from the middle of the screen the squares are, along each axis, in logical px, how
/// large each is, and its outline.
const CORNER: f32 = 9.0;
const SQUARE: f32 = 3.0;
const OUTLINE: f32 = 1.0;

/// The root of the hint, centred on the reticle.
#[derive(Component)]
pub struct GrappleHint;

/// A square `side` px wide centred `(x, y)` px from the middle of the screen.
fn square(x: f32, y: f32, side: f32, color: Color) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(side),
            height: Val::Px(side),
            left: Val::Px(x - side / 2.0),
            top: Val::Px(y - side / 2.0),
            ..default()
        },
        BackgroundColor(color),
        Pickable::IGNORE,
    )
}

/// Spawns the hint, hidden.
pub fn spawn_grapple_hint(mut commands: Commands) {
    commands
        .spawn((
            GrappleHint,
            DespawnOnExit(GameState::Game),
            Node {
                position_type: PositionType::Absolute,
                margin: UiRect::all(Val::Auto),
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|hint| {
            let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
            for (x, y) in corners {
                let (x, y) = (x * CORNER, y * CORNER);
                hint.spawn(square(x, y, SQUARE + 2.0 * OUTLINE, theme::bevel_lo()));
                hint.spawn(square(x, y, SQUARE, theme::reticle()));
            }
        });
}

/// Shows the hint while the reticle shows, the local player wears a grapple it may throw, its
/// chain is not out, and its hook would catch where it aims.
pub fn show_grapple_hint(
    world_map: Res<ClientWorldMap>,
    view_mode: Res<ViewMode>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, With<CameraController>>,
    reticle: Query<&Visibility, (With<Reticle>, Without<GrappleHint>)>,
    mut hint: Query<&mut Visibility, With<GrappleHint>>,
) {
    let shown = (|| {
        let player = player.single().ok()?;
        let reticle_shown = reticle.iter().all(|v| *v != Visibility::Hidden);
        let tier = player.inventory.active().and_then(GrappleTier::of)?;
        let may = player.may(AccessoryMove::Grapple);
        if !reticle_shown || !may || player.is_dead() || player.footwork.rope.is_some() {
            return None;
        }
        let look = view_mode.look(camera.single().ok()?);
        aimed_anchor(player, &world_map.blocks, &look, *view_mode, tier)
    })()
    .is_some();
    for mut visibility in &mut hint {
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
