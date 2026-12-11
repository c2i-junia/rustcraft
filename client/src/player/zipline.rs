//! The world that carries, as it is seen and heard: the cables of the ziplines
//! (`ChunkMap::ziplines`), drawn from post to post sagging a little, and drawn taut through the
//! hands of each player hanging from them; and the bounce off a bounce mushroom
//! (`Footwork::bounce_ms`), a boing and a puff of spores under the feet, for every player. The
//! whirr of the pulley is `audio::zipline`'s, the raised arm `model`'s.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::world::Zipline;

use crate::audio::sounds::Sound;
use crate::audio::PlaySound;
use crate::portal::particles::spawn_particle;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// A piece of a cable, drawn by `draw_cables`, which keeps as many as the cables need.
#[derive(Component)]
pub struct CablePiece;

/// The meshes and the materials of the cables and of the spores, made once.
#[derive(Resource, Default)]
pub struct CarryAssets(
    Option<(
        Handle<Mesh>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
    )>,
);

/// How long a piece of cable is, along it, and how thick.
const PIECE: f32 = 0.5;
const THICKNESS: f32 = 0.06;
/// How far a span of cable hangs in its middle per block of its length, and at most, in blocks:
/// a slight sag, the cable being nearly taut.
const SAG_PER_BLOCK: f32 = 0.015;
const MOST_SAG: f32 = 0.7;
/// The spores of a bounce: how many, and their colours, those of the cap.
const SPORES: usize = 18;
const SPORE: Color = Color::srgb(0.95, 0.9, 0.8);
const CAP: Color = Color::srgb(0.78, 0.15, 0.12);

/// Makes the meshes and the materials once.
fn assets(
    carry: &mut CarryAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (
    Handle<Mesh>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
) {
    carry
        .0
        .get_or_insert_with(|| {
            let flat = |color: Color| StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            };
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: Color::srgb(0.34, 0.35, 0.38),
                    metallic: 0.6,
                    perceptual_roughness: 0.5,
                    ..default()
                }),
                materials.add(flat(SPORE)),
                materials.add(flat(CAP)),
            )
        })
        .clone()
}

/// The spans of `line` between its posts and the hands of the riders on it, at `alongs`: the
/// cable runs through each, and sags between.
fn spans(line: &Zipline, mut alongs: Vec<f32>) -> Vec<(Vec3, Vec3)> {
    alongs.sort_by(f32::total_cmp);
    let (a, b) = line.ends();
    let points: Vec<Vec3> = std::iter::once(a)
        .chain(alongs.iter().map(|along| line.point(*along)))
        .chain(std::iter::once(b))
        .collect();
    points.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

/// The pieces of a span of cable from `from` to `to`, hanging toward -Y: where each is, turned
/// along it and stretched to its length.
pub(crate) fn pieces(from: Vec3, to: Vec3) -> impl Iterator<Item = Transform> {
    let length = from.distance(to);
    let sag = (length * SAG_PER_BLOCK).min(MOST_SAG);
    let at = move |t: f32| from.lerp(to, t) + Vec3::NEG_Y * (sag * 4.0 * t * (1.0 - t));
    let count = (length / PIECE).ceil().max(1.0) as usize;
    (0..count).map(move |i| {
        let (start, end) = (
            at(i as f32 / count as f32),
            at((i + 1) as f32 / count as f32),
        );
        let along = (end - start).normalize_or(Vec3::Z);
        Transform::from_translation((start + end) / 2.0)
            .with_rotation(Quat::from_rotation_arc(Vec3::Z, along))
            .with_scale(Vec3::new(THICKNESS, THICKNESS, start.distance(end) + 0.02))
    })
}

/// Draws every cable of the world, through the hands of its riders.
pub fn draw_cables(
    mut commands: Commands,
    world: Res<ClientWorldMap>,
    players: Query<&Player>,
    mut drawn: Query<(&mut Transform, &mut Visibility), With<CablePiece>>,
    mut carry: ResMut<CarryAssets>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let mut riders: HashMap<Zipline, Vec<f32>> = HashMap::new();
    for player in &players {
        if let Some(zip) = player.footwork.zip.filter(|_| !player.is_dead()) {
            riders.entry(zip.line).or_default().push(zip.along);
        }
    }
    let mut wanted = world.blocks.ziplines().iter().flat_map(|line| {
        spans(line, riders.get(line).cloned().unwrap_or_default())
            .into_iter()
            .flat_map(|(from, to)| pieces(from, to))
    });
    for (mut transform, mut visibility) in &mut drawn {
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
    let (mesh, material, ..) = assets(&mut carry, &mut meshes, &mut materials);
    for piece in wanted {
        commands.spawn((
            CablePiece,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            piece,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Plays the boing of each bounce off a bounce mushroom, and puffs spores out of the cap under
/// the feet, for every player.
pub fn show_bounces(
    mut commands: Commands,
    players: Query<(&Player, &Transform)>,
    mut seen: Local<HashMap<PlayerId, u32>>,
    mut carry: ResMut<CarryAssets>,
    mut sounds: MessageWriter<PlaySound>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (mesh, _, spore, cap) = assets(&mut carry, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, _)| player.id == *id));
    for (player, drawn) in &players {
        let now = player.footwork.bounce_ms;
        // A player first seen starts nothing
        let before = seen.insert(player.id, now).unwrap_or(now);
        if now <= before {
            continue;
        }
        let up = player.gravity.to_world(Vec3::Y);
        let feet = drawn.translation - up * (player.height / 2.0);
        sounds.write(PlaySound::at(Sound::Bounce, feet));
        for i in 0..SPORES {
            let out = Vec3::new(rng.gen_range(-1.0..1.0), 0.0, rng.gen_range(-1.0..1.0));
            let out = player.gravity.to_world(out) * 2.5 + up * rng.gen_range(0.5..2.5);
            let material = if i % 3 == 0 { &cap } else { &spore };
            commands.queue(spawn_particle(
                mesh.clone(),
                material.clone(),
                feet + out * 0.15,
                0.6,
                0.06,
                out,
            ));
        }
    }
}

/// Where the hands of `player` hold its cable, if it hangs from one: the right arm reaches up
/// to it (`model::Motion::reach`).
pub fn hands_on_cable(player: &Player) -> Option<Vec3> {
    let zip = player.footwork.zip.filter(|_| !player.is_dead())?;
    Some(zip.line.point(zip.along))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cable_sags_a_little_and_runs_through_the_hands_of_its_riders() {
        let line = Zipline::new(IVec3::new(0, 70, 0), IVec3::new(40, 70, 0));
        let (a, b) = line.ends();
        assert_eq!(spans(&line, vec![]), vec![(a, b)]);
        let rider = line.point(10.0);
        assert_eq!(spans(&line, vec![10.0]), vec![(a, rider), (rider, b)]);
        // A span of 40 blocks hangs 0.6 in its middle, its ends on the posts
        let span: Vec<Transform> = pieces(a, b).collect();
        assert_eq!(span.len(), 80);
        let middle = (span[39].translation + span[40].translation) / 2.0;
        assert!((middle.y - (a.y - 0.6)).abs() < 0.01, "{middle}");
        assert!((span[0].translation - a).length() < 0.3);
        // A long one no more than `MOST_SAG`
        let far = a + Vec3::X * 100.0;
        let lowest = pieces(a, far)
            .map(|p| p.translation.y)
            .fold(f32::MAX, f32::min);
        assert!(lowest >= a.y - MOST_SAG - 1e-3, "{lowest}");
    }
}
