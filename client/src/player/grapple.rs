//! The chain grapple as it is seen and heard: the chain from the hand of each player whose hook
//! caught (`Footwork::rope`) to the hook on its block, a row of links turned a quarter each, and
//! hanging slack when the player is nearer than the chain is long. A throw shows the hook fly out
//! to where it caught, or out along the look and back when it missed. The throw, the hook
//! catching, each click of the reel and the chain let go are heard where they happen.
//!
//! The light tether, the grapple's later tier (`Rope::light`), draws a straight beam of light
//! with a glowing tip instead of the links and the hook.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::grapple::GrappleTier;
use shared::players::{Player, ViewMode};

use super::model::PlayerAnimation;
use super::CurrentPlayerMarker;
use crate::audio::sounds::Sound;
use crate::audio::PlaySound;
use crate::camera::CameraController;
use crate::state::GameState;

/// A link of a chain, drawn by `draw_chains`, which keeps as many as the chains need.
#[derive(Component)]
pub struct ChainLink;

/// The hook at the end of a chain.
#[derive(Component)]
pub struct GrappleHook;

/// A piece of the beam of a light tether: the beam, or its tip, drawn by `draw_chains`.
#[derive(Component)]
pub struct TetherBeam;

/// The meshes and the materials of the chains, the hooks and the beams, made once.
#[derive(Resource, Default)]
pub struct ChainAssets(
    Option<(
        Handle<Mesh>,
        Handle<Mesh>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
    )>,
);

/// How far apart the links of a chain are, along it, and how long each is: they overlap.
const LINK_STEP: f32 = 0.12;
const LINK_SIZE: Vec3 = Vec3::new(0.075, 0.03, 0.16);
/// How long the hook takes to fly out to where it caught, in seconds.
const FLIGHT_SECONDS: f32 = 0.12;
/// How long a missed hook takes to fly out along the look, and as long back.
const MISS_SECONDS: f32 = 0.16;
/// The most a slack chain hangs in its middle, in blocks.
const MOST_SAG: f32 = 3.0;
/// How many blocks of chain reeled in make a click of the reel, and the least time between two,
/// in seconds: a pull takes in up to 24 blocks a second.
const CLICK_EVERY: f32 = 0.6;
const CLICK_SECONDS: f32 = 0.07;
/// How thick the beam of a light tether is, and how large its tip, in blocks; and its light.
const BEAM_WIDTH: f32 = 0.05;
const TIP_SIZE: f32 = 0.16;
const BEAM: Color = Color::srgb(0.62, 1.0, 0.93);

/// Where a chain starts from the eye of a camera in first person: along where the head of the
/// grapple the view model holds shows on the screen, up the chain while it holds one
/// (`hand::hold_the_chain`), lower at rest; but further, as the view model is drawn smaller and
/// nearer than it is (`hand::VIEW_MODEL_SCALE`), or the links nearest the eye would fill the
/// screen.
const FIRST_PERSON_HAND: Vec3 = Vec3::new(0.44, 0.37, -2.2);
const FIRST_PERSON_REST: Vec3 = Vec3::new(0.66, -0.4, -2.2);
/// Where the right shoulder of a model is from the centre of a body 1.8 high, toward its right
/// (+X of a model facing -Z) and up, and how long the arm is.
const SHOULDER: Vec2 = Vec2::new(0.34, 0.34);
const ARM: f32 = 0.65;

/// The grapple of a player as last seen: what is heard and shown of its throws.
#[derive(Clone, Copy, Default)]
pub struct Seen {
    throw_ms: u32,
    roped: bool,
    /// The length of the chain at the last click of the reel, and when it was, in seconds of
    /// `Time::elapsed`.
    clicked: f32,
    clicked_at: f32,
    /// Where its hook holds: a hook caught elsewhere on the chain is heard.
    anchor: Option<Vec3>,
    /// When the last throw was seen, in seconds of `Time::elapsed`, along what, and with which
    /// grapple.
    thrown: Option<(f32, Vec3, GrappleTier)>,
}

/// Where the right shoulder of the model of `player` drawn at `body` is, turned by `body_yaw`
/// in the frame of its gravity.
pub fn shoulder(player: &Player, body: Vec3, body_yaw: f32) -> Vec3 {
    let scale = player.height / 1.8;
    let right = Quat::from_rotation_y(body_yaw) * Vec3::X;
    body + player
        .gravity
        .to_world((Vec3::Y * SHOULDER.y + right * SHOULDER.x) * scale)
}

