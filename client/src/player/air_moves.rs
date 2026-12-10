//! The air accessories as they are seen and heard (`shared::players::air_moves`), for every
//! player from the state each shows: a ring of wind at the feet and a whoof on each air jump
//! (`Footwork::air_jumped`), two flame jets at the heels while the Rocket Boots thrust
//! (`Footwork::rocketing`), the pop of their burner as they catch fire again, and their cough
//! as the fuel runs out (`Footwork::rocket_spent_ms`); the creak of the Spring Soles as their
//! charge fills (`Footwork::spring_ms`) and their twang on a charged jump (`Footwork::sprung`);
//! a streak behind a slam of the Anvil Heels (`Footwork::slamming`), and a thud and a ring of
//! dust where it lands (`Footwork::slams`); a puff of wind blown along the look and the breath
//! of the Gust Bellows on each gust (`Footwork::gusts`); a whoosh on each dash of the Dash
//! Bracer (`Footwork::bracer_dashes`) and a streak behind it while it goes
//! (`Footwork::bracer_ms`), which a dodge of the duel shows too, with its whoosh
//! (`Fencing::dodges`), but not the step of a lunge (`Fencing::lunging`), heard as the swing of
//! its blow; a click as a held blow of the duel is charged (`Fencing::charged`); the plunge of the duel as a slam: a streak behind its dive
//! (`Fencing::plunging`), a thud and a ring of dust where it lands (`Fencing::plunges`). The
//! roar of the local player's boots is a loop of `audio::glide`.
//!
//! And the accessories of weightlessness (`shared::players::space_moves`): small flames out of
//! the two nozzles of a jetpack, against the way it pushes (`Footwork::jet_thrust`), with its
//! hiss in bursts for the others (the local player's is a loop of `audio::glide`), and the clank
//! of the magnetic boots as they catch (`Footwork::magnet_catches`).

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::constants::{ROCKET_FUEL_MS, SPRING_CHARGE_MS};
use shared::players::Player;
use shared::world::CombatStyle;

use crate::audio::sounds::Sound;
use crate::audio::PlaySound;
use crate::player::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;

/// The mesh and the materials of the wind, the flames, the dust and the streak, made once.
#[derive(Resource, Default)]
pub struct AirAssets(Option<Looks>);

#[derive(Clone)]
struct Looks {
    mesh: Handle<Mesh>,
    wind: Handle<StandardMaterial>,
    flame: Handle<StandardMaterial>,
    core: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    streak: Handle<StandardMaterial>,
}

/// The wind of an air jump, the flames of the boots, hot and hotter, the dust a slam throws up
/// and the streak of air behind it.
const WIND: Color = Color::srgba(0.86, 0.95, 1.0, 0.8);
const FLAME: Color = Color::srgb(1.0, 0.45, 0.1);
const CORE: Color = Color::srgb(1.0, 0.86, 0.45);
const DUST: Color = Color::srgba(0.55, 0.5, 0.42, 0.85);
const STREAK: Color = Color::srgba(0.92, 0.94, 1.0, 0.55);

