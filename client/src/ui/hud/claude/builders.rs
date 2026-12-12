//! The builders of the agents of Claude (`crew`), in the world: for each agent at work, a little
//! block in Claude's orange with two eyes and "Claude" over its head that leaves Claude's spark, flies to where its agent works and hovers
//! there, over the layer it lays while it builds, a ray down to it. A pale beam stands over the
//! site of its last build, outlined, seen from afar. Once its agent ended it flies back to the
//! spark and fades, and the beam with it.
//!
//! On `CLAUDE_LAYER` as the spark (`scene`), and so are the lines (`ClaudeGizmos`).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use shared::claude::{ActivityKind, ThreadId};

use super::crew::{fly, Builder, Crew};
use super::scene::{glow, ClaudeSpark};
use crate::camera::CameraController;
use crate::i18n::tr;
use crate::player::CurrentPlayerMarker;
use crate::render_layers::CLAUDE_LAYER;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::world::rendering::render_scale::to_window;

/// Claude's orange, that of its builders and of the beams over their sites.
pub const CLAUDE_ORANGE: Color = Color::srgb(0.851, 0.467, 0.341);
/// How far over the centre of a builder its name stands, in blocks, and how wide its plate may
/// be, in pixels: the name is centred in it.
const NAME_ABOVE: f32 = 0.45;
const NAME_WIDTH: f32 = 160.0;

/// The side of the body of a builder, and of its eyes.
const BODY_SIZE: f32 = 0.34;
const EYE_SIZE: f32 = 0.07;
/// How high a builder hovers over where its agent works, and over the layer it lays.
const HOVER: f32 = 1.4;
const HOVER_BUILD: f32 = 2.2;
/// How far from the spark the builders wait for their first work.
const WAITING_RING: f32 = 0.45;
/// How near where it goes a builder hovers there, in blocks.
const ARRIVED: f32 = 1.5;
/// How quickly a builder turns toward where it looks.
const TURN_EASE: f32 = 6.0;
/// The width of a beam, and how high it rises over its site, in blocks.
const BEAM_WIDTH: f32 = 0.8;
const BEAM_HEIGHT: f32 = 96.0;
/// How strong the light of a beam is, and how quickly it comes and goes, in seconds.
const BEAM_STRENGTH: f32 = 0.35;
const BEAM_FADE_SECONDS: f32 = 1.0;

/// The builder of the agent `thread`.
#[derive(Component, Debug)]
pub struct ClaudeBuilder {
    pub thread: ThreadId,
    body: Handle<StandardMaterial>,
}

/// The name over the head of a builder, on the screen.
#[derive(Component, Debug)]
pub struct BuilderName {
    builder: Entity,
    text: Entity,
}

/// The beam over the site of the agent `thread`.
#[derive(Component, Debug)]
pub struct BuilderBeam {
    pub thread: ThreadId,
    /// How much of it shows, from 0 to 1, as it comes and goes.
    shown: f32,
    material: Handle<StandardMaterial>,
}

/// The lines of the sites and of the rays of the builders.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct ClaudeGizmos;

/// The meshes and the materials of the builders, made once.
#[derive(Resource, Clone)]
pub struct BuilderLooks {
    body: Handle<Mesh>,
    eye: Handle<Mesh>,
    beam: Handle<Mesh>,
    eyes: Handle<StandardMaterial>,
}

impl FromWorld for BuilderLooks {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let body = meshes.add(Cuboid::from_length(BODY_SIZE));
        let eye = meshes.add(Cuboid::from_length(EYE_SIZE));
        let beam = meshes.add(beam_mesh());
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let eyes = materials.add(StandardMaterial {
            base_color: theme::bevel_lo(),
            unlit: true,
            ..default()
        });
        Self {
            body,
            eye,
            beam,
            eyes,
        }
    }
}

