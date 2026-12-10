//! The disasters as a player sees them, called from the chat in a solo world: one smoke test per
//! kind. A disaster called is told to the client, which draws it with the pass of the volumes
//! (its shader made), shows it in the bar, and forgets it once stopped.

use std::sync::atomic::Ordering;

use shared::world::disasters::DisasterKind;
use web_time::Duration;

use super::game::enter_world_with;
use super::harness::{Harness, Options, SERVER};
use super::seed::GameFolder;
use crate::ui::hud::boss::ModBossBar;
use crate::world::disasters::volumes::VOLUME_VIEWS_DRAWN;
use crate::world::disasters::ClientDisasters;
use crate::world::{ClientWorldMap, ShaderQuality};

fn shown(h: &Harness, kind: DisasterKind) -> bool {
    h.world()
        .resource::<ClientDisasters>()
        .shown
        .iter()
        .any(|shown| shown.spec().kind == kind && !shown.ended)
}

/// Calls a disaster of `kind` near the player, sees it drawn and in the bar, then stops it.
fn call_and_stop(kind: DisasterKind) {
    let folder = GameFolder::new().with_seeded_world("Disasters", 1, 0, Duration::ZERO);
    let mut h = enter_world_with(
        folder,
        "Disasters",
        Options {
            shaders: Some(ShaderQuality::Low),
            count_volume_views: true,
            ..Options::default()
        },
    );
    h.command(&format!("/disaster {} 2 60", kind.name()));
    h.wait_until("the disaster told to the client", SERVER, |w| {
        w.resource::<ClientDisasters>()
            .shown
            .iter()
            .any(|shown| shown.spec().kind == kind)
    });
    assert!(shown(&h, kind));
    // the prediction of the player's movement knows of it
    assert!(!h
        .world()
        .resource::<ClientWorldMap>()
        .blocks
        .disasters
        .is_empty());
    h.wait_until("the disaster in the bar", SERVER, |w| {
        w.resource::<ModBossBar>()
            .0
            .as_ref()
            .is_some_and(|bar| bar.title.key == format!("disaster.bar.{}", kind.name()))
    });
    h.wait_until("its volumes drawn", SERVER, |_| {
        VOLUME_VIEWS_DRAWN.load(Ordering::Relaxed) > 0
    });

    h.command("/disaster stop");
    h.wait_until("the disaster ended", SERVER, |w| {
        w.resource::<ClientWorldMap>().blocks.disasters.is_empty()
    });
    h.wait_until("the disaster faded and forgotten", SERVER, |w| {
        w.resource::<ClientDisasters>().shown.is_empty() && w.resource::<ModBossBar>().0.is_none()
    });
    h.wait_until("nothing left to draw", SERVER, |_| {
        VOLUME_VIEWS_DRAWN.load(Ordering::Relaxed) == 0
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_tornado_called_from_the_chat_is_drawn_shown_and_forgotten_once_stopped() {
    call_and_stop(DisasterKind::Tornado);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn an_eruption_called_from_the_chat_is_drawn_shown_and_forgotten_once_stopped() {
    call_and_stop(DisasterKind::Eruption);
}

/// The server's tick and the local sky the pictures are taken at, whatever the clocks.
#[derive(bevy::prelude::Resource, Clone, Copy)]
struct Held {
    tick: f64,
    storm: f32,
    ash: f32,
}

fn hold_the_tick(
    held: bevy::prelude::Res<Held>,
    mut disasters: bevy::prelude::ResMut<ClientDisasters>,
) {
    disasters.tick = Some(held.tick);
}

fn hold_the_sky(
    held: bevy::prelude::Res<Held>,
    mut weather: bevy::prelude::ResMut<crate::world::weather::ClientWeather>,
) {
    weather.local = held.storm;
    weather.local_ash = held.ash;
}

/// Gives the camera `camera`, its controller taken off, the fog of where it is now, as the fog
/// system gives it to the camera of the player.
fn refresh_the_fog(h: &mut Harness, camera: bevy::prelude::Entity) {
    use bevy::ecs::system::RunSystemOnce;
    let world = h.world_mut();
    world
        .entity_mut(camera)
        .insert(crate::camera::CameraController::default());
    world
        .run_system_once(crate::camera::underwater_fog_system)
        .unwrap();
    world
        .entity_mut(camera)
        .remove::<crate::camera::CameraController>();
}

/// Pictures of the disasters at their phases, by day, at dusk and by night, from near and far:
/// the disaster is shown on the client alone, its clock held, in the world of `e2e::shaders`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --lib e2e::disasters::snapshot -- --ignored"]
fn snapshot_the_disasters() {
    use bevy::prelude::*;
    use shared::world::disasters::{ActiveDisaster, DisasterId, DisasterSpec, Phase, TICK_HZ};

    use super::shaders::{folder, hour, looking, surface, SITE};
    use crate::camera::CameraController;
    use crate::world::disasters::{local_sky, read_the_clock, Shown};
    use crate::world::time::{ClientTime, DayStill};

    let mut h = enter_world_with(
        folder(),
        "Shaders",
        Options {
            shaders: Some(ShaderQuality::High),
            ..Options::default()
        },
    );
    // Flying for good, not drowning in the lake under it, the chunks around loaded
    h.command("/gamemode creative");
    h.frames(240);
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    world.insert_resource(DayStill(true));
    world.insert_resource(Held {
        tick: 0.0,
        storm: 0.0,
        ash: 0.0,
    });
    h.hide_the_view_model();
    h.app.add_systems(
        Update,
        (
            hold_the_tick.after(read_the_clock),
            hold_the_sky.after(local_sky),
        ),
    );

    let ground = |h: &Harness, x: f32, z: f32| {
        let map = h.world().resource::<ClientWorldMap>();
        surface(map, x as i32, z as i32).map_or(SITE.y, |(y, _)| y as f32 + 1.0)
    };
    // The same view with no disaster, under a clear sky and under the storm's, to compare
    for (name, storm) in [("baseline_clear", 0.0), ("baseline_storm", 1.0)] {
        let from = Vec3::new(SITE.x, ground(&h, SITE.x, SITE.z) + 2.0, SITE.z);
        let to = from + Vec3::new(0.0, 30.0, -140.0);
        let world = h.world_mut();
        world.resource_mut::<ClientTime>().0 = hour(0.7);
        *world.resource_mut::<Held>() = Held {
            tick: 0.0,
            storm,
            ash: 0.0,
        };
        world.resource_mut::<ClientDisasters>().shown.clear();
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).with_rotation(looking(from, to));
        h.frames(2);
        refresh_the_fog(&mut h, camera);
        h.frames(10);
        let world = h.world_mut();
        let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
        for mut node in nodes.iter_mut(world) {
            node.display = Display::None;
        }
        h.frames(2);
        h.snapshot(&format!("disaster_{name}"));
    }
    // (name, kind, power, phase, progress, hour, distance, height of the eye)
    let scenes = [
        (
            "tornado_omen",
            DisasterKind::Tornado,
            3,
            Phase::Omen,
            0.85,
            0.7,
            160.0,
            2.0,
        ),
        (
            "tornado_rise",
            DisasterKind::Tornado,
            3,
            Phase::Rise,
            0.45,
            0.7,
            160.0,
            30.0,
        ),
        (
            "tornado_peak",
            DisasterKind::Tornado,
            3,
            Phase::Peak,
            0.3,
            0.7,
            140.0,
            2.0,
        ),
        (
            "tornado_peak_near",
            DisasterKind::Tornado,
            3,
            Phase::Peak,
            0.3,
            0.7,
            55.0,
            2.0,
        ),
        (
            "tornado_ef1",
            DisasterKind::Tornado,
            1,
            Phase::Peak,
            0.3,
            0.7,
            120.0,
            2.0,
        ),
        (
            "tornado_ef5",
            DisasterKind::Tornado,
            5,
            Phase::Peak,
            0.3,
            0.7,
            200.0,
            2.0,
        ),
        (
            "tornado_dusk",
            DisasterKind::Tornado,
            4,
            Phase::Peak,
            0.3,
            0.98,
            160.0,
            2.0,
        ),
        (
            "tornado_above",
            DisasterKind::Tornado,
            3,
            Phase::Peak,
            0.3,
            0.7,
            180.0,
            90.0,
        ),
        (
            "eruption_omen",
            DisasterKind::Eruption,
            3,
            Phase::Omen,
            0.8,
            0.7,
            220.0,
            20.0,
        ),
        (
            "eruption_peak",
            DisasterKind::Eruption,
            3,
            Phase::Peak,
            0.3,
            0.7,
            260.0,
            20.0,
        ),
        (
            "eruption_night",
            DisasterKind::Eruption,
            4,
            Phase::Peak,
            0.3,
            0.25,
            260.0,
            20.0,
        ),
    ];
    for (name, kind, power, phase, progress, day, distance, eye) in scenes {
        let origin = Vec2::new(SITE.x, SITE.z) + Vec2::new(0.0, -distance);
        let mut spec = DisasterSpec {
            id: DisasterId(1),
            kind,
            seed: 7,
            origin: IVec3::new(origin.x as i32, 0, origin.y as i32),
            heading: Vec2::X,
            power,
            start_tick: 0,
        };
        spec.origin.y = ground(&h, origin.x, origin.y) as i32;
        let seconds = spec.phase_start(phase) + spec.durations()[phase as usize] * progress;
        let disaster = ActiveDisaster::new(spec);
        let centre = disaster.centre(seconds);
        let storm = if kind == DisasterKind::Tornado {
            1.0
        } else {
            0.0
        };
        let ash = if kind == DisasterKind::Eruption {
            0.6
        } else {
            0.0
        };
        let from_xz = centre + Vec2::new(0.0, distance);
        let from = Vec3::new(from_xz.x, ground(&h, from_xz.x, from_xz.y) + eye, from_xz.y);
        let look_up = match kind {
            DisasterKind::Eruption => 120.0,
            _ => 45.0,
        };
        let to = Vec3::new(centre.x, spec.origin.y as f32 + look_up, centre.y);
        let world = h.world_mut();
        world.resource_mut::<ClientTime>().0 = hour(day);
        *world.resource_mut::<Held>() = Held {
            tick: f64::from(seconds) * TICK_HZ,
            storm,
            ash,
        };
        let mut disasters = world.resource_mut::<ClientDisasters>();
        disasters.shown = vec![Shown {
            disaster,
            presence: 1.0,
            ended: false,
        }];
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).with_rotation(looking(from, to));
        h.frames(2);
        refresh_the_fog(&mut h, camera);
        h.frames(10);
        // Nothing of the interface: the bar of the disaster shows by now
        let world = h.world_mut();
        let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
        for mut node in nodes.iter_mut(world) {
            node.display = Display::None;
        }
        h.frames(2);
        h.snapshot(&format!("disaster_{name}"));
    }
}

/// Pictures of an eruption called from the chat at its peak, the cone the server grew at once,
/// its lava running down the flanks, by day and by night, then its scar once stopped.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --lib e2e::disasters::snapshot -- --ignored"]
fn snapshot_an_eruption_called_at_its_peak() {
    use bevy::prelude::*;
    use shared::world::disasters::{DisasterId, DisasterSpec, Phase};

    use super::shaders::{folder, hour, looking};
    use crate::camera::CameraController;
    use crate::world::time::{ClientTime, DayStill};

    let mut h = enter_world_with(
        folder(),
        "Shaders",
        Options {
            shaders: Some(ShaderQuality::High),
            ..Options::default()
        },
    );
    h.command("/gamemode creative");
    // no shower of the world's weather between the pictures
    h.command("/weather clear");
    h.frames(240);
    let probe = DisasterSpec {
        id: DisasterId(0),
        kind: DisasterKind::Eruption,
        seed: 0,
        origin: bevy::math::IVec3::ZERO,
        heading: Vec2::X,
        power: 2,
        start_tick: 0,
    };
    let seconds_in = probe.phase_start(Phase::Peak) as u32 + 15;
    h.command(&format!("/disaster eruption 2 110 {seconds_in}"));
    h.wait_until("the eruption told to the client", SERVER, |w| {
        !w.resource::<ClientDisasters>().shown.is_empty()
    });
    let spec = *h.world().resource::<ClientDisasters>().shown[0].spec();
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let eye = world.get::<GlobalTransform>(camera).unwrap().translation();
    world.entity_mut(camera).remove::<CameraController>();
    world.insert_resource(DayStill(true));
    h.hide_the_view_model();
    let vent = spec.origin.as_vec3();
    let toward = (eye - vent).with_y(0.0).normalize_or(Vec3::Z);
    let side = Vec3::new(-toward.z, 0.0, toward.x);
    // (name, seconds into the peak, hour, eye from the vent, looked at from the vent)
    let shots = [
        (
            "early",
            16.0,
            0.7,
            toward * 150.0 + Vec3::Y * 25.0,
            Vec3::Y * 30.0,
        ),
        (
            "peak",
            40.0,
            0.7,
            toward * 150.0 + Vec3::Y * 25.0,
            Vec3::Y * 30.0,
        ),
        (
            "flank",
            42.0,
            0.7,
            toward * 70.0 + side * 40.0 + Vec3::Y * 55.0,
            Vec3::Y * 8.0,
        ),
        (
            "night",
            44.0,
            0.25,
            toward * 150.0 + Vec3::Y * 25.0,
            Vec3::Y * 30.0,
        ),
        (
            "night_flank",
            46.0,
            0.25,
            toward * 70.0 + side * 40.0 + Vec3::Y * 55.0,
            Vec3::Y * 8.0,
        ),
    ];
    let peak = spec.phase_start(Phase::Peak);
    let shoot = |h: &mut Harness, name: &str, day: f64, from: Vec3, to: Vec3| {
        let world = h.world_mut();
        world.resource_mut::<ClientTime>().0 = hour(day);
        let (from, to) = (vent + from, vent + to);
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).with_rotation(looking(from, to));
        h.frames(2);
        refresh_the_fog(h, camera);
        h.frames(10);
        let world = h.world_mut();
        let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
        for mut node in nodes.iter_mut(world) {
            node.display = Display::None;
        }
        h.frames(2);
        h.snapshot(&format!("eruption_real_{name}"));
    };
    for (name, into, day, from, to) in shots {
        h.wait_until("the moment of the picture", Duration::from_secs(300), |w| {
            let disasters = w.resource::<ClientDisasters>();
            disasters
                .seconds(&spec)
                .is_some_and(|now| now >= peak + into)
        });
        shoot(&mut h, name, day, from, to);
    }
    // stopped: its lava cools, the scar stays
    h.command("/disaster stop");
    let (from, to) = (toward * 70.0 + side * 40.0 + Vec3::Y * 55.0, Vec3::Y * 8.0);
    h.frames(600);
    shoot(&mut h, "scar", 0.7, from, to);
}