/// Makes the meshes and the material once.
fn assets(
    chains: &mut ChainAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (
    Handle<Mesh>,
    Handle<Mesh>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
) {
    chains
        .0
        .get_or_insert_with(|| {
            (
                meshes.add(Cuboid::from_size(LINK_SIZE)),
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: Color::srgb(0.58, 0.61, 0.66),
                    metallic: 0.4,
                    perceptual_roughness: 0.55,
                    ..default()
                }),
                materials.add(StandardMaterial {
                    base_color: Color::from(LinearRgba::from(BEAM) * 2.5),
                    unlit: true,
                    fog_enabled: false,
                    ..default()
                }),
            )
        })
        .clone()
}

/// A chain to draw, from a hand to a hook, hanging `sag` in its middle toward `down`, where the
/// gravity of its player pulls; or the beam of a light tether (`light`), straight.
struct Chain {
    hand: Vec3,
    hook: Vec3,
    sag: f32,
    down: Vec3,
    light: bool,
}

impl Chain {
    /// The point `t` of the way from the hand to the hook.
    fn at(&self, t: f32) -> Vec3 {
        self.hand.lerp(self.hook, t) + self.down * (self.sag * 4.0 * t * (1.0 - t))
    }

    /// The links: where each is, and how it is turned, a quarter more than the one before.
    fn links(&self) -> impl Iterator<Item = Transform> + '_ {
        let length = self.hand.distance(self.hook) + self.sag;
        let count = (length / LINK_STEP).ceil().max(1.0) as usize;
        (0..count).map(move |i| {
            let (from, to) = (
                self.at(i as f32 / count as f32),
                self.at((i + 1) as f32 / count as f32),
            );
            let along = (to - from).normalize_or(Vec3::Z);
            let turn = if i % 2 == 0 { 0.0 } else { FRAC_PI_2 };
            Transform::from_translation((from + to) / 2.0).with_rotation(
                Quat::from_rotation_arc(Vec3::Z, along) * Quat::from_rotation_z(turn),
            )
        })
    }

    /// The beam of a light tether: from the hand to the hook, and its tip, turned along it.
    fn beam(&self) -> [Transform; 2] {
        let along = (self.hook - self.hand).normalize_or(Vec3::NEG_Z);
        let turned = Quat::from_rotation_arc(Vec3::Z, along);
        [
            Transform::from_translation((self.hand + self.hook) / 2.0)
                .with_rotation(turned)
                .with_scale(Vec3::new(
                    BEAM_WIDTH,
                    BEAM_WIDTH,
                    self.hand.distance(self.hook),
                )),
            Transform::from_translation(self.hook)
                .with_rotation(turned * Quat::from_rotation_z(FRAC_PI_2 / 2.0))
                .with_scale(Vec3::splat(TIP_SIZE)),
        ]
    }
}

/// Spawns a hook: a shank and three prongs flaring back from its head, which is at its origin and
/// looks along -Z.
fn spawn_hook(commands: &mut Commands, mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>) {
    let part = |size: Vec3, at: Vec3, rotation: Quat| {
        (
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at)
                .with_rotation(rotation)
                .with_scale(size),
            NotShadowCaster,
        )
    };
    commands
        .spawn((
            GrappleHook,
            Transform::default(),
            Visibility::Hidden,
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|hook| {
            hook.spawn(part(
                Vec3::new(0.06, 0.06, 0.3),
                Vec3::Z * 0.13,
                Quat::IDENTITY,
            ));
            for k in 0..3 {
                let angle = k as f32 * TAU / 3.0;
                let out = Vec3::new(angle.cos() * 0.8, angle.sin() * 0.8, 0.6).normalize();
                hook.spawn(part(
                    Vec3::new(0.045, 0.045, 0.2),
                    out * 0.09,
                    Quat::from_rotation_arc(Vec3::Z, out),
                ));
            }
        });
}