/// A column of height 1 standing on the origin, that fades to nothing at its top.
fn beam_mesh() -> Mesh {
    let mut mesh = Cylinder::new(0.5, 1.0)
        .mesh()
        .resolution(12)
        .segments(6)
        .build()
        .translated_by(Vec3::Y * 0.5);
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!("a cylinder has positions");
    };
    let colours: Vec<[f32; 4]> = positions
        .iter()
        .map(|[_, y, _]| {
            let shade = (1.0 - y).powf(1.5);
            [shade, shade, shade, 1.0]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
    mesh
}

pub(super) fn plugin(app: &mut App) {
    app.init_gizmo_group::<ClaudeGizmos>()
        .add_systems(Startup, configure_gizmos);
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<ClaudeGizmos>();
    config.line.width = 2.0;
    config.render_layers = RenderLayers::layer(CLAUDE_LAYER);
}

/// Where the builders leave from and come back to: the spark, else the eye of the player.
fn home(
    spark: &Query<&Transform, With<ClaudeSpark>>,
    player: &Query<&Transform, With<CurrentPlayerMarker>>,
) -> Option<Vec3> {
    spark
        .single()
        .or_else(|_| player.single())
        .ok()
        .map(|transform| transform.translation)
}

/// Spawns a builder for each one of the crew, and takes away those gone.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_builders(
    crew: Res<Crew>,
    looks: Option<Res<BuilderLooks>>,
    builders: Query<(Entity, &ClaudeBuilder)>,
    spark: Query<&Transform, With<ClaudeSpark>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for (entity, builder) in &builders {
        if crew.builder(builder.thread).is_none() {
            commands.entity(entity).despawn();
        }
    }
    let missing: Vec<&Builder> = crew
        .builders
        .iter()
        .filter(|b| b.at_work() && !builders.iter().any(|(_, shown)| shown.thread == b.thread))
        .collect();
    if missing.is_empty() {
        return;
    }
    let Some(looks) = looks else {
        commands.init_resource::<BuilderLooks>();
        return;
    };
    let Some(from) = home(&spark, &player) else {
        return;
    };
    let layer = RenderLayers::layer(CLAUDE_LAYER);
    for builder in missing {
        let body = materials.add(StandardMaterial {
            base_color: CLAUDE_ORANGE,
            emissive: LinearRgba::from(CLAUDE_ORANGE) * 0.6,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        commands
            .spawn((
                Name::new(format!("Builder of thread {}", builder.thread)),
                ClaudeBuilder {
                    thread: builder.thread,
                    body: body.clone(),
                },
                Transform::from_translation(from).with_scale(Vec3::splat(0.2)),
                Visibility::default(),
                DespawnOnExit(GameState::Game),
            ))
            .with_children(|parts| {
                parts.spawn((
                    Mesh3d(looks.body.clone()),
                    MeshMaterial3d(body),
                    NotShadowCaster,
                    layer.clone(),
                ));
                // its eyes on its front (-z), side by side
                for side in [-1.0, 1.0] {
                    let at = Vec3::new(side * BODY_SIZE / 4.5, BODY_SIZE / 8.0, -BODY_SIZE / 2.0);
                    parts.spawn((
                        Mesh3d(looks.eye.clone()),
                        MeshMaterial3d(looks.eyes.clone()),
                        Transform::from_translation(at),
                        NotShadowCaster,
                        layer.clone(),
                    ));
                }
            });
    }
}

/// Where a builder goes: over where its agent works, beside the spark until it worked
/// anywhere, back to the spark once its agent ended. `index` spreads those that wait.
fn destination(builder: &Builder, index: usize, home: Vec3, t: f32) -> Vec3 {
    let hover = Vec3::Y * (0.12 * (t * 1.7 + index as f32).sin());
    match (builder.at_work(), builder.task) {
        (false, _) => home,
        (true, None) => {
            let angle = index as f32 * 2.4;
            home + Vec3::new(angle.cos(), 0.0, angle.sin()) * WAITING_RING + Vec3::Y * 0.35 + hover
        }
        (true, Some(task)) if task.kind == ActivityKind::Build => {
            task.at + Vec3::Y * HOVER_BUILD + hover
        }
        (true, Some(task)) => task.at + Vec3::Y * HOVER + hover,
    }
}

/// Flies the builders where they go, turned toward where they look, and fades those going home.
#[allow(clippy::type_complexity)]
pub(super) fn fly_builders(
    crew: Res<Crew>,
    time: Res<Time>,
    spark: Query<&Transform, (With<ClaudeSpark>, Without<ClaudeBuilder>)>,
    player: Query<&Transform, (With<CurrentPlayerMarker>, Without<ClaudeBuilder>)>,
    mut builders: Query<(&ClaudeBuilder, &mut Transform)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let from = spark
        .single()
        .or_else(|_| player.single())
        .ok()
        .map(|transform| transform.translation);
    let Some(from) = from else {
        return;
    };
    let (dt, t) = (time.delta_secs(), time.elapsed_secs());
    for (shown, mut transform) in &mut builders {
        let Some((index, builder)) = crew
            .builders
            .iter()
            .enumerate()
            .find(|(_, b)| b.thread == shown.thread)
        else {
            continue;
        };
        let to = destination(builder, index, from, t);
        let was = transform.translation;
        transform.translation = fly(was, to, dt);
        // it faces the player once it hovers where it goes, else the way it flies
        let toward = match transform.translation.distance(to) < ARRIVED {
            true => from - transform.translation,
            false => transform.translation - was,
        };
        if let Some(way) = toward.xz().try_normalize() {
            let facing = Quat::from_rotation_y(f32::atan2(-way.x, -way.y));
            let turn = 1.0 - (-TURN_EASE * dt).exp();
            transform.rotation = transform.rotation.slerp(facing, turn);
        }
        // it grows as it leaves the spark, and shrinks and fades on its way back
        let size = (transform.scale.x + dt * 2.0).min(1.0) * builder.shown().max(0.05);
        transform.scale = Vec3::splat(size.max(0.05));
        let alpha = builder.shown();
        if materials
            .get(&shown.body)
            .is_some_and(|body| body.base_color.alpha() != alpha)
        {
            if let Some(mut body) = materials.get_mut(&shown.body) {
                body.base_color.set_alpha(alpha);
            }
        }
    }
}

/// Keeps a name over the head of each builder the camera sees, as faded as the builder, and
/// takes away those of the builders gone.
#[allow(clippy::too_many_arguments)]
pub(super) fn name_builders(
    builders: Query<(Entity, &ClaudeBuilder, &GlobalTransform)>,
    mut names: Query<(Entity, &BuilderName, &mut Node, &mut Visibility)>,
    mut colours: Query<&mut TextColor>,
    camera: Query<(&Camera, &GlobalTransform), With<CameraController>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    materials: Res<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for (entity, name, _, _) in &names {
        if !builders.contains(name.builder) {
            commands.entity(entity).despawn();
        }
    }
    for (builder, _, _) in &builders {
        if !names.iter().any(|(_, name, _, _)| name.builder == builder) {
            spawn_name(&mut commands, builder, &assets);
        }
    }
    let Ok((camera, eye)) = camera.single() else {
        return;
    };
    let viewport = camera.logical_viewport_size().unwrap_or_default();
    let window = windows.single().map_or(viewport, |window| {
        Vec2::new(window.width(), window.height())
    });
    for (_, name, mut node, mut visibility) in &mut names {
        let Ok((_, shown, body)) = builders.get(name.builder) else {
            continue;
        };
        let head = body.translation() + Vec3::Y * NAME_ABOVE * body.scale().y;
        let Ok(at) = camera.world_to_viewport(eye, head) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let at = to_window(at, viewport, window) / ui_scale.0;
        // a name that would leave the window hides, as its builder goes off the screen
        let screen = window / ui_scale.0;
        let half = NAME_WIDTH / 2.0;
        let inside = (half..=screen.x - half).contains(&at.x)
            && (theme::font_s() * 2.0..=screen.y).contains(&at.y);
        if !inside {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        visibility.set_if_neq(Visibility::Inherited);
        node.left = px(at.x - NAME_WIDTH / 2.0);
        node.bottom = px(screen.y - at.y);
        let alpha = materials
            .get(&shown.body)
            .map_or(1.0, |body| body.base_color.alpha());
        if let Ok(mut colour) = colours.get_mut(name.text) {
            if colour.0.alpha() != alpha {
                colour.0 = CLAUDE_ORANGE.with_alpha(alpha);
            }
        }
    }
}

/// Spawns the name of `builder`, hidden until `name_builders` places it.
fn spawn_name(commands: &mut Commands, builder: Entity, assets: &AssetServer) {
    let root = commands
        .spawn((
            Name::new("Builder name"),
            Node {
                position_type: PositionType::Absolute,
                width: px(NAME_WIDTH),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            // under every screen and menu: it belongs to the world
            GlobalZIndex(-10),
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();
    // a dark plate under the name, as over the players: the name reads over any sky
    let plate = commands
        .spawn((
            Node {
                padding: UiRect::axes(px(theme::space_xs()), px(1.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.85)),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let text = commands
        .spawn((
            super::text(
                tr("claude.name"),
                assets.load(FONT_PATH),
                theme::font_s(),
                CLAUDE_ORANGE,
            ),
            Pickable::IGNORE,
            ChildOf(plate),
        ))
        .id();
    commands.entity(root).insert(BuilderName { builder, text });
}

/// Raises a beam over the site of each agent at work, and lets those of the others fade.
pub(super) fn show_beams(
    crew: Res<Crew>,
    time: Res<Time>,
    looks: Option<Res<BuilderLooks>>,
    mut beams: Query<(Entity, &mut BuilderBeam, &mut Transform)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let step = time.delta_secs() / BEAM_FADE_SECONDS;
    for (entity, mut beam, mut transform) in &mut beams {
        let site = crew.builder(beam.thread).and_then(Builder::working_site);
        let shown = match site {
            Some(site) => {
                *transform = beam_transform(site);
                (beam.shown + step).min(1.0)
            }
            None => beam.shown - step,
        };
        if shown <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        if shown != beam.shown {
            beam.shown = shown;
            if let Some(mut material) = materials.get_mut(&beam.material) {
                *material = glow(CLAUDE_ORANGE, BEAM_STRENGTH * shown);
            }
        }
    }
    let Some(looks) = looks else {
        return;
    };
    for builder in &crew.builders {
        let Some(site) = builder.working_site() else {
            continue;
        };
        if beams
            .iter()
            .any(|(_, beam, _)| beam.thread == builder.thread)
        {
            continue;
        }
        let material = materials.add(glow(CLAUDE_ORANGE, 0.0));
        commands.spawn((
            Name::new(format!("Beam of thread {}", builder.thread)),
            BuilderBeam {
                thread: builder.thread,
                shown: 0.0,
                material: material.clone(),
            },
            Mesh3d(looks.beam.clone()),
            MeshMaterial3d(material),
            beam_transform(site),
            NotShadowCaster,
            RenderLayers::layer(CLAUDE_LAYER),
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// The beam over the site from `lo` to `hi`: from its top, in its middle.
fn beam_transform((lo, hi): (IVec3, IVec3)) -> Transform {
    let middle = (lo.as_vec3() + hi.as_vec3() + Vec3::ONE) / 2.0;
    Transform::from_xyz(middle.x, hi.y as f32 + 1.0, middle.z).with_scale(Vec3::new(
        BEAM_WIDTH,
        BEAM_HEIGHT,
        BEAM_WIDTH,
    ))
}

/// Outlines the site of each agent at work, and draws the ray of a builder to the layer it lays.
pub(super) fn draw_sites(
    crew: Res<Crew>,
    builders: Query<(&ClaudeBuilder, &Transform)>,
    mut gizmos: Gizmos<ClaudeGizmos>,
) {
    let line = CLAUDE_ORANGE.lighter(0.1);
    for builder in &crew.builders {
        let Some((lo, hi)) = builder.working_site() else {
            continue;
        };
        let size = (hi - lo + IVec3::ONE).as_vec3();
        let middle = lo.as_vec3() + size / 2.0;
        let outline = Transform::from_translation(middle).with_scale(size + 0.02);
        gizmos.cube(outline, line.with_alpha(0.7));
        let ray = builder
            .task
            .filter(|task| task.kind == ActivityKind::Build)
            .zip(builders.iter().find(|(b, _)| b.thread == builder.thread));
        if let Some((task, (_, at))) = ray {
            gizmos.line(at.translation, task.at, line.with_alpha(0.5));
        }
    }
}