/// How many specks the ring of an air jump throws, and how fast out, in blocks/s.
const RING_SPECKS: usize = 18;
const RING_SPEED: f32 = 3.5;
/// Flames a second out of each heel while the boots thrust.
const FLAME_RATE: f32 = 70.0;
/// How many specks of dust the landing of a slam throws, and how fast out, in blocks/s.
const DUST_SPECKS: usize = 28;
const DUST_SPEED: f32 = 6.0;
/// Specks a second left behind a slam.
const STREAK_RATE: f32 = 90.0;
/// How many specks of wind a gust blows, how fast along the look, in blocks/s, and how wide
/// they spread across it, a share of their speed.
const PUFF_SPECKS: usize = 36;
const PUFF_SPEED: f32 = 14.0;
const PUFF_SPREAD: f32 = 0.45;
/// Specks a second left behind a dash.
const DASH_STREAK_RATE: f32 = 160.0;
/// How far apart the heels are, from the middle of the body, in blocks.
const HEEL_SPREAD: f32 = 0.12;
/// The pitch of the click of a held blow charged: higher than the reel's it is taken from.
const CHARGED_PITCH: f32 = 1.3;
/// How long the boots must have been cold, in seconds, for the pop of their burner to be heard
/// again: their thrust comes and goes as they hold a climb.
const COLD_SECONDS: f32 = 0.4;
/// Flames a second out of each nozzle of a jetpack at its full thrust.
const JET_RATE: f32 = 45.0;
/// How far apart the two nozzles of a jetpack are, from the middle of the back, how far behind
/// it, and how far under the middle of the body, in blocks.
const NOZZLE_SPREAD: f32 = 0.13;
const NOZZLE_BACK: f32 = 0.3;
const NOZZLE_DOWN: f32 = 0.15;
/// How fast the flames of a jetpack leave its nozzles, in blocks/s.
const JET_SPEED: f32 = 4.0;
/// Every how many seconds the hiss of another player's jetpack is heard again while it pushes:
/// a little less than its loop lasts.
const HISS_SECONDS: f32 = 1.6;

/// What a player was last seen doing in the air.
#[derive(Clone, Copy, Default)]
pub struct Seen {
    air_jumped: u8,
    rocket_spent_ms: u32,
    spring_ms: u32,
    sprung: u8,
    slams: u8,
    gusts: u8,
    bracer_dashes: u8,
    plunges: u8,
    dodges: u8,
    charged: bool,
    /// Seconds since the boots last thrust.
    cold: f32,
    magnet_catches: u8,
    /// Seconds until the hiss of the jetpack is heard again, while it pushes.
    hiss: f32,
}

