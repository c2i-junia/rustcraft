//! The natural disasters as a client sees them (`docs/rfcs/disasters.md`): it mirrors those the
//! server tells of (`DisasterMsg`) into `ClientWorldMap::blocks` (whose fields the movement
//! prediction reads) and draws them: the blocks they throw (`debris`), their volumes (`volumes`:
//! the funnel, the column of ash), the darkened sky and the rain of a tornado's storm, the rumble
//! of the camera, the bar of the nearest one, and their sounds.

pub mod debris;
pub mod sound;
pub mod tsunami;
pub mod volumes;

use bevy::prelude::*;
use shared::features::FeatureCodec;
use shared::messages::{BossBarColour, LangText, ModBossBarView};
use shared::world::disasters::net::{DisasterMsg, DISASTERS_FEATURE};
use shared::world::disasters::{
    eruption, tornado, ActiveDisaster, DisasterId, DisasterKind, DisasterSpec, Phase,
};

use crate::camera::ViewSettings;
use crate::network::IncomingFeatureMessage;
use crate::player::interpolation::RemoteClock;
use crate::state::{GameSet, GameState};
use crate::ui::hud::boss::ModBossBar;
use crate::world::tnt::CameraShake;
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

/// How long a disaster's volumes and sky take to fade once it ends, in seconds.
const FADE_SECS: f32 = 5.0;

/// A disaster the client knows of.
pub struct Shown {
    pub disaster: ActiveDisaster,
    /// From 1 while it runs to 0 once faded after its end.
    pub presence: f32,
    pub ended: bool,
}

impl Shown {
    pub fn spec(&self) -> &DisasterSpec {
        &self.disaster.spec
    }
}

/// The disasters the client knows of, and the server's tick drawn this frame.
#[derive(Resource, Default)]
pub struct ClientDisasters {
    pub shown: Vec<Shown>,
    /// The server's real-time tick drawn now (`RemoteClock::render_tick`), with its fraction.
    pub tick: Option<f64>,
}

impl ClientDisasters {
    /// The seconds since `spec` started, as drawn now.
    pub fn seconds(&self, spec: &DisasterSpec) -> Option<f32> {
        self.tick.map(|tick| spec.seconds_at(tick))
    }
}

pub fn disasters_plugin(app: &mut App) {
    app.init_resource::<ClientDisasters>()
        .init_resource::<debris::Flights>()
        .add_plugins((
            volumes::volumes_plugin,
            sound::disaster_sound_plugin,
            tsunami::tsunami_plugin,
        ))
        .add_systems(OnExit(GameState::Game), forget_disasters)
        .add_systems(
            Update,
            (
                receive_disasters,
                read_the_clock,
                tsunami::run_tsunamis,
                debris::fly_debris,
                local_sky,
                rumble,
                disaster_bar,
            )
                .chain()
                .after(GameSet::UiMode)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game)),
        );
}

fn forget_disasters(
    mut disasters: ResMut<ClientDisasters>,
    mut flights: ResMut<debris::Flights>,
    mut commands: Commands,
) {
    disasters.shown.clear();
    disasters.tick = None;
    flights.clear(&mut commands);
}

/// Reads what the server tells of the disasters.
fn receive_disasters(
    mut news: MessageReader<IncomingFeatureMessage>,
    mut disasters: ResMut<ClientDisasters>,
    mut flights: ResMut<debris::Flights>,
    mut world_map: ResMut<ClientWorldMap>,
    mut tsunamis: ResMut<tsunami::TsunamiInbox>,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != DISASTERS_FEATURE {
            continue;
        }
        let msg = match DisasterMsg::decode(msg) {
            Ok(msg) => msg,
            Err(err) => {
                debug!("{err}");
                continue;
            }
        };
        match msg {
            DisasterMsg::Begin(spec) => {
                disasters.shown.retain(|shown| shown.spec().id != spec.id);
                disasters.shown.push(Shown {
                    disaster: ActiveDisaster::new(spec),
                    presence: 1.0,
                    ended: false,
                });
                world_map.blocks.disasters.insert(spec);
            }
            DisasterMsg::End { id, .. } => {
                if let Some(shown) = disasters.shown.iter_mut().find(|s| s.spec().id == id) {
                    shown.ended = true;
                }
                world_map.blocks.disasters.remove(id);
            }
            DisasterMsg::Debris(launches) => flights.add(launches),
            DisasterMsg::TsunamiBed { id, sea_level, bed } => {
                tsunamis.beds.push((id, sea_level, bed));
            }
            DisasterMsg::TsunamiKeyframe { id, tick, depth } => {
                tsunamis.keyframes.push((id, tick, depth));
            }
        }
    }
}

