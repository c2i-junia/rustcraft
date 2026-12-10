//! The mark of the chain grapple, while the local player wears a grapple it may throw
//! (`Player::may`) and the reticle shows: a diamond on the very point its hook would catch
//! (`grapple::aimed_hook`), drawn over the world, the distance to it under it, and a bar over it
//! when a pull would set the player down on that block (`grapple::ledge_stand`). What the look
//! meets beyond the reach is marked dim and red, with its distance, so that a miss is never a
//! surprise.
//!
//! In the world, before a throw, the arc the swing would take under that point, from where the
//! player is (`grapple::swing_length`), cut where it would meet a block; on the chain, the way a
//! press of jump would let go along, when the player wants it (`InterfaceSettings::
//! grapple_preview`).

use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use bevy::window::PrimaryWindow;
use shared::players::accessories::AccessoryMove;
use shared::players::constants::{GRAPPLE_HOP, GRAVITY};
use shared::players::grapple::{
    aimed_hook, ledge_stand, swing_length, throw_ray, GrappleTier, Hook,
};
use shared::players::turned::Turned;
use shared::players::{Player, ViewMode};
use shared::world::raycast::raycast_colliding_face;
use shared::world::ChunkMap;

use super::reticle::Reticle;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use crate::ui::settings::{GrapplePreviewChoice, InterfaceSettings};
use crate::ui::theme;
use crate::world::rendering::render_scale::to_window;
use crate::world::ClientWorldMap;

/// The side of the diamond, before it is turned, its border, and the outline around it, in
/// logical px.
const DIAMOND: f32 = 11.0;
const BORDER: f32 = 2.0;
const OUTLINE: f32 = 1.0;
/// The bar over the diamond of a ledge: its width, its height, and how far over the point.
const BAR: Vec2 = Vec2::new(14.0, 3.0);
const BAR_ABOVE: f32 = 13.0;
/// How far under the point the distance is written.
const TEXT_BELOW: f32 = 10.0;
/// How far beyond the reach the look is still marked, as a share of it.
const FAR_SHARE: f32 = 1.75;
/// How faded the mark beyond the reach is.
const FAR_ALPHA: f32 = 0.75;

/// How many points the arc of a swing is drawn with, from the player to the bottom and as many
/// up the other side; and the way of a jump off the chain: its steps, in seconds, and how many.
const ARC_POINTS: usize = 14;
/// Half the width of the ticks across the arc, in blocks.
const TICK: f32 = 0.35;
const FLIGHT_STEP: f32 = 0.05;
const FLIGHT_STEPS: usize = 40;

/// The lines the mark draws in the world: dashed, thin, over the blocks they pass in front of.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GrappleGizmos;

/// The root of the mark, placed on the point.
#[derive(Component)]
pub struct GrappleMark;

/// What the mark shows.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum MarkLook {
    #[default]
    Hidden,
    /// The hook would catch there; `ledge` when a pull would set the player down on the block.
    Catch { ledge: bool },
    /// The look meets a block there, beyond the reach.
    TooFar,
}

/// The parts of the mark whose colour or display its look changes.
#[derive(Component)]
pub struct MarkParts {
    diamond: Entity,
    dot: Entity,
    bar: Entity,
    text: Entity,
}

/// A node `size` px, centred on the point, `y` px under it.
fn centred(size: Vec2, y: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Px(size.x),
        height: Val::Px(size.y),
        left: Val::Px(-size.x / 2.0),
        top: Val::Px(y - size.y / 2.0),
        ..default()
    }
}

pub fn grapple_mark_plugin(app: &mut App) {
    app.init_gizmo_group::<GrappleGizmos>()
        .add_systems(Startup, configure_gizmos);
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<GrappleGizmos>();
    config.line.width = 2.5;
    config.line.style = GizmoLineStyle::Dashed {
        gap_scale: 2.0,
        line_scale: 3.0,
    };
    config.depth_bias = -0.05;
}

