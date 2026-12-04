//! The marks of the mobs and blocks a right click uses (`set-mob-interactable`,
//! `set-block-interactable`): a small diamond of light bobbing above each, seen from
//! `CUE_DISTANCE` blocks; and when the crosshair is on one within reach, a glow about it, an
//! outline of its colour, and a hint under the crosshair, `[Right click] {prompt}`.

use bevy::color::Alpha;
use bevy::light::NotShadowCaster;
use bevy::math::bounding::{Aabb3d, BoundingVolume};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use shared::messages::InteractMark;
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::players::{melee, ViewMode};
use shared::world::{aabb_ray_hit, raycast, MobId};

use super::{color_of, Scenery};
use crate::camera::CameraController;
use crate::i18n::{tr, tr_lang};
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};
use crate::ui::hud::{InventoryRoot, UIMode};
use crate::ui::theme;
use crate::world::ClientWorldMap;

/// How far a cue is seen from, in blocks; it fades out over the last quarter.
pub const CUE_DISTANCE: f32 = 32.0;
/// How high above the top of a mob, and above the floor of a block, a cue floats.
const CUE_ABOVE_MOB: f32 = 0.55;
const CUE_ABOVE_BLOCK: f32 = 1.55;
/// The half size of a cue.
const CUE_SIZE: f32 = 0.16;
/// The key of the right click, shown in the hint.
const RIGHT_CLICK_KEY: &str = "hint.first.right_click";

/// What a cue is above.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkTarget {
    Mob(MobId),
    Block(IVec3),
}

/// The cue above a mark.
#[derive(Component, Debug)]
pub struct MarkCue {
    pub target: MarkTarget,
    pub color: u32,
    /// How lit it is: 1 while its target is aimed at, eased.
    lit: f32,
    alpha: f32,
}

/// A part of the glow about the aimed mark: the light on the faces of a block, or the halo
/// behind a mob and the pool of light under its feet.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AimGlow {
    Faces,
    Halo,
    Pool,
}

/// The key of the hint, and what it does, a span of it.
#[derive(Component, Debug)]
pub struct HintKey;
#[derive(Component, Debug)]
pub struct HintPrompt;

/// The hint under the crosshair.
#[derive(Component, Debug)]
pub struct AimHint;

/// The mark the crosshair is on, within reach, if any: its target, and its mark.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct AimedMark(pub Option<(MarkTarget, InteractMark)>);

