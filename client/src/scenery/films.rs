//! The films of light of the portals of the mods: a sheet filling the opening of a portal, drawn
//! by `film.wgsl` in one of eight styles, motes of light drifting about it as its style has them
//! (sparks rising from an ember film, snow falling from a frost one...), and a low hum near a
//! standing one: a film lying flat, the glow of a jump pad, is silent, so that the pads round a
//! portal do not drown its hum.
//! Without the shaders (`ShaderQuality::Off`), the film keeps its look but for the layers seen
//! behind it and two octaves of its noise, which a software renderer draws at ease.

use bevy::asset::embedded_path;
use bevy::audio::{AudioSinkPlayback, GlobalVolume, SpatialAudioSink, Volume};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use rand::Rng;
use shared::messages::{FilmStyle, PortalFilm};

use super::{color_of, Scenery};
use crate::audio::settings::{AudioSettings, Channel};
use crate::audio::sounds::NamedSounds;
use crate::audio::weather::{ease, sink_gain};
use crate::camera::CameraController;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::{GameSet, GameState};
use crate::world::rendering::graphics::{GraphicsSettings, ShaderQuality};

/// The sound of the hum of a film, and how far it is heard, in blocks.
pub const HUM_SOUND: &str = "portal/hum";
const HUM_DISTANCE: f32 = 14.0;
/// How loud the hum is right by a film.
const HUM_VOLUME: f32 = 0.55;
/// How far from the camera a film sends out its motes, in blocks.
const MOTES_DISTANCE: f32 = 56.0;
/// The motes about a film per block of its area, and at most.
const MOTES_PER_BLOCK: f32 = 1.6;
const MOTES_MAX: usize = 48;

/// What the films are drawn with (`film.wgsl`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct FilmMaterial {
    #[uniform(0)]
    pub params: FilmParams,
}

/// The uniforms of `film.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct FilmParams {
    /// Its tint in linear RGB, and in w a number of its own that shifts its noise.
    pub color: Vec4,
    /// Its centre, and in w 1 for the full look, 0 for the light one.
    pub centre: Vec4,
    /// The axes of its width and of its height, each with its half length in w.
    pub u_axis: Vec4,
    pub v_axis: Vec4,
    pub style: u32,
}

impl Material for FilmMaterial {
    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("film.wgsl"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        // seen from both sides
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// The shape of a film: its centre, the axes of its width, its height and its normal (the
/// thinnest of its box), and its width and height, in blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilmShape {
    pub centre: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub normal: Vec3,
    pub size: Vec2,
}

impl FilmShape {
    /// The shape of the film of the box `min` to `max`: its normal is its thinnest axis; its
    /// height is up when it stands, along z when it lies.
    pub fn of(film: &PortalFilm) -> Self {
        let (min, max) = (film.min.min(film.max), film.min.max(film.max));
        let size = max - min;
        let (u, v, normal) = if size.y <= size.x && size.y <= size.z {
            (Vec3::X, Vec3::Z, Vec3::NEG_Y)
        } else if size.x <= size.z {
            (Vec3::Z, Vec3::Y, Vec3::NEG_X)
        } else {
            (Vec3::X, Vec3::Y, Vec3::Z)
        };
        Self {
            centre: (min + max) / 2.0,
            u,
            v,
            normal,
            size: Vec2::new(size.dot(u), size.dot(v)).max(Vec2::splat(0.05)),
        }
    }