/// Reads the server's tick drawn this frame, and fades the disasters that ended.
pub(crate) fn read_the_clock(
    clock: Res<RemoteClock>,
    time: Res<Time<Real>>,
    mut disasters: ResMut<ClientDisasters>,
) {
    disasters.tick = clock.render_tick(time.elapsed_secs_f64());
    let dt = time.delta_secs();
    for shown in &mut disasters.shown {
        if shown.ended {
            shown.presence = (shown.presence - dt / FADE_SECS).max(0.0);
        }
    }
    disasters
        .shown
        .retain(|shown| !shown.ended || shown.presence > 0.0);
}

/// How much of a tornado's storm covers a point `distance` blocks from its funnel: the rain,
/// the darkness and the thunder of its supercell, which reach farther than its wind.
fn storm_cover(spec: &DisasterSpec, seconds: f32, distance: f32) -> f32 {
    let build = storm_build(spec, seconds);
    let reach = 160.0 + 30.0 * f32::from(spec.power);
    build * (1.0 - smoothstep(reach * 0.6, reach * 1.4, distance))
}

/// How far a tornado's storm has built `seconds` after it began, from 0 to 1: it gathers through
/// the omen and thins once the funnel ropes out.
fn storm_build(spec: &DisasterSpec, seconds: f32) -> f32 {
    match spec.phase_at(seconds) {
        Some((Phase::Omen, progress)) => progress,
        Some((Phase::Rise | Phase::Peak, _)) => 1.0,
        Some((Phase::Wane, progress)) => 1.0 - 0.3 * progress,
        Some((Phase::Scar, progress)) => 0.7 * (1.0 - progress),
        None => 0.0,
    }
}

/// How dark the ash of an eruption makes the sky over a point `distance` blocks from its vent.
fn ash_cover(spec: &DisasterSpec, seconds: f32, distance: f32) -> f32 {
    let (_, strength) = eruption::column(spec, seconds);
    let reach = eruption::Cone::of(spec).ash_radius() * 2.5;
    strength * (1.0 - smoothstep(reach * 0.5, reach * 1.3, distance))
}