/// The meshes of the cues and of the glow.
#[derive(Resource)]
pub struct MarkLooks {
    cue: Handle<Mesh>,
    cube: Handle<Mesh>,
    halo: Handle<Mesh>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<AimedMark>()
        .add_systems(Startup, setup_looks)
        .add_systems(OnEnter(GameState::Game), spawn_hint)
        .add_systems(
            Update,
            (sync_cues, aim_marks, (bob_cues, glow_aimed, show_hint))
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

/// A diamond: two pyramids of four faces, `CUE_SIZE` from its centre to each tip, taller than
/// wide.
pub fn diamond() -> Mesh {
    let (w, h) = (CUE_SIZE, CUE_SIZE * 1.6);
    let tips = [Vec3::Y * h, Vec3::NEG_Y * h];
    let ring = [Vec3::X * w, Vec3::Z * w, Vec3::NEG_X * w, Vec3::NEG_Z * w];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for (tip, up) in tips.iter().zip([true, false]) {
        for at in 0..4 {
            let (a, b) = (ring[at], ring[(at + 1) % 4]);
            let face = if up { [*tip, b, a] } else { [*tip, a, b] };
            let normal = (face[1] - face[0]).cross(face[2] - face[0]).normalize();
            positions.extend(face.map(|v| v.to_array()));
            normals.extend([normal.to_array(); 3]);
        }
    }
    let indices = (0..positions.len() as u32).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

pub(super) fn setup_looks(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(MarkLooks {
        cue: meshes.add(diamond()),
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        halo: meshes.add(Circle::new(0.5)),
    });
}

/// The material of a cue of `color`, unlit, translucent so that it fades.
fn cue_material(color: u32) -> StandardMaterial {
    StandardMaterial {
        base_color: color_of(color),
        emissive: LinearRgba::from(color_of(color)) * 1.5,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        fog_enabled: false,
        ..default()
    }
}

/// Spawns a cue for each mark of the scenery without one, and takes away those of marks gone or
/// of another colour.
pub fn sync_cues(
    mut commands: Commands,
    scenery: Res<Scenery>,
    looks: Option<Res<MarkLooks>>,
    cues: Query<(Entity, &MarkCue)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !scenery.is_changed() {
        return;
    }
    let Some(looks) = looks else {
        return;
    };
    let mark_of = |target: MarkTarget| match target {
        MarkTarget::Mob(id) => scenery.mobs.get(&id),
        MarkTarget::Block(pos) => scenery.blocks.get(&pos),
    };
    let mut kept = std::collections::HashSet::new();
    for (entity, cue) in &cues {
        if mark_of(cue.target).is_some_and(|mark| mark.color == cue.color) {
            kept.insert(cue.target);
        } else {
            commands.entity(entity).despawn();
        }
    }
    let targets = scenery
        .mobs
        .iter()
        .map(|(id, mark)| (MarkTarget::Mob(*id), mark))
        .chain(
            scenery
                .blocks
                .iter()
                .map(|(pos, mark)| (MarkTarget::Block(*pos), mark)),
        );
    for (target, mark) in targets {
        if kept.contains(&target) {
            continue;
        }
        commands.spawn((
            MarkCue {
                target,
                color: mark.color,
                lit: 0.0,
                alpha: 1.0,
            },
            Mesh3d(looks.cue.clone()),
            MeshMaterial3d(materials.add(cue_material(mark.color))),
            Transform::from_translation(Vec3::ZERO),
            Visibility::Hidden,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// The box of `target`, if it is there: a mob's hitbox, or a block's cell.
fn target_box(
    target: MarkTarget,
    mobs: &Query<(&Mob, &Transform), Without<MarkCue>>,
    entities: &crate::mob::MobEntities,
) -> Option<Aabb3d> {
    match target {
        MarkTarget::Mob(id) => {
            let (mob, at) = mobs.get(entities.get(id)?).ok()?;
            Some(Aabb3d::new(
                at.translation,
                mob.kind.size() * mob.scale / 2.0,
            ))
        }
        MarkTarget::Block(pos) => {
            let min = pos.as_vec3();
            Some(Aabb3d::new(min + Vec3::splat(0.5), Vec3::splat(0.5)))
        }
    }
}

/// Finds the mark the crosshair is on: the marked mob its ray meets first within the reach of
/// a blow, before any block, or the marked block it aims at within `INTERACTION_DISTANCE`.
#[allow(clippy::too_many_arguments)]
pub fn aim_marks(
    scenery: Res<Scenery>,
    world_map: Res<ClientWorldMap>,
    view_mode: Res<ViewMode>,
    ui_mode: Res<UIMode>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    mobs: Query<(&Mob, &Transform), Without<MarkCue>>,
    entities: Res<crate::mob::MobEntities>,
    mut aimed: ResMut<AimedMark>,
) {
    let found = (|| {
        if *ui_mode != UIMode::Closed || (scenery.mobs.is_empty() && scenery.blocks.is_empty()) {
            return None;
        }
        let (player, camera) = (player.single().ok()?, camera.single().ok()?);
        let look = view_mode.look(camera);
        let eye = match *view_mode {
            ViewMode::FirstPerson => look.translation,
            ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player.translation,
        };
        let direction = look.forward().as_vec3();
        let distance = |hitbox: &Aabb3d| {
            aabb_ray_hit(hitbox, &eye, &direction, &direction.recip())
                .map(|(hit, _)| hit.distance(eye))
        };
        let block = raycast::raycast(&world_map.blocks, &look, &player.translation, *view_mode);
        let block_distance = block
            .as_ref()
            .and_then(|hit| distance(&hit.bbox))
            .unwrap_or(f32::INFINITY);
        let mob = scenery
            .mobs
            .iter()
            .filter_map(|(&id, mark)| {
                let hitbox = target_box(MarkTarget::Mob(id), &mobs, &entities)?;
                let hit = distance(&hitbox)?;
                (hit <= melee::reach(None) && hit < block_distance).then_some((hit, id, mark))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id, mark)) = mob {
            return Some((MarkTarget::Mob(id), mark.clone()));
        }
        let block = block.filter(|_| block_distance <= INTERACTION_DISTANCE)?;
        let mark = scenery.blocks.get(&block.position)?;
        Some((MarkTarget::Block(block.position), mark.clone()))
    })();
    if aimed.0 != found {
        aimed.0 = found;
    }
}

/// Floats each cue above its target, bobbing and turning, lit up while its target is aimed at,
/// faded out with its distance; hidden while its target is not drawn.
#[allow(clippy::too_many_arguments)]
fn bob_cues(
    time: Res<Time>,
    aimed: Res<AimedMark>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mobs: Query<(&Mob, &Transform), Without<MarkCue>>,
    entities: Res<crate::mob::MobEntities>,
    mut cues: Query<(
        &mut MarkCue,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let eye = camera.translation();
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    let aimed_target = aimed.0.as_ref().map(|(target, _)| *target);
    for (mut cue, mut transform, mut visibility, material) in &mut cues {
        let Some(hitbox) = target_box(cue.target, &mobs, &entities) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let top = Vec3::new(
            (hitbox.min.x + hitbox.max.x) / 2.0,
            hitbox.max.y,
            (hitbox.min.z + hitbox.max.z) / 2.0,
        );
        let above = match cue.target {
            MarkTarget::Mob(_) => CUE_ABOVE_MOB,
            MarkTarget::Block(_) => CUE_ABOVE_BLOCK - 1.0,
        };
        let phase = (top.x * 0.7 + top.z * 1.3).fract() * std::f32::consts::TAU;
        let target_lit = if aimed_target == Some(cue.target) {
            1.0
        } else {
            0.0
        };
        cue.lit += (target_lit - cue.lit) * (1.0 - (-dt * 10.0).exp());
        let bob = (t * 2.2 + phase).sin() * 0.1 * (1.0 - cue.lit * 0.7);
        transform.translation = top + Vec3::Y * (above + CUE_SIZE * 1.6 + bob);
        transform.rotation = Quat::from_rotation_y(t * (1.2 + cue.lit * 2.5) + phase);
        transform.scale = Vec3::splat(1.0 + 0.35 * cue.lit);
        let distance = eye.distance(transform.translation);
        let alpha = super::labels::fade(distance, CUE_DISTANCE);
        visibility.set_if_neq(if alpha > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let wanted = (alpha * 20.0).round() / 20.0;
        if wanted != cue.alpha || cue.lit > 0.01 {
            cue.alpha = wanted;
            if let Some(mut material) = materials.get_mut(material) {
                let base = color_of(cue.color);
                material.base_color = base.with_alpha(wanted);
                material.emissive = LinearRgba::from(base) * (1.5 + 2.5 * cue.lit);
            }
        }
    }
}

/// Glows about the aimed mark: a pulsing light on the faces of a block, a soft halo behind a mob
/// and a pool of light under its feet, with an outline of its colour about either.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn glow_aimed(
    mut commands: Commands,
    time: Res<Time>,
    aimed: Res<AimedMark>,
    looks: Option<Res<MarkLooks>>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mobs: Query<(&Mob, &Transform), Without<MarkCue>>,
    entities: Res<crate::mob::MobEntities>,
    glows: Query<Entity, With<AimGlow>>,
    mut placed: Query<(&AimGlow, &mut Transform), (Without<Mob>, Without<MarkCue>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gizmos: Gizmos,
    mut shown: Local<Option<(MarkTarget, u32)>>,
) {
    let current = aimed.0.as_ref().map(|(target, mark)| (*target, mark.color));
    let hitbox = current.and_then(|(target, _)| target_box(target, &mobs, &entities));
    let (Some((target, color)), Some(hitbox), Some(looks)) = (current, hitbox, looks) else {
        for glow in &glows {
            commands.entity(glow).despawn();
        }
        *shown = None;
        return;
    };
    let pulse = 0.5 + 0.5 * (time.elapsed_secs() * 4.0).sin();
    let tint = color_of(color);
    let centre = Vec3::from(hitbox.center());
    let size = Vec3::from(hitbox.max - hitbox.min);
    // the outline, a little out of the box, drawn twice for a thicker line
    for grow in [1.02, 1.045] {
        gizmos.cube(
            Transform::from_translation(centre).with_scale(size * grow),
            tint.with_alpha(0.65 + 0.35 * pulse),
        );
    }
    if *shown != Some((target, color)) {
        for glow in &glows {
            commands.entity(glow).despawn();
        }
        *shown = Some((target, color));
        let mut light = |strength: f32| {
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: LinearRgba::from(tint) * strength,
                unlit: true,
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                double_sided: true,
                cull_mode: None,
                ..default()
            }))
        };
        let glows = match target {
            MarkTarget::Block(_) => vec![(AimGlow::Faces, looks.cube.clone(), light(0.35))],
            MarkTarget::Mob(_) => vec![
                (AimGlow::Halo, looks.halo.clone(), light(0.22)),
                (AimGlow::Pool, looks.halo.clone(), light(0.5)),
            ],
        };
        for (glow, mesh, material) in glows {
            commands.spawn((
                glow,
                Mesh3d(mesh),
                material,
                Transform::from_translation(centre),
                NotShadowCaster,
                DespawnOnExit(GameState::Game),
            ));
        }
    }
    let turn = camera
        .single()
        .map(GlobalTransform::rotation)
        .unwrap_or_default();
    for (glow, mut transform) in &mut placed {
        *transform = match glow {
            AimGlow::Faces => Transform::from_translation(centre).with_scale(size * 1.01),
            AimGlow::Halo => Transform::from_translation(centre)
                .with_rotation(turn)
                .with_scale(Vec3::splat(size.max_element() * (1.6 + 0.15 * pulse))),
            AimGlow::Pool => Transform::from_translation(centre.with_y(hitbox.min.y + 0.03))
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(size.x.max(size.z) * 1.7)),
        };
    }
}

/// The hint under the crosshair, hidden.
fn spawn_hint(mut commands: Commands, assets: Res<AssetServer>) {
    let font = crate::ui::assets::load_font(&assets);
    commands
        .spawn((
            AimHint,
            Name::new("Aim hint"),
            DespawnOnExit(GameState::Game),
            Node {
                position_type: PositionType::Absolute,
                // as wide as the screen, a little under its middle
                left: Val::Px(-2000.0),
                right: Val::Px(-2000.0),
                top: Val::Percent(50.0),
                margin: UiRect::top(Val::Px(30.0)),
                justify_content: JustifyContent::Center,
                width: Val::Auto,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        padding: UiRect::axes(
                            Val::Px(theme::space_m()),
                            Val::Px(theme::space_xs()),
                        ),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(theme::panel().with_alpha(0.55)),
                    Pickable::IGNORE,
                ))
                .with_children(|pill| {
                    pill.spawn((
                        Text::new(""),
                        TextFont {
                            font: font.clone().into(),
                            font_size: theme::font_m().into(),
                            ..default()
                        },
                        TextColor(theme::accent()),
                        TextShadow {
                            offset: Vec2::splat(2.0),
                            color: theme::bevel_lo(),
                        },
                        HintKey,
                        Pickable::IGNORE,
                    ))
                    .with_child((
                        HintPrompt,
                        TextSpan::new(""),
                        TextFont {
                            font: font.into(),
                            font_size: theme::font_m().into(),
                            ..default()
                        },
                        TextColor(theme::text()),
                    ));
                });
        });
}

/// The text of the hint of `mark`: the key, and what it does.
pub fn hint_text(mark: &InteractMark) -> (String, String) {
    (format!("[{}] ", tr(RIGHT_CLICK_KEY)), tr_lang(&mark.prompt))
}

/// Shows the hint of the aimed mark under the crosshair, unless the inventory is open.
pub fn show_hint(
    aimed: Res<AimedMark>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<AimHint>)>,
    mut hints: Query<&mut Visibility, With<AimHint>>,
    mut keys: Query<&mut Text, With<HintKey>>,
    mut prompts: Query<&mut TextSpan, With<HintPrompt>>,
) {
    let inventory_open = inventory.iter().any(|v| *v == Visibility::Visible);
    let shown = aimed.0.as_ref().filter(|_| !inventory_open);
    for mut visibility in &mut hints {
        visibility.set_if_neq(if shown.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Some((_, mark)) = shown else {
        return;
    };
    let (key, prompt) = hint_text(mark);
    for mut text in &mut keys {
        if text.0 != key {
            text.0 = key.clone();
        }
    }
    for mut span in &mut prompts {
        if span.0 != prompt {
            span.0 = prompt.clone();
        }
    }
}
