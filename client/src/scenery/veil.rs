//! The veil of a portal film seen from inside: while the local player stands in the film of a
//! portal of the mods (`films`), as in the frame of an islet's portal of the lobby while it waits
//! for its game, the screen swirls in the film's colour and style (`veil.wgsl`), rising over
//! about a second, with a hum that swells with it, and fades quickly once the player steps out.
//! It stays on through a transfer, until the arrival screen covers it. The portals of the portal
//! gun are no films: crossing them shows nothing. Drawn over the world and under the interface,
//! thicker at the edges than in the middle, at every quality of the shaders (two octaves of noise
//! without them). With the motion reduced (`ViewSettings::reduce_motion`), the swirl stands still
//! and the field of view does not wobble.

use bevy::asset::embedded_path;
use bevy::audio::{AudioSinkPlayback, GlobalVolume, Volume};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use shared::messages::{FilmStyle, PortalFilm};
use shared::players::Player;

use super::color_of;
use super::films::FilmSheet;
use crate::audio::settings::{AudioSettings, Channel};
use crate::audio::sounds::NamedSounds;
use crate::audio::weather::sink_gain;
use crate::camera::ViewSettings;
use crate::player::CurrentPlayerMarker;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::{GameSet, GameState};
use crate::world::rendering::graphics::{GraphicsSettings, ShaderQuality};

/// How long the veil takes to rise in full, and to fall away, in seconds.
pub const RISE_SECS: f32 = 1.0;
pub const FALL_SECS: f32 = 0.25;
/// How far the box of a film reaches out along its normal, each side, in blocks: a film is a
/// sheet, the player's box is in it once it touches it.
const FILM_DEPTH: f32 = 0.3;
/// How loud the hum is with the veil in full, and its pitch from none to full.
const HUM_VOLUME: f32 = 0.6;
const HUM_PITCH: (f32, f32) = (0.8, 1.15);
/// How much the field of view swells and shrinks with the veil in full, as a share of it, and
/// how fast, in radians a second.
const WOBBLE: f32 = 0.035;
const WOBBLE_SPEED: f32 = 2.4;

/// What the veil shows: the film the player stands in, if any, and how strong it is, from 0 to
/// 1. It keeps the look of the last film as it fades.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct PortalVeil {
    pub inside: Option<PortalFilm>,
    pub look: Option<(u32, FilmStyle)>,
    pub intensity: f32,
    /// The time of the swirl, in seconds: it stands still with the motion reduced.
    pub t: f32,
}

/// The share of the field of view the veil sets this frame (`player::stance::fov_system`): 1
/// for none.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct FovWobble(pub f32);

impl Default for FovWobble {
    fn default() -> Self {
        Self(1.0)
    }
}

/// What the veil is drawn with (`veil.wgsl`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct VeilMaterial {
    #[uniform(0)]
    pub params: VeilParams,
}

/// The uniforms of `veil.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct VeilParams {
    /// The film's colour in linear RGB, and the intensity in w.
    pub color: Vec4,
    pub t: f32,
    pub style: u32,
    /// 1 for the full look, 0 for the light one (`ShaderQuality::Off`).
    pub full: f32,
    /// How far the swirl turns at the middle, in radians.
    pub swirl: f32,
}

impl UiMaterial for VeilMaterial {
    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("veil.wgsl"))
    }
}

/// The node of the veil, over the whole screen.
#[derive(Component)]
pub struct VeilScreen;

/// The hum of the veil, not placed: it is heard from inside.
#[derive(Component)]
pub struct VeilHum;

pub fn plugin(app: &mut App) {
    embed_shader!(app, "veil.wgsl");
    app.add_plugins(UiMaterialPlugin::<VeilMaterial>::default())
        .init_resource::<PortalVeil>()
        .init_resource::<FovWobble>()
        .add_systems(OnEnter(GameState::Game), spawn_veil)
        .add_systems(OnExit(GameState::Game), reset_veil)
        .add_systems(
            Update,
            (stand_in_films, draw_veil, hum_veil)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

/// The box of `film`, reaching `FILM_DEPTH` out along its normal on each side.
fn film_box(film: &PortalFilm) -> (Vec3, Vec3) {
    let (min, max) = (film.min.min(film.max), film.min.max(film.max));
    let size = max - min;
    let thin = size.min_element();
    let normal = Vec3::select(size.cmpeq(Vec3::splat(thin)), Vec3::ONE, Vec3::ZERO);
    let reach = normal * (FILM_DEPTH - thin / 2.0).max(0.0);
    (min - reach, max + reach)
}

/// The film, among `films`, that a box from `min` to `max` stands in the most: the one its box
/// overlaps over the largest volume. A film lying flat (a jump pad's glow) takes nobody.
pub fn film_stood_in<'a>(
    films: impl IntoIterator<Item = &'a PortalFilm>,
    min: Vec3,
    max: Vec3,
) -> Option<&'a PortalFilm> {
    films
        .into_iter()
        .filter(|film| {
            let size = (film.max - film.min).abs();
            // standing: its thinnest axis is across, not up
            size.y > size.x.min(size.z)
        })
        .filter_map(|film| {
            let (low, high) = film_box(film);
            let overlap = (max.min(high) - min.max(low)).max(Vec3::ZERO);
            let volume = overlap.x * overlap.y * overlap.z;
            (volume > 0.0).then_some((volume, film))
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, film)| film)
}