fn assets(
    air: &mut AirAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Looks {
    air.0
        .get_or_insert_with(|| {
            let glowing = |color: Color| StandardMaterial {
                base_color: color,
                emissive: color.to_linear() * 3.0,
                unlit: true,
                ..default()
            };
            let mut see_through = |color: Color| {
                materials.add(StandardMaterial {
                    base_color: color,
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                })
            };
            let (wind, dust, streak) = (see_through(WIND), see_through(DUST), see_through(STREAK));
            Looks {
                mesh: meshes.add(Cuboid::from_length(1.0)),
                wind,
                flame: materials.add(glowing(FLAME)),
                core: materials.add(glowing(CORE)),
                dust,
                streak,
            }
        })
        .clone()
}

/// Shows and plays the air jumps and the rockets of every player.
pub fn show_air_moves(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(&Player, &Transform, Has<CurrentPlayerMarker>)>,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut air: ResMut<AirAssets>,
    mut sounds: MessageWriter<PlaySound>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Looks {
        mesh,
        wind,
        flame,
        core,
        dust,
        streak,
    } = assets(&mut air, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, ..)| player.id == *id));
    for (player, drawn, local) in &players {
        let footwork = &player.footwork;
        let thrusting = footwork.rocketing && !player.is_dead();
        let charged = player.combat == CombatStyle::Crossed && player.fencing.charged();
        // A player first seen starts nothing
        let now = Seen {
            air_jumped: footwork.air_jumped,
            rocket_spent_ms: footwork.rocket_spent_ms,
            spring_ms: footwork.spring_ms,
            sprung: footwork.sprung,
            slams: footwork.slams,
            gusts: footwork.gusts,
            bracer_dashes: footwork.bracer_dashes,
            plunges: player.fencing.plunges,
            dodges: player.fencing.dodges,
            charged,
            cold: 0.0,
            magnet_catches: footwork.magnet_catches,
            hiss: 0.0,
        };
        let before = seen.get(&player.id).copied().unwrap_or(now);
        let cold = if thrusting {
            0.0
        } else {
            before.cold + time.delta_secs()
        };
        let jet = if player.is_dead() {
            Vec3::ZERO
        } else {
            footwork.jet_thrust
        };
        // The hiss of the others' jetpacks in bursts, the local player's is a loop
        let hiss = if jet == Vec3::ZERO {
            0.0
        } else if before.hiss <= 0.0 {
            if !local {
                sounds.write(PlaySound::at(Sound::JetpackHiss, drawn.translation));
            }
            HISS_SECONDS
        } else {
            before.hiss - time.delta_secs()
        };
        seen.insert(player.id, Seen { cold, hiss, ..now });
        let up = player.gravity.up();
        let feet = drawn.translation - up * (player.height / 2.0);
        if footwork.air_jumped != before.air_jumped {
            sounds.write(PlaySound::at(Sound::AirJump, feet));
            // A ring of wind blown out along the floor of the player's gravity
            for i in 0..RING_SPECKS {
                let angle = std::f32::consts::TAU * i as f32 / RING_SPECKS as f32;
                let out = player
                    .gravity
                    .to_world(Vec3::new(angle.cos(), 0.0, angle.sin()));
                commands.queue(spawn_particle(
                    mesh.clone(),
                    wind.clone(),
                    feet + out * 0.3,
                    rng.gen_range(0.35..0.5),
                    rng.gen_range(0.05..0.08),
                    out * RING_SPEED - up * 0.5,
                ));
            }
        }
        if thrusting && before.cold >= COLD_SECONDS {
            sounds.write(PlaySound::at(Sound::RocketIgnite, feet));
        }
        if footwork.rocket_spent_ms == ROCKET_FUEL_MS && before.rocket_spent_ms < ROCKET_FUEL_MS {
            sounds.write(PlaySound::at(Sound::RocketCough, feet));
        }
        if footwork.spring_ms == SPRING_CHARGE_MS && before.spring_ms < SPRING_CHARGE_MS {
            sounds.write(PlaySound::at(Sound::SpringCreak, feet));
        }
        if footwork.sprung != before.sprung {
            sounds.write(PlaySound::at(Sound::SpringJump, feet));
        }
        if footwork.slams != before.slams || player.fencing.plunges != before.plunges {
            sounds.write(PlaySound::at(Sound::SlamThud, feet));
            // A ring of dust thrown out along the ground, a little up
            for i in 0..DUST_SPECKS {
                let angle = std::f32::consts::TAU * i as f32 / DUST_SPECKS as f32;
                let out = player
                    .gravity
                    .to_world(Vec3::new(angle.cos(), 0.0, angle.sin()));
                let speed = DUST_SPEED * rng.gen_range(0.7..1.0);
                commands.queue(spawn_particle(
                    mesh.clone(),
                    dust.clone(),
                    feet + out * 0.4 + up * 0.1,
                    rng.gen_range(0.4..0.7),
                    rng.gen_range(0.08..0.14),
                    out * speed + up * rng.gen_range(0.5..2.0),
                ));
            }
        }
        if footwork.gusts != before.gusts {
            // From the eyes along the look, as the camera of the player turns it
            let eyes = drawn.translation + (player.eye_position() - player.position);
            let look = player.camera_transform.forward().as_vec3();
            sounds.write(PlaySound::at(Sound::GustBellows, eyes));
            let side = player.camera_transform.right().as_vec3();
            let top = player.camera_transform.up().as_vec3();
            for _ in 0..PUFF_SPECKS {
                let across = side * rng.gen_range(-1.0..1.0) + top * rng.gen_range(-1.0..1.0);
                let speed = PUFF_SPEED * rng.gen_range(0.5..1.0);
                let out = (look + across * PUFF_SPREAD).normalize_or(look);
                commands.queue(spawn_particle(
                    mesh.clone(),
                    wind.clone(),
                    eyes + look * 0.6 + across * 0.1,
                    rng.gen_range(0.3..0.5),
                    rng.gen_range(0.05..0.1),
                    out * speed,
                ));
            }
        }
        if footwork.bracer_dashes != before.bracer_dashes || player.fencing.dodges != before.dodges
        {
            sounds.write(PlaySound::at(Sound::DashWhoosh, drawn.translation));
        }
        if footwork.magnet_catches != before.magnet_catches {
            sounds.write(PlaySound::at(Sound::MagnetClank, feet));
        }
        if jet != Vec3::ZERO {
            // Out of the two nozzles at the back, the other way from the push
            let side = drawn.rotation * Vec3::X;
            let back = drawn.rotation * Vec3::Z;
            let share = jet.length().min(1.0);
            let out = -jet.normalize();
            for nozzle in [-NOZZLE_SPREAD, NOZZLE_SPREAD] {
                let jets = JET_RATE * share * time.delta_secs();
                let count =
                    jets.floor() as usize + usize::from(rng.gen_range(0.0..1.0) < jets.fract());
                for _ in 0..count {
                    let spread = Vec3::new(
                        rng.gen_range(-1.0..1.0),
                        rng.gen_range(-1.0..1.0),
                        rng.gen_range(-1.0..1.0),
                    ) * 0.4;
                    let hot = rng.gen_range(0.0..1.0) < 0.4;
                    commands.queue(spawn_particle(
                        mesh.clone(),
                        if hot { core.clone() } else { flame.clone() },
                        drawn.translation + side * nozzle + back * NOZZLE_BACK - up * NOZZLE_DOWN,
                        rng.gen_range(0.1..0.22),
                        rng.gen_range(0.04..0.07) * (0.5 + share / 2.0),
                        out * JET_SPEED + spread + player.velocity,
                    ));
                }
            }
        }
        if charged && !before.charged && !player.is_dead() {
            sounds.write(PlaySound {
                speed: Some(CHARGED_PITCH),
                ..PlaySound::at(Sound::GrappleReel, drawn.translation)
            });
        }
        // The step of a lunge is a dash too, but not the bracer's
        if footwork.bracer_ms > 0 && !player.is_dead() && !player.fencing.lunging() {
            // Specks of air left behind along the body as it goes
            let specks = DASH_STREAK_RATE * time.delta_secs();
            let count =
                specks.floor() as usize + usize::from(rng.gen_range(0.0..1.0) < specks.fract());
            for _ in 0..count {
                let across = Vec3::new(rng.gen_range(-0.25..0.25), 0.0, rng.gen_range(-0.25..0.25));
                let along = rng.gen_range(0.1..player.height);
                commands.queue(spawn_particle(
                    mesh.clone(),
                    streak.clone(),
                    feet + player.gravity.to_world(across) + up * along,
                    rng.gen_range(0.12..0.25),
                    rng.gen_range(0.04..0.07),
                    Vec3::ZERO,
                ));
            }
        }
        if (footwork.slamming || player.fencing.plunging) && !player.is_dead() {
            // Specks of air left behind along the drop
            let specks = STREAK_RATE * time.delta_secs();
            let count =
                specks.floor() as usize + usize::from(rng.gen_range(0.0..1.0) < specks.fract());
            for _ in 0..count {
                let across = Vec3::new(rng.gen_range(-0.3..0.3), 0.0, rng.gen_range(-0.3..0.3));
                let along = rng.gen_range(0.0..player.height);
                commands.queue(spawn_particle(
                    mesh.clone(),
                    streak.clone(),
                    feet + player.gravity.to_world(across) + up * along,
                    rng.gen_range(0.15..0.3),
                    rng.gen_range(0.04..0.07),
                    Vec3::ZERO,
                ));
            }
        }
        if !thrusting {
            continue;
        }
        // Two jets down from the heels, a little behind the feet
        let side = drawn.rotation * Vec3::X;
        let back = drawn.rotation * Vec3::Z;
        for heel in [-HEEL_SPREAD, HEEL_SPREAD] {
            let jets = FLAME_RATE * time.delta_secs();
            let count = jets.floor() as usize + usize::from(rng.gen_range(0.0..1.0) < jets.fract());
            for _ in 0..count {
                let spread = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                ) * 0.6;
                let hot = rng.gen_range(0.0..1.0) < 0.35;
                commands.queue(spawn_particle(
                    mesh.clone(),
                    if hot { core.clone() } else { flame.clone() },
                    feet + side * heel + back * 0.08,
                    rng.gen_range(0.15..0.3),
                    rng.gen_range(0.05..0.09),
                    -up * 5.0 + spread + player.velocity * 0.5,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use web_time::Duration;

    use shared::players::fencing::{Hands, CHARGED_MS, HOLD_MS, LUNGE_MS};
    use shared::world::ItemId;

    use super::*;
    use crate::portal::particles::Particle;

    /// Steps the fencing of `player` for `ms` with a sword on the ground, the button down or not.
    fn hold(player: &mut Player, attack: bool, ms: u32) {
        for _ in 0..ms.div_ceil(10) {
            player.fencing.step(&Hands {
                held: Some(ItemId::IronSword),
                attack,
                on_ground: true,
                delta_ms: 10,
                ..Default::default()
            });
        }
    }

    fn fencer() -> Player {
        let mut player = Player::new(1, "fencer".into(), Vec3::ZERO, Transform::default());
        player.combat = CombatStyle::Crossed;
        player
    }

    /// An app showing the air moves of `player`, and its entity.
    fn app(player: Player) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<AirAssets>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_message::<PlaySound>()
            .add_systems(Update, show_air_moves);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        let entity = app.world_mut().spawn((player, Transform::default())).id();
        (app, entity)
    }

    /// The sounds of a frame of `app`, the player changed by `change` first.
    fn frame(app: &mut App, entity: Entity, change: impl FnOnce(&mut Player)) -> Vec<Sound> {
        change(&mut app.world_mut().get_mut::<Player>(entity).unwrap());
        app.update();
        app.world_mut()
            .resource_mut::<Messages<PlaySound>>()
            .drain()
            .map(|play| play.sound)
            .collect()
    }

    #[test]
    fn a_held_blow_clicks_once_as_it_is_charged() {
        let (mut app, me) = app(fencer());
        assert!(frame(&mut app, me, |_| {}).is_empty());
        let charging = frame(&mut app, me, |p| hold(p, true, HOLD_MS + CHARGED_MS / 2));
        assert!(charging.is_empty(), "{charging:?}");
        let charged = frame(&mut app, me, |p| hold(p, true, CHARGED_MS));
        assert_eq!(charged, [Sound::GrappleReel]);
        assert!(frame(&mut app, me, |p| hold(p, true, 100)).is_empty());
    }

    #[test]
    fn a_player_first_seen_with_its_blow_charged_clicks_nothing() {
        let mut player = fencer();
        hold(&mut player, true, HOLD_MS + CHARGED_MS + 100);
        assert!(player.fencing.charged());
        let (mut app, me) = app(player);
        assert!(frame(&mut app, me, |_| {}).is_empty());
    }

    #[test]
    fn the_step_of_a_lunge_leaves_no_streak_of_the_bracer() {
        let (mut app, me) = app(fencer());
        let specks = |app: &mut App| {
            let world = app.world_mut();
            world.query::<&Particle>().iter(world).count()
        };
        frame(&mut app, me, |p| {
            hold(p, true, HOLD_MS + CHARGED_MS + 100);
            hold(p, false, 10);
            assert!(p.fencing.lunging());
            p.footwork.bracer_ms = LUNGE_MS;
        });
        assert_eq!(specks(&mut app), 0);
        // The same dash, the bracer's
        frame(&mut app, me, |p| p.fencing = Default::default());
        assert!(specks(&mut app) > 0);
    }
}