/// A disaster of `kind` and `power` begun at the server's tick 0, for the tests.
#[cfg(test)]
pub(crate) fn test_spec(kind: DisasterKind, power: u8) -> DisasterSpec {
    DisasterSpec {
        id: DisasterId(1),
        kind,
        seed: 7,
        origin: IVec3::new(0, 64, 0),
        heading: Vec2::X,
        power,
        start_tick: 0,
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The eye of the player's camera.
fn eye(camera: &Query<&GlobalTransform, With<crate::camera::CameraController>>) -> Option<Vec3> {
    camera.iter().next().map(GlobalTransform::translation)
}

/// Darkens the sky and brings the rain of a tornado's storm over the camera, the ash of an
/// eruption: the world's weather is left as the server set it (`ClientWeather::local`).
pub(crate) fn local_sky(
    disasters: Res<ClientDisasters>,
    cameras: Query<
        (&GlobalTransform, Has<crate::camera::CameraController>),
        (With<Camera3d>, Without<crate::portal::PortalCamera>),
    >,
    mut weather: ResMut<ClientWeather>,
) {
    // the player's camera, or the camera of a picture taken away from the player
    let eye = cameras
        .iter()
        .max_by_key(|(_, player)| *player)
        .map(|(eye, _)| eye.translation());
    let Some(eye) = eye else {
        return;
    };
    let mut storm: f32 = 0.0;
    let mut ash: f32 = 0.0;
    for shown in &disasters.shown {
        let Some(seconds) = disasters.seconds(shown.spec()) else {
            continue;
        };
        let distance = shown.disaster.centre(seconds).distance(eye.xz());
        match shown.spec().kind {
            DisasterKind::Tornado => {
                storm = storm.max(storm_cover(shown.spec(), seconds, distance) * shown.presence);
            }
            DisasterKind::Eruption => {
                ash = ash.max(ash_cover(shown.spec(), seconds, distance) * shown.presence);
            }
            DisasterKind::Tsunami => {}
        }
    }
    if weather.local != storm || weather.local_ash != ash {
        weather.local = storm;
        weather.local_ash = ash;
    }
}

/// Shakes the camera while a disaster rumbles near: the funnel's roar, the eruption's quakes,
/// the wave's crash. A quarter as much with reduced motion.
fn rumble(
    disasters: Res<ClientDisasters>,
    camera: Query<&GlobalTransform, With<crate::camera::CameraController>>,
    settings: Option<Res<ViewSettings>>,
    mut shake: ResMut<CameraShake>,
) {
    let Some(eye) = eye(&camera) else {
        return;
    };
    let mut trauma: f32 = 0.0;
    for shown in disasters.shown.iter().filter(|shown| !shown.ended) {
        let Some(seconds) = disasters.seconds(shown.spec()) else {
            continue;
        };
        let spec = shown.spec();
        let distance = shown.disaster.centre(seconds).distance(eye.xz());
        let near = match spec.kind {
            DisasterKind::Tornado => {
                let (strength, _) = tornado::strength(spec, seconds);
                let reach = tornado::core_radius(spec) * 10.0;
                strength * (1.0 - smoothstep(0.0, reach, distance)) * 0.75
            }
            DisasterKind::Eruption => {
                let (_, strength) = eruption::column(spec, seconds);
                let quake = match spec.phase_at(seconds) {
                    // the ground trembles before it breaks, and heaves at the opening
                    Some((Phase::Omen, progress)) => 0.25 * progress,
                    Some((Phase::Rise, progress)) if progress < 0.06 => 1.0,
                    _ => strength * 0.5,
                };
                let reach = eruption::Cone::of(spec).base_radius * 6.0;
                quake * (1.0 - smoothstep(0.0, reach, distance))
            }
            DisasterKind::Tsunami => 0.0,
        };
        trauma = trauma.max(near);
    }
    if settings.is_some_and(|settings| settings.reduce_motion) {
        trauma *= 0.25;
    }
    if trauma > shake.trauma {
        shake.trauma = trauma.min(1.0);
    }
}

/// Shows the nearest running disaster in the boss bar, its time run as the gauge, unless a mod
/// shows one of its own.
fn disaster_bar(
    disasters: Res<ClientDisasters>,
    camera: Query<&GlobalTransform, With<crate::camera::CameraController>>,
    mut bar: ResMut<ModBossBar>,
    mut ours: Local<Option<DisasterId>>,
) {
    let mods_bar = bar.0.is_some() && ours.is_none();
    if mods_bar {
        return;
    }
    let eye = eye(&camera).unwrap_or_default();
    let nearest = disasters
        .shown
        .iter()
        .filter(|shown| !shown.ended)
        .filter_map(|shown| {
            let seconds = disasters.seconds(shown.spec())?;
            let distance = shown.disaster.centre(seconds).distance(eye.xz());
            Some((distance, seconds, shown))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, seconds, shown)) = nearest else {
        if ours.take().is_some() {
            bar.0 = None;
        }
        return;
    };
    let spec = shown.spec();
    let view = ModBossBarView {
        title: LangText {
            key: format!("disaster.bar.{}", spec.kind.name()),
            args: vec![spec.power.to_string()],
        },
        fraction: (1.0 - seconds / spec.total()).clamp(0.0, 1.0),
        colour: match spec.kind {
            DisasterKind::Eruption => BossBarColour::Braise,
            DisasterKind::Tsunami => BossBarColour::Givre,
            DisasterKind::Tornado => BossBarColour::Neutral,
        },
        music: false,
    };
    *ours = Some(spec.id);
    if bar.0.as_ref() != Some(&view) {
        bar.0 = Some(view);
    }
}