/// The intensity of the veil `secs` after `from`: it rises to 1 over `RISE_SECS` while the
/// player is `inside`, and falls to 0 over `FALL_SECS` otherwise.
pub fn eased_intensity(from: f32, inside: bool, secs: f32) -> f32 {
    if inside {
        (from + secs / RISE_SECS).min(1.0)
    } else {
        (from - secs / FALL_SECS).max(0.0)
    }
}

/// Finds the film the local player stands in, and moves the veil's intensity toward it.
pub fn stand_in_films(
    time: Res<Time>,
    settings: Option<Res<ViewSettings>>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    sheets: Query<&FilmSheet>,
    mut veil: ResMut<PortalVeil>,
    mut wobble: ResMut<FovWobble>,
) {
    let inside = player
        .single()
        .ok()
        .filter(|p| !p.is_dead())
        .and_then(|player| {
            let half = player.half_size();
            let (min, max) = (player.position - half, player.position + half);
            film_stood_in(sheets.iter().map(|sheet| &sheet.film), min, max).cloned()
        });
    let secs = time.delta_secs();
    let reduced = settings.is_some_and(|settings| settings.reduce_motion);
    let intensity = eased_intensity(veil.intensity, inside.is_some(), secs);
    let look = inside
        .as_ref()
        .map(|film| (film.color, film.style))
        .or(veil.look);
    let t = if reduced { veil.t } else { veil.t + secs };
    let wanted = PortalVeil {
        inside,
        look,
        intensity,
        t,
    };
    if *veil != wanted {
        *veil = wanted;
    }
    let scale = if reduced || intensity <= 0.0 {
        1.0
    } else {
        1.0 + WOBBLE * intensity * (t * WOBBLE_SPEED).sin()
    };
    if wobble.0 != scale {
        wobble.0 = scale;
    }
}