/// Draws the chains of the players whose hooks caught or fly, and plays the sounds of their
/// grapples.
#[allow(clippy::too_many_arguments)]
pub fn draw_chains(
    mut commands: Commands,
    time: Res<Time>,
    view_mode: Res<ViewMode>,
    players: Query<(
        &Player,
        &Transform,
        &PlayerAnimation,
        Has<CurrentPlayerMarker>,
    )>,
    camera: Query<&Transform, (With<CameraController>, Without<Player>)>,
    mut links: Query<
        (&mut Transform, &mut Visibility),
        (With<ChainLink>, Without<Player>, Without<CameraController>),
    >,
    mut hooks: Query<
        (&mut Transform, &mut Visibility),
        (
            With<GrappleHook>,
            Without<ChainLink>,
            Without<Player>,
            Without<CameraController>,
        ),
    >,
    mut beams: Query<
        (&mut Transform, &mut Visibility),
        (
            With<TetherBeam>,
            Without<GrappleHook>,
            Without<ChainLink>,
            Without<Player>,
            Without<CameraController>,
        ),
    >,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut chain_assets: ResMut<ChainAssets>,
    (meshes, materials, mut sounds): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        MessageWriter<PlaySound>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let now = time.elapsed_secs();
    let camera = camera.single().ok().map(|camera| view_mode.look(camera));
    seen.retain(|id, _| players.iter().any(|(player, ..)| player.id == *id));
    let mut chains = Vec::new();
    for (player, drawn, animation, local) in &players {
        let look = match (local, camera) {
            (true, Some(camera)) => camera.forward().as_vec3(),
            _ => player.camera_transform.forward().as_vec3(),
        };
        let footwork = &player.footwork;
        let rope = footwork.rope.filter(|_| !player.is_dead());
        let before = seen.get(&player.id).copied();
        let mut now_seen = before.unwrap_or(Seen {
            throw_ms: footwork.throw_ms,
            roped: rope.is_some(),
            clicked: rope.map_or(0.0, |rope| rope.length),
            clicked_at: now,
            anchor: rope.map(|rope| rope.anchor),
            thrown: None,
        });
        let body = drawn.translation;
        if before.is_some() {
            if footwork.throw_ms > now_seen.throw_ms {
                let worn = player.inventory.active();
                let tier = worn.and_then(GrappleTier::of).unwrap_or(GrappleTier::CHAIN);
                now_seen.thrown = Some((now, look, tier));
                sounds.write(PlaySound::at(Sound::GrappleThrow, body));
            }
            let elsewhere = |rope: &shared::players::grapple::Rope| {
                now_seen
                    .anchor
                    .is_some_and(|anchor| anchor.distance(rope.anchor) > 0.5)
            };
            match (now_seen.roped, rope) {
                (false, Some(rope)) => {
                    sounds.write(PlaySound::at(Sound::GrappleHook, rope.anchor));
                    now_seen.clicked = rope.length;
                }
                (true, Some(rope)) if elsewhere(&rope) => {
                    sounds.write(PlaySound::at(Sound::GrappleHook, rope.anchor));
                    now_seen.clicked = rope.length;
                }
                (true, None) => {
                    sounds.write(PlaySound::at(Sound::GrappleRelease, body));
                }
                (true, Some(rope))
                    if rope.length < now_seen.clicked - CLICK_EVERY
                        && now - now_seen.clicked_at >= CLICK_SECONDS =>
                {
                    sounds.write(PlaySound::at(Sound::GrappleReel, body));
                    now_seen.clicked = rope.length;
                    now_seen.clicked_at = now;
                }
                _ => {}
            }
        }
        now_seen.throw_ms = footwork.throw_ms;
        now_seen.roped = rope.is_some();
        now_seen.anchor = rope.map(|rope| rope.anchor);
        seen.insert(player.id, now_seen);

        // From the hand: the view model's in first person, else at the end of the arm the model
        // holds out toward the hook
        let first_person = local && *view_mode == ViewMode::FirstPerson;
        let hand = |toward: Vec3, held: Vec3| match (first_person, camera) {
            (true, Some(camera)) => camera.transform_point(held),
            _ => shoulder(player, body, animation.body_yaw) + toward * ARM,
        };
        let since = now_seen.thrown.map(|(at, aim, tier)| (now - at, aim, tier));
        if let Some(rope) = rope {
            let from = shoulder(player, body, animation.body_yaw);
            let hand = hand((rope.anchor - from).normalize_or_zero(), FIRST_PERSON_HAND);
            let flown = since.map_or(1.0, |(since, ..)| (since / FLIGHT_SECONDS).min(1.0));
            let hook = hand.lerp(rope.anchor, flown);
            // The chain is as long as from the hook to the middle of the body: what it lacks
            // of that hangs, as a parabola of its length over the span
            let span = hand.distance(rope.anchor);
            let slack = (rope.length - rope.anchor.distance(player.position)).max(0.0);
            // Light hangs not
            let sag = if flown < 1.0 || rope.light {
                0.0
            } else {
                (3.0 * span * slack / 8.0).sqrt().min(MOST_SAG)
            };
            let down = player.gravity.pull().as_vec3();
            chains.push(Chain {
                hand,
                hook,
                sag,
                down,
                light: rope.light,
            });
        } else if let Some((since, aim, tier)) =
            since.filter(|(since, ..)| *since < 2.0 * MISS_SECONDS)
        {
            // Out along the look and back
            let out = 1.0 - (since / MISS_SECONDS - 1.0).abs();
            let hand = hand(aim, FIRST_PERSON_REST);
            let hook = hand + aim * tier.reach * out;
            chains.push(Chain {
                hand,
                hook,
                sag: 0.0,
                down: Vec3::NEG_Y,
                light: tier.light,
            });
        }
    }

    let (link_mesh, hook_mesh, material, light) =
        assets(&mut chain_assets, &mut meshes, &mut materials);
    let (beamed, chains): (Vec<Chain>, Vec<Chain>) =
        chains.into_iter().partition(|chain| chain.light);
    let mut wanted = beamed.iter().flat_map(Chain::beam);
    for (mut transform, mut visibility) in &mut beams {
        match wanted.next() {
            Some(piece) => {
                *transform = piece;
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for piece in wanted {
        commands.spawn((
            TetherBeam,
            Mesh3d(hook_mesh.clone()),
            MeshMaterial3d(light.clone()),
            piece,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
    let mut wanted = chains.iter().flat_map(Chain::links);
    for (mut transform, mut visibility) in &mut links {
        match wanted.next() {
            Some(link) => {
                *transform = link;
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for link in wanted {
        commands.spawn((
            ChainLink,
            Mesh3d(link_mesh.clone()),
            MeshMaterial3d(material.clone()),
            link,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
    let mut wanted = chains.iter();
    for (mut transform, mut visibility) in &mut hooks {
        match wanted.next() {
            Some(chain) => {
                let toward = (chain.hook - chain.hand).normalize_or(Vec3::NEG_Z);
                *transform = Transform::from_translation(chain.hook)
                    .with_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, toward));
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for _ in wanted {
        spawn_hook(&mut commands, &hook_mesh, &material);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taut_chain_runs_straight_from_the_hand_to_the_hook_and_a_slack_one_hangs() {
        let taut = Chain {
            hand: Vec3::ZERO,
            hook: Vec3::new(0.0, 6.0, -8.0),
            sag: 0.0,
            down: Vec3::NEG_Y,
            light: false,
        };
        let links: Vec<Transform> = taut.links().collect();
        assert_eq!(links.len(), (10.0 / LINK_STEP).ceil() as usize);
        for link in &links {
            // On the line, along it
            let on = link.translation.dot(Vec3::new(0.0, 0.6, -0.8));
            assert!((link.translation - Vec3::new(0.0, 0.6, -0.8) * on).length() < 1e-4);
            let along = link.rotation * Vec3::Z;
            assert!(along.dot(Vec3::new(0.0, 0.6, -0.8)) > 0.999, "{along}");
        }
        // Each turned a quarter from the one before
        let side = |link: &Transform| link.rotation * Vec3::X;
        assert!(side(&links[0]).dot(side(&links[1])).abs() < 1e-3);
        let slack = Chain { sag: 1.0, ..taut };
        let middle = slack.at(0.5);
        assert!(
            (middle - Vec3::new(0.0, 2.0, -4.0)).length() < 1e-4,
            "{middle}"
        );
    }

    #[test]
    fn the_beam_of_a_light_tether_runs_straight_from_the_hand_to_its_glowing_tip() {
        let beam = Chain {
            hand: Vec3::ZERO,
            hook: Vec3::new(0.0, 12.0, -16.0),
            sag: 0.0,
            down: Vec3::NEG_Y,
            light: true,
        };
        let [ray, tip] = beam.beam();
        assert!((ray.translation - Vec3::new(0.0, 6.0, -8.0)).length() < 1e-4);
        assert!((ray.scale.z - 20.0).abs() < 1e-4);
        assert!((ray.rotation * Vec3::Z).dot(Vec3::new(0.0, 0.6, -0.8)) > 0.999);
        assert_eq!(tip.translation, beam.hook);
        assert_eq!(tip.scale, Vec3::splat(TIP_SIZE));
    }
}