/// Spawns the mark, hidden.
pub fn spawn_grapple_mark(mut commands: Commands, assets: Res<AssetServer>) {
    let turned = UiTransform::from_rotation(Rot2::degrees(45.0));
    let outline = commands
        .spawn((
            Node {
                border: UiRect::all(Val::Px(BORDER + 2.0 * OUTLINE)),
                ..centred(Vec2::splat(DIAMOND + 2.0 * OUTLINE), 0.0)
            },
            BorderColor::all(theme::bevel_lo()),
            turned,
        ))
        .id();
    let diamond = commands
        .spawn((
            Node {
                border: UiRect::all(Val::Px(BORDER)),
                ..centred(Vec2::splat(DIAMOND), 0.0)
            },
            BorderColor::all(theme::reticle()),
            turned,
        ))
        .id();
    let dot = commands
        .spawn((
            centred(Vec2::splat(2.0), 0.0),
            BackgroundColor(theme::reticle()),
        ))
        .id();
    let bar = commands
        .spawn((
            Node {
                display: Display::None,
                border: UiRect::all(Val::Px(OUTLINE)),
                ..centred(BAR, -BAR_ABOVE)
            },
            BackgroundColor(theme::accent()),
            BorderColor::all(theme::bevel_lo()),
        ))
        .id();
    let text = commands
        .spawn((
            Text::default(),
            TextFont {
                font: assets.load(FONT_PATH).into(),
                font_size: theme::font_s().into(),
                ..default()
            },
            TextColor(theme::text()),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: theme::bevel_lo(),
            },
            TextLayout::default().with_no_wrap(),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(TEXT_BELOW),
                ..default()
            },
            // centred on the point across, whatever its width
            UiTransform::from_translation(Val2::new(Val::Percent(-50.0), Val::Px(0.0))),
        ))
        .id();
    commands
        .spawn((
            GrappleMark,
            MarkLook::default(),
            MarkParts {
                diamond,
                dot,
                bar,
                text,
            },
            DespawnOnExit(GameState::Game),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .add_children(&[outline, diamond, dot, bar, text]);
}

/// Where the hook of `player`, wearing a grapple of `tier`, would catch looking as `look`, and
/// whether a pull there would set it down on the block.
fn aimed(
    player: &Player,
    blocks: &ChunkMap,
    look: &Transform,
    view_mode: ViewMode,
    tier: GrappleTier,
) -> Option<(Hook, bool)> {
    let hook = aimed_hook(player, blocks, look, view_mode, tier)?;
    let turned = Turned::new(blocks, player.gravity);
    let ledge = ledge_stand(
        player,
        &turned,
        turned.to_local(hook.point),
        player.gravity.cell_to_local(hook.block),
        turned.to_local(hook.face.as_vec3()),
    )
    .is_some();
    Some((hook, ledge))
}

/// The arc the swing of `player` would take under a hook caught at `anchor`, from where it is,
/// as points of the world: up the chain as it takes itself in (`swing_length`), then down
/// through the bottom and up the other side, cut at the first point where its box would meet a
/// block. None when the hook is not over the player.
fn swing_arc(player: &Player, blocks: &ChunkMap, anchor: Vec3) -> Option<Vec<Vec3>> {
    let turned = Turned::new(blocks, player.gravity);
    let mut local = player.clone();
    turned.enter(&mut local);
    let anchor = turned.to_local(anchor);
    let offset = local.position - anchor;
    if offset.y > -0.5 {
        return None;
    }
    let length = offset.length();
    let swing = swing_length(&local, &turned, anchor, length).unwrap_or(length);
    let start = offset / length;
    let mirror = Vec3::new(-start.x, start.y, -start.z);
    let mut points = vec![turned.to_world(local.position)];
    for k in 0..=2 * ARC_POINTS {
        let direction = if k <= ARC_POINTS {
            start.lerp(Vec3::NEG_Y, k as f32 / ARC_POINTS as f32)
        } else {
            Vec3::NEG_Y.lerp(mirror, (k - ARC_POINTS) as f32 / ARC_POINTS as f32)
        };
        let at = anchor + direction.normalize_or(Vec3::NEG_Y) * swing;
        if turned.collides(&at, &local) {
            break;
        }
        points.push(turned.to_world(at));
    }
    (points.len() > 2).then_some(points)
}

/// The way the feet of `player` would fly if a press of jump let the chain go now, with its hop
/// (`grapple::let_go`), until a block or `FLIGHT_STEPS`, as points of the world.
fn release_path(player: &Player, blocks: &ChunkMap) -> Vec<Vec3> {
    let up = -player.gravity.pull().as_vec3();
    let rise = player.velocity.dot(up);
    let mut velocity = player.velocity + up * (rise.max(0.0) + GRAPPLE_HOP - rise);
    let fall = up * GRAVITY * player.weight;
    let mut at = player.position - up * (player.height / 2.0);
    let mut points = vec![at];
    for _ in 0..FLIGHT_STEPS {
        let next_velocity = velocity + fall * FLIGHT_STEP;
        let step = (velocity + next_velocity) * (FLIGHT_STEP / 2.0);
        if let Some((_, hit, _)) = raycast_colliding_face(blocks, at, step, step.length()) {
            points.push(hit);
            break;
        }
        at += step;
        velocity = next_velocity;
        points.push(at);
    }
    points
}

/// Places the mark on where the hook would catch, gives it its look, and draws the arc of the
/// swing before a throw, or the way a jump would let go along on the chain.
///
/// It runs after the camera moved and before the layout, as the plates of the players do
/// (`player::labels::player_labels_system`): the mark stays on its point as the camera turns.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show_grapple_mark(
    camera: Single<(Entity, &Camera, &Transform), With<CameraController>>,
    now: TransformHelper,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    (world_map, view_mode, settings): (Res<ClientWorldMap>, Res<ViewMode>, Res<InterfaceSettings>),
    player: Query<&Player, With<CurrentPlayerMarker>>,
    reticle: Query<&Visibility, (With<Reticle>, Without<GrappleMark>)>,
    mut mark: Query<(&mut Node, &mut Visibility, &mut MarkLook, &MarkParts), With<GrappleMark>>,
    mut parts: Query<
        (
            Option<&mut Node>,
            Option<&mut BorderColor>,
            Option<&mut BackgroundColor>,
            Option<&mut TextColor>,
            Option<&mut Text>,
        ),
        Without<GrappleMark>,
    >,
    mut gizmos: Gizmos<GrappleGizmos>,
    gate: HudGate,
) {
    let Ok((mut node, mut visibility, mut look, parts_of)) = mark.single_mut() else {
        return;
    };
    let (camera_entity, camera, camera_transform) = camera.into_inner();
    let blocks = &world_map.blocks;
    let found = (|| {
        let player = player.single().ok()?;
        let reticle_shown = reticle.iter().all(|v| *v != Visibility::Hidden);
        let tier = player.inventory.active().and_then(GrappleTier::of)?;
        if !reticle_shown
            || !player.may(AccessoryMove::Grapple)
            || player.is_dead()
            || !gate.shown(HudGauge::GrappleHint)
        {
            return None;
        }
        let aim = view_mode.look(camera_transform);
        if let Some((hook, ledge)) = aimed(player, blocks, &aim, *view_mode, tier) {
            let (origin, _) = throw_ray(player, &aim, *view_mode);
            return Some((player, hook.point, origin, MarkLook::Catch { ledge }));
        }
        let (origin, direction) = throw_ray(player, &aim, *view_mode);
        let (_, point, _) =
            raycast_colliding_face(blocks, origin, direction, tier.reach * FAR_SHARE)?;
        Some((player, point, origin, MarkLook::TooFar))
    })();

    // The lines in the world: the arc before a throw, the way off the chain on it
    if let Ok(player) = player.single() {
        let roped = player.footwork.rope.is_some();
        if let (Some((_, point, _, MarkLook::Catch { .. })), false) = (found, roped) {
            if let Some(arc) = swing_arc(player, blocks, point) {
                let colour = theme::reticle().with_alpha(0.55);
                // Seen from the player, the arc lies edge-on: ticks across it tell how far each
                // of its points is, by how wide they look
                let up = -player.gravity.pull().as_vec3();
                for pair in arc.windows(2).skip(1).step_by(2) {
                    let across = (pair[1] - pair[0]).cross(up).normalize_or_zero() * TICK;
                    gizmos.line(pair[0] - across, pair[0] + across, colour);
                }
                gizmos.linestrip(arc, colour);
            }
        }
        if roped && !player.on_ground && settings.grapple_preview == GrapplePreviewChoice::On {
            let path = release_path(player, blocks);
            gizmos.linestrip(path, theme::accent().with_alpha(0.7));
        }
    }

    // The mark on the point, if the camera sees it
    let placed = found.and_then(|(_, point, origin, seen)| {
        let global = now.compute_global_transform(camera_entity).ok()?;
        let viewport_position = camera.world_to_viewport(&global, point).ok()?;
        let viewport = camera.logical_viewport_size().unwrap_or_default();
        let window = windows.single().map_or(viewport, |window| {
            Vec2::new(window.width(), window.height())
        });
        let at = to_window(viewport_position, viewport, window) / ui_scale.0;
        Some((at, point.distance(origin), seen))
    });
    let Some((at, distance, seen)) = placed else {
        visibility.set_if_neq(Visibility::Hidden);
        look.set_if_neq(MarkLook::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    let (left, top) = (Val::Px(at.x), Val::Px(at.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    let written = format!("{}", distance.round() as i32);
    if let Ok((_, _, _, _, Some(mut text))) = parts.get_mut(parts_of.text) {
        if text.0 != written {
            text.0 = written;
        }
    }
    if *look == seen {
        return;
    }
    *look = seen;
    let (colour, text_colour, ledge) = match seen {
        MarkLook::Catch { ledge: true } => (theme::accent(), theme::accent(), true),
        MarkLook::Catch { ledge: false } => (theme::reticle(), theme::text(), false),
        MarkLook::TooFar | MarkLook::Hidden => (
            theme::danger().with_alpha(FAR_ALPHA),
            theme::danger().with_alpha(FAR_ALPHA),
            false,
        ),
    };
    if let Ok((_, Some(mut border), ..)) = parts.get_mut(parts_of.diamond) {
        *border = BorderColor::all(colour);
    }
    if let Ok((_, _, Some(mut ground), ..)) = parts.get_mut(parts_of.dot) {
        ground.0 = colour;
    }
    if let Ok((Some(mut bar), ..)) = parts.get_mut(parts_of.bar) {
        bar.display = if ledge { Display::Flex } else { Display::None };
    }
    if let Ok((_, _, _, Some(mut colour), _)) = parts.get_mut(parts_of.text) {
        colour.0 = text_colour;
    }
}