/// Spawns the veil over the screen, hidden, under the interface.
fn spawn_veil(mut commands: Commands, mut materials: ResMut<Assets<VeilMaterial>>) {
    commands.spawn((
        VeilScreen,
        Name::new("Portal veil"),
        Node {
            position_type: PositionType::Absolute,
            left: px(0.),
            top: px(0.),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        MaterialNode(materials.add(VeilMaterial {
            params: VeilParams::default(),
        })),
        // Under the HUD, even the parts of it under the rest
        GlobalZIndex(-5),
        Visibility::Hidden,
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// A new world starts with no veil.
fn reset_veil(mut veil: ResMut<PortalVeil>, mut wobble: ResMut<FovWobble>) {
    *veil = PortalVeil::default();
    *wobble = FovWobble::default();
}

/// The parameters of the veil `veil`, `full` with the shaders on.
pub fn veil_params(veil: &PortalVeil, full: bool, reduced: bool) -> VeilParams {
    let (color, style) = veil.look.unwrap_or((0xFFFFFF, FilmStyle::Abyss));
    VeilParams {
        color: LinearRgba::from(color_of(color))
            .to_vec3()
            .extend(veil.intensity),
        t: veil.t,
        style: style.index(),
        full: if full { 1.0 } else { 0.0 },
        swirl: if reduced {
            0.0
        } else {
            1.0 + 0.5 * (veil.t * 0.7).sin()
        },
    }
}

/// Shows the veil while it has some strength, drawn from its look.
fn draw_veil(
    veil: Res<PortalVeil>,
    graphics: Option<Res<GraphicsSettings>>,
    settings: Option<Res<ViewSettings>>,
    mut screens: Query<(&mut Visibility, &MaterialNode<VeilMaterial>), With<VeilScreen>>,
    mut materials: ResMut<Assets<VeilMaterial>>,
) {
    let full = graphics.is_none_or(|graphics| graphics.shaders != ShaderQuality::Off);
    let reduced = settings.is_some_and(|settings| settings.reduce_motion);
    for (mut visibility, material) in &mut screens {
        let wanted = if veil.intensity > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
        if veil.intensity <= 0.0 {
            continue;
        }
        let params = veil_params(&veil, full, reduced);
        if materials.get(material).is_some_and(|m| m.params != params) {
            if let Some(mut material) = materials.get_mut(material) {
                material.params = params;
            }
        }
    }
}

/// The hum of the portal, from inside: it swells and rises in pitch with the veil, and stops once
/// the veil is gone.
#[allow(clippy::too_many_arguments)]
fn hum_veil(
    mut commands: Commands,
    veil: Res<PortalVeil>,
    settings: Res<AudioSettings>,
    global: Res<GlobalVolume>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    mut hums: Query<(Entity, Option<&mut AudioSink>), With<VeilHum>>,
) {
    let volume = HUM_VOLUME * veil.intensity;
    let found = hums.iter_mut().next();
    match found {
        Some((entity, _)) if volume <= 0.0 => {
            commands.entity(entity).despawn();
        }
        Some((_, Some(mut sink))) => {
            let channel = settings.volume_of(Channel::Effects);
            sink.set_volume(Volume::Linear(sink_gain(volume, channel, *global)));
            sink.set_speed(HUM_PITCH.0 + (HUM_PITCH.1 - HUM_PITCH.0) * veil.intensity);
        }
        Some(_) => {}
        None if volume > 0.0 => {
            let Some(source) = named.get(super::films::HUM_SOUND, &asset_server) else {
                return;
            };
            commands.spawn((
                VeilHum,
                Name::new("Portal veil hum"),
                AudioPlayer::new(source),
                PlaybackSettings::LOOP
                    .with_volume(Volume::Linear(0.0))
                    .with_speed(HUM_PITCH.0),
                DespawnOnExit(GameState::Game),
            ));
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing_film() -> PortalFilm {
        // A gate 4 wide and 5 tall across x, thin along z
        PortalFilm {
            min: Vec3::new(-2.0, 0.0, -0.05),
            max: Vec3::new(2.0, 5.0, 0.05),
            color: 0x6A3DFF,
            style: FilmStyle::Abyss,
        }
    }

    fn player_box(at: Vec3) -> (Vec3, Vec3) {
        let half = Vec3::new(0.4, 0.9, 0.4);
        (at - half, at + half)
    }

    #[test]
    fn a_player_in_the_frame_of_a_portal_stands_in_its_film_and_not_beside_it() {
        let films = [standing_film()];
        let (min, max) = player_box(Vec3::new(0.0, 1.0, 0.2));
        assert_eq!(film_stood_in(&films, min, max), Some(&films[0]));
        // a step in front, or beside the frame
        let (min, max) = player_box(Vec3::new(0.0, 1.0, 1.2));
        assert_eq!(film_stood_in(&films, min, max), None);
        let (min, max) = player_box(Vec3::new(3.0, 1.0, 0.0));
        assert_eq!(film_stood_in(&films, min, max), None);
        // a film lying flat, a jump pad's glow, takes nobody standing on it
        let pad = PortalFilm {
            min: Vec3::new(-1.0, 0.0, -1.0),
            max: Vec3::new(1.0, 0.05, 1.0),
            ..standing_film()
        };
        let (min, max) = player_box(Vec3::new(0.0, 0.9, 0.0));
        assert_eq!(film_stood_in(&[pad], min, max), None);
    }

    #[test]
    fn the_veil_rises_over_a_second_and_falls_in_a_quarter() {
        let mut intensity = 0.0;
        for _ in 0..30 {
            intensity = eased_intensity(intensity, true, 1.0 / 60.0);
        }
        assert!((0.45..0.55).contains(&intensity), "{intensity}");
        for _ in 0..40 {
            intensity = eased_intensity(intensity, true, 1.0 / 60.0);
        }
        assert_eq!(intensity, 1.0);
        for _ in 0..16 {
            intensity = eased_intensity(intensity, false, 1.0 / 60.0);
        }
        assert_eq!(intensity, 0.0);
    }

    #[test]
    fn the_reduced_motion_stills_the_swirl() {
        let veil = PortalVeil {
            inside: None,
            look: Some((0xFF6A1A, FilmStyle::Ember)),
            intensity: 0.5,
            t: 3.0,
        };
        assert_eq!(veil_params(&veil, true, true).swirl, 0.0);
        assert!(veil_params(&veil, true, false).swirl > 0.0);
        assert_eq!(veil_params(&veil, false, false).full, 0.0);
        assert_eq!(veil_params(&veil, true, false).color.w, 0.5);
    }
}