    /// The turn that lays a rectangle of the plane XY (its normal +Z) on the film.
    pub fn rotation(&self) -> Quat {
        Quat::from_mat3(&Mat3::from_cols(self.u, self.v, self.u.cross(self.v)))
    }
}

/// A film drawn: its id, and what it was drawn from.
#[derive(Component, Debug)]
pub struct FilmSheet {
    pub id: String,
    pub film: PortalFilm,
    pub shape: FilmShape,
    /// The time until its next mote, in seconds.
    next_mote: f32,
    /// The motes about it now.
    motes: usize,
}

/// A mote of light drifting about the film `film`.
#[derive(Component, Debug)]
pub struct FilmMote {
    film: Entity,
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
    style: FilmStyle,
    seed: f32,
}

/// The hum of a film, its volume eased toward its target.
#[derive(Component, Debug)]
pub struct FilmHum {
    film: Entity,
    volume: f32,
}

/// The mesh and the material of the motes, one per colour of film.
#[derive(Resource, Default)]
struct MoteLooks {
    mesh: Option<Handle<Mesh>>,
    glow: Option<Handle<Image>>,
    materials: std::collections::HashMap<u32, Handle<StandardMaterial>>,
}

pub fn plugin(app: &mut App) {
    embed_shader!(app, "film.wgsl");
    app.add_plugins(MaterialPlugin::<FilmMaterial>::default())
        .init_resource::<MoteLooks>()
        .add_systems(
            Update,
            (
                sync_films,
                follow_shader_quality,
                (send_motes, drift_motes).chain(),
                hum,
            )
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

/// The parameters of the film `film` of shape `shape`, `full` with the shaders on.
fn params(film: &PortalFilm, shape: &FilmShape, full: bool) -> FilmParams {
    let seed = (film.min.x * 0.37 + film.min.y * 0.11 + film.min.z * 0.53)
        .fract()
        .abs();
    FilmParams {
        color: LinearRgba::from(color_of(film.color))
            .to_vec3()
            .extend(seed),
        centre: shape.centre.extend(if full { 1.0 } else { 0.0 }),
        u_axis: shape.u.extend(shape.size.x / 2.0),
        v_axis: shape.v.extend(shape.size.y / 2.0),
        style: film.style.index(),
    }
}

/// Draws the films of the scenery: a new one or one changed, and takes away those gone, with
/// their motes and hum.
pub fn sync_films(
    mut commands: Commands,
    scenery: Res<Scenery>,
    sheets: Query<(Entity, &FilmSheet)>,
    motes: Query<(Entity, &FilmMote)>,
    hums: Query<(Entity, &FilmHum)>,
    graphics: Option<Res<GraphicsSettings>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<FilmMaterial>>,
) {
    if !scenery.is_changed() {
        return;
    }
    let full = graphics.is_none_or(|graphics| graphics.shaders != ShaderQuality::Off);
    let mut kept = std::collections::HashSet::new();
    for (entity, sheet) in &sheets {
        if scenery.films.get(&sheet.id) == Some(&sheet.film) {
            kept.insert(sheet.id.clone());
            continue;
        }
        commands.entity(entity).despawn();
        for (mote, of) in &motes {
            if of.film == entity {
                commands.entity(mote).despawn();
            }
        }
        for (hum, of) in &hums {
            if of.film == entity {
                commands.entity(hum).despawn();
            }
        }
    }
    for (id, film) in &scenery.films {
        if kept.contains(id) {
            continue;
        }
        let shape = FilmShape::of(film);
        let material = FilmMaterial {
            params: params(film, &shape, full),
        };
        commands.spawn((
            FilmSheet {
                id: id.clone(),
                film: film.clone(),
                shape,
                next_mote: 0.0,
                motes: 0,
            },
            Mesh3d(meshes.add(Rectangle::new(shape.size.x, shape.size.y))),
            MeshMaterial3d(materials.add(material)),
            Transform::from_translation(shape.centre).with_rotation(shape.rotation()),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Gives the films their light look when the shaders are turned off, and their full one back.
fn follow_shader_quality(
    graphics: Option<Res<GraphicsSettings>>,
    sheets: Query<(&FilmSheet, &MeshMaterial3d<FilmMaterial>)>,
    mut materials: ResMut<Assets<FilmMaterial>>,
) {
    let Some(graphics) = graphics.filter(|graphics| graphics.is_changed()) else {
        return;
    };
    let full = graphics.shaders != ShaderQuality::Off;
    for (sheet, material) in &sheets {
        let wanted = params(&sheet.film, &sheet.shape, full);
        if materials.get(material).is_some_and(|m| m.params != wanted) {
            if let Some(mut material) = materials.get_mut(material) {
                material.params = wanted;
            }
        }
    }
}

/// How a mote of `style` moves, from a random `seed` from 0 to 1, in blocks per second along
/// the film's width, height and normal: sparks rise from embers, snow falls from frost, spores
/// and coins float up, stars fall into the abyss, storm sparks dart.
pub fn mote_drift(style: FilmStyle, seed: Vec3) -> Vec3 {
    let s = seed * 2.0 - Vec3::ONE;
    match style {
        FilmStyle::Ember => Vec3::new(s.x * 0.25, 1.0 + seed.y * 0.9, s.z * 0.35),
        FilmStyle::Frost => Vec3::new(s.x * 0.3, -0.35 - seed.y * 0.3, s.z * 0.2),
        FilmStyle::Aurora => Vec3::new(s.x * 0.2, 0.3 + seed.y * 0.3, s.z * 0.15),
        FilmStyle::Verdant => Vec3::new(0.35 + s.x * 0.2, 0.25 + seed.y * 0.35, s.z * 0.3),
        FilmStyle::Prism => Vec3::new(s.x * 0.6, s.y * 0.6, s.z * 0.6),
        FilmStyle::Abyss => Vec3::new(s.x * 0.15, s.y * 0.15, -0.4 - seed.z * 0.3),
        FilmStyle::Storm => Vec3::new(s.x * 1.4, s.y * 1.4, s.z * 0.6),
        FilmStyle::Gold => Vec3::new(s.x * 0.2, 0.45 + seed.y * 0.35, s.z * 0.2),
    }
}

/// The colour of a mote of a film of `color`, lighter.
fn mote_colour(color: u32, style: FilmStyle) -> LinearRgba {
    let base = LinearRgba::from(color_of(color));
    let white = match style {
        FilmStyle::Frost | FilmStyle::Gold | FilmStyle::Prism => 0.55,
        _ => 0.3,
    };
    let lit = base.to_vec3().lerp(Vec3::ONE, white) * 2.5;
    LinearRgba::rgb(lit.x, lit.y, lit.z)
}

/// The image of a mote: a soft round glow, white.
pub(crate) fn glow_image() -> Image {
    const SIDE: usize = 32;
    let mut data = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIDE as f32 * 2.0 - Vec2::ONE;
            let r = d.length();
            let a = ((1.0 - r).max(0.0).powf(2.2) + 0.9 * (1.0 - r * 4.0).max(0.0)).min(1.0);
            let v = (a * 255.0) as u8;
            data.extend_from_slice(&[255, 255, 255, v]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// Sends out the motes of the films near the camera, in the box about each.
#[allow(clippy::too_many_arguments)]
fn send_motes(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut sheets: Query<(Entity, &mut FilmSheet)>,
    mut looks: ResMut<MoteLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let eye = camera.translation();
    let mut rng = rand::thread_rng();
    for (entity, mut sheet) in &mut sheets {
        let shape = sheet.shape;
        if eye.distance(shape.centre) > MOTES_DISTANCE + shape.size.max_element() {
            continue;
        }
        let most = ((shape.size.x * shape.size.y * MOTES_PER_BLOCK) as usize).clamp(6, MOTES_MAX);
        sheet.next_mote -= time.delta_secs();
        if sheet.next_mote > 0.0 || sheet.motes >= most {
            continue;
        }
        let life = rng.gen_range(1.6..3.4);
        sheet.next_mote = life / most as f32;
        sheet.motes += 1;
        let style = sheet.film.style;
        let mesh = looks
            .mesh
            .get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0)))
            .clone();
        let glow = looks
            .glow
            .get_or_insert_with(|| images.add(glow_image()))
            .clone();
        let material = looks
            .materials
            .entry(sheet.film.color ^ ((style.index()) << 24))
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::BLACK,
                    emissive: mote_colour(sheet.film.color, style),
                    emissive_texture: Some(glow.clone()),
                    base_color_texture: Some(glow),
                    unlit: true,
                    alpha_mode: AlphaMode::Add,
                    fog_enabled: false,
                    ..default()
                })
            })
            .clone();
        let along = Vec2::new(rng.gen_range(-0.5..0.5), rng.gen_range(-0.5..0.5)) * shape.size;
        let off = rng.gen_range(-0.7..0.7);
        let at = shape.centre + shape.u * along.x + shape.v * along.y + shape.normal * off;
        let drift = mote_drift(style, Vec3::new(rng.gen(), rng.gen(), rng.gen()));
        let velocity = shape.u * drift.x + Vec3::Y * drift.y + shape.normal * drift.z;
        let size = rng.gen_range(0.08..0.2);
        commands.spawn((
            FilmMote {
                film: entity,
                velocity,
                age: 0.0,
                life,
                size,
                style,
                seed: rng.gen(),
            },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(at).with_scale(Vec3::splat(0.0)),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Moves the motes, turned to the camera, swelling in and out of their life, and takes away those
/// at its end.
fn drift_motes(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut motes: Query<(Entity, &mut FilmMote, &mut Transform)>,
    mut sheets: Query<&mut FilmSheet>,
) {
    let turn = camera.single().map(GlobalTransform::rotation).ok();
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    for (entity, mut mote, mut transform) in &mut motes {
        mote.age += dt;
        if mote.age >= mote.life {
            commands.entity(entity).despawn();
            if let Ok(mut sheet) = sheets.get_mut(mote.film) {
                sheet.motes = sheet.motes.saturating_sub(1);
            }
            continue;
        }
        let sway = match mote.style {
            FilmStyle::Ember | FilmStyle::Verdant | FilmStyle::Frost => {
                Vec3::new(
                    (t * 2.0 + mote.seed * 20.0).sin(),
                    0.0,
                    (t * 1.7 + mote.seed * 9.0).cos(),
                ) * 0.25
            }
            _ => Vec3::ZERO,
        };
        transform.translation += (mote.velocity + sway) * dt;
        let k = mote.age / mote.life;
        let twinkle = match mote.style {
            FilmStyle::Gold | FilmStyle::Prism | FilmStyle::Storm => {
                0.6 + 0.4 * (t * 9.0 + mote.seed * 30.0).sin()
            }
            _ => 1.0,
        };
        let swell = (k * 6.0).min(1.0) * (1.0 - k).powf(0.7);
        transform.scale = Vec3::splat(mote.size * swell * twinkle);
        if let Some(turn) = turn {
            transform.rotation = turn;
        }
    }
}

/// The volume of the hum of a film whose nearest point is `distance` blocks from the ears.
pub fn hum_volume(distance: f32) -> f32 {
    let k = (1.0 - distance / HUM_DISTANCE).clamp(0.0, 1.0);
    HUM_VOLUME * k * k
}

/// Whether a film of shape `shape` hums: one standing, not one lying flat.
fn is_humming_kind(shape: &FilmShape) -> bool {
    shape.normal.y == 0.0
}

/// The nearest point of `shape` to `at`.
fn nearest_point(shape: &FilmShape, at: Vec3) -> Vec3 {
    let rel = at - shape.centre;
    let half = shape.size / 2.0;
    shape.centre
        + shape.u * rel.dot(shape.u).clamp(-half.x, half.x)
        + shape.v * rel.dot(shape.v).clamp(-half.y, half.y)
}

/// Hums near each film: a loop from its nearest point, louder as the ears come near, which
/// starts when they come within hearing and stops once they are gone.
#[allow(clippy::too_many_arguments)]
fn hum(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    global: Res<GlobalVolume>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    sheets: Query<(Entity, &FilmSheet)>,
    mut hums: Query<(
        Entity,
        &mut FilmHum,
        &mut Transform,
        Option<&mut SpatialAudioSink>,
    )>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let ears = camera.translation();
    let secs = time.delta_secs();
    let channel = settings.volume_of(Channel::Effects);
    for (entity, sheet) in &sheets {
        let near = nearest_point(&sheet.shape, ears);
        let target = if is_humming_kind(&sheet.shape) {
            hum_volume(near.distance(ears))
        } else {
            0.0
        };
        let found = hums.iter_mut().find(|(_, hum, _, _)| hum.film == entity);
        match found {
            Some((hum_entity, mut hum, mut transform, sink)) => {
                hum.volume = ease(hum.volume, target, secs);
                transform.translation = near;
                if hum.volume <= 0.0 && target <= 0.0 {
                    commands.entity(hum_entity).despawn();
                    continue;
                }
                if let Some(mut sink) = sink {
                    let gain = sink_gain(hum.volume, channel, *global);
                    sink.set_volume(Volume::Linear(gain));
                    if gain > 0.0 && sink.is_paused() {
                        sink.play();
                    }
                }
            }
            None if target > 0.0 => {
                let Some(source) = named.get(HUM_SOUND, &asset_server) else {
                    continue;
                };
                commands.spawn((
                    Name::new("Film hum"),
                    AudioPlayer::new(source),
                    PlaybackSettings::LOOP
                        .with_volume(Volume::Linear(0.0))
                        .with_spatial(true),
                    Transform::from_translation(near),
                    FilmHum {
                        film: entity,
                        volume: 0.0,
                    },
                    DespawnOnExit(GameState::Game),
                ));
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(min: Vec3, max: Vec3) -> PortalFilm {
        PortalFilm {
            min,
            max,
            color: 0x9B5CFF,
            style: FilmStyle::Aurora,
        }
    }

    #[test]
    fn a_film_faces_along_the_thinnest_axis_of_its_box() {
        let standing = FilmShape::of(&film(Vec3::new(0.0, 64.0, 5.0), Vec3::new(4.0, 69.0, 5.2)));
        assert_eq!(standing.normal.abs(), Vec3::Z);
        assert_eq!(standing.size, Vec2::new(4.0, 5.0));
        assert_eq!(standing.v, Vec3::Y, "its height is up");
        let across = FilmShape::of(&film(Vec3::new(2.0, 64.0, 0.0), Vec3::new(2.5, 70.0, 3.0)));
        assert_eq!(across.normal.abs(), Vec3::X);
        assert_eq!(across.size, Vec2::new(3.0, 6.0));
        let lying = FilmShape::of(&film(Vec3::ZERO, Vec3::new(3.0, 0.1, 3.0)));
        assert_eq!(lying.normal.abs(), Vec3::Y);
        // the rectangle of the plane XY lands on the film
        let turned = standing.rotation() * Vec3::Z;
        assert!(turned.abs().abs_diff_eq(Vec3::Z, 1e-5));
    }

    #[test]
    fn sparks_rise_from_embers_and_snow_falls_from_frost() {
        for seed in [Vec3::ZERO, Vec3::splat(0.5), Vec3::ONE] {
            assert!(mote_drift(FilmStyle::Ember, seed).y > 0.5);
            assert!(mote_drift(FilmStyle::Frost, seed).y < 0.0);
            assert!(mote_drift(FilmStyle::Gold, seed).y > 0.0);
        }
    }

    #[test]
    fn the_hum_is_heard_near_a_film_only() {
        assert!(hum_volume(0.0) > hum_volume(5.0));
        assert!(hum_volume(5.0) > 0.0);
        assert_eq!(hum_volume(HUM_DISTANCE + 1.0), 0.0);
        // a portal hums, the pad lying before it does not
        let portal = FilmShape::of(&film(Vec3::new(0.0, 64.0, 5.0), Vec3::new(4.0, 69.0, 5.2)));
        let pad = FilmShape::of(&film(Vec3::ZERO, Vec3::new(3.0, 0.1, 3.0)));
        assert!(is_humming_kind(&portal));
        assert!(!is_humming_kind(&pad));
    }
}
