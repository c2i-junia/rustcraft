//! What a special blow looks like (`melee::Strike`): a critical one bursts into golden sparks
//! over the mob, a sweep leaves a pale arc across it, as seen from the eye. A blow of a player
//! on another (`PlayerStruck`) bursts on the side of the player struck facing its striker: white
//! sparks, golden ones for a critical or a killing blow, a riposte, a held blow or a perfect
//! parry, blue ones when a guard stopped it, wooden shards when it knocked a shield down, and
//! steel shards when it broke a guard, warm embers for a momentum blow. A player thrown into a
//! wall bursts into dust and shards of stone (a splat), one up in a tech into a puff of white
//! specks at its feet, and one shaken by a plunge or swept by a slide into dust at its feet.

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerStruck;
use shared::players::melee::{Strike, StruckKind};
use shared::players::{Player, ViewMode, PLAYER_HEIGHT, PLAYER_WIDTH};

use super::MobHurt;
use crate::player::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;
use crate::portal::PortalCamera;

/// Sparks of a critical blow.
const CRITICAL_SPARKS: usize = 12;
/// Sparks of a plain blow on a player, of a killing blow, and of a blow a shield stopped.
const PLAIN_SPARKS: usize = 7;
const KILL_SPARKS: usize = 18;
const PARRIED_SPARKS: usize = 9;
/// Shards of a shield knocked down, or of a guard broken.
const SHARDS: usize = 8;
/// Sparks of a perfect parry, and of a finisher.
const PERFECT_SPARKS: usize = 16;
const FINISHER_SPARKS: usize = 10;
/// Specks of the arc of a sweep.
const SWEEP_SPECKS: usize = 11;
/// How wide the arc of a sweep spreads to each side, in radians.
const SWEEP_SPREAD: f32 = 1.1;
/// How far from the middle of the mob the arc runs, in blocks.
const SWEEP_RADIUS: f32 = 1.2;
const CRITICAL_GOLD: Color = Color::srgb(1.0, 0.82, 0.25);
const SWEEP_WHITE: Color = Color::srgb(0.92, 0.94, 1.0);
const PARRIED_BLUE: Color = Color::srgb(0.45, 0.7, 1.0);
/// The planks of a shield.
const SHARD_WOOD: Color = Color::srgb(0.55, 0.38, 0.2);
/// The steel of a guard broken.
const SHARD_STEEL: Color = Color::srgb(0.78, 0.82, 0.88);
/// The dust and the shards of a wall a player or a mob splats against.
pub const SPLAT_DUST: [u8; 3] = [150, 140, 125];
/// Shards of a splat, and specks of a tech.
const SPLAT_SHARDS: usize = 14;
const TECH_SPECKS: usize = 8;
/// Embers of a momentum blow, and of a plunge; dust at the feet of a player shaken by a plunge or
/// swept.
const MOMENTUM_EMBERS: usize = 14;
const PLUNGE_EMBERS: usize = 10;
const FEET_DUST: usize = 10;
/// The embers of a blow struck running.
const EMBER: Color = Color::srgb(1.0, 0.5, 0.15);

/// The mesh and the materials of the sparks, made with the first.
#[derive(Resource, Default)]
pub struct StrikeSparks(Option<SparkLooks>);

#[derive(Clone)]
struct SparkLooks {
    mesh: Handle<Mesh>,
    gold: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    blue: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    ember: Handle<StandardMaterial>,
}

/// Where the specks of the arc of a sweep on a mob at `at`, seen from `eye`, start, and how they
/// fly: across the mob, from one side to the other, flat, bending around it.
pub fn sweep_arc(at: Vec3, eye: Vec3) -> Vec<(Vec3, Vec3)> {
    let toward = (at - eye)
        .with_y(0.0)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let centre = at - toward * SWEEP_RADIUS * 0.5;
    (0..SWEEP_SPECKS)
        .map(|i| {
            let t = i as f32 / (SWEEP_SPECKS - 1) as f32 * 2.0 - 1.0;
            let direction = Quat::from_rotation_y(t * SWEEP_SPREAD) * toward;
            let tangent = Vec3::Y.cross(direction);
            (centre + direction * SWEEP_RADIUS, tangent * 2.0)
        })
        .collect()
}

/// A blow of a player on another the server told of (`ServerToClientMessage::PlayerStruck`).
#[derive(Message, Debug, Clone, Copy)]
pub struct PlayerStruckSeen(pub PlayerStruck);

/// The mesh and the materials of the sparks, made the first time.
fn materials_of(
    sparks: &mut StrikeSparks,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> SparkLooks {
    sparks
        .0
        .get_or_insert_with(|| {
            let mut unlit = |color: Color| {
                materials.add(StandardMaterial {
                    base_color: color,
                    emissive: color.to_linear() * 2.0,
                    unlit: true,
                    ..default()
                })
            };
            SparkLooks {
                gold: unlit(CRITICAL_GOLD),
                ember: unlit(EMBER),
                white: unlit(SWEEP_WHITE),
                blue: unlit(PARRIED_BLUE),
                wood: materials.add(StandardMaterial {
                    base_color: SHARD_WOOD,
                    perceptual_roughness: 1.0,
                    ..default()
                }),
                steel: materials.add(StandardMaterial {
                    base_color: SHARD_STEEL,
                    metallic: 0.8,
                    perceptual_roughness: 0.35,
                    ..default()
                }),
                dust: materials.add(StandardMaterial {
                    base_color: Color::srgb_u8(SPLAT_DUST[0], SPLAT_DUST[1], SPLAT_DUST[2]),
                    perceptual_roughness: 1.0,
                    ..default()
                }),
                mesh: meshes.add(Cuboid::from_length(1.0)),
            }
        })
        .clone()
}

/// Where the sparks of a blow on a player whose middle is at `at` burst: on the side of its body
/// facing its striker at `from`, at its chest.
pub fn impact_point(at: Vec3, from: Vec3) -> Vec3 {
    let toward = (from - at).with_y(0.0).normalize_or_zero();
    at + Vec3::Y * PLAYER_HEIGHT * 0.2 + toward * PLAYER_WIDTH * 0.5
}

/// `count` sparks of `material` bursting up and out of `from`.
fn burst(
    commands: &mut Commands,
    rng: &mut impl Rng,
    (mesh, material): (&Handle<Mesh>, &Handle<StandardMaterial>),
    from: Vec3,
    count: usize,
) {
    for _ in 0..count {
        let out = Vec3::new(
            rng.gen_range(-1.0..1.0),
            rng.gen_range(0.2..1.2),
            rng.gen_range(-1.0..1.0),
        );
        commands.queue(spawn_particle(
            mesh.clone(),
            material.clone(),
            from,
            rng.gen_range(0.4..0.7),
            0.09,
            out * 4.0,
        ));
    }
}

/// `count` shards of `material` thrown out of `from` every way, larger than sparks and slower to
/// go.
fn shards(
    commands: &mut Commands,
    rng: &mut impl Rng,
    (mesh, material): (&Handle<Mesh>, &Handle<StandardMaterial>),
    from: Vec3,
    count: usize,
) {
    for _ in 0..count {
        let out = Vec3::new(
            rng.gen_range(-1.0..1.0),
            rng.gen_range(-0.6..0.6),
            rng.gen_range(-1.0..1.0),
        );
        commands.queue(spawn_particle(
            mesh.clone(),
            material.clone(),
            from,
            rng.gen_range(0.5..0.8),
            rng.gen_range(0.07..0.12),
            out * 3.0,
        ));
    }
}

/// The pale arc of a sweep across what stands at `at`, seen from `eye`.
fn arc(
    commands: &mut Commands,
    (mesh, material): (&Handle<Mesh>, &Handle<StandardMaterial>),
    at: Vec3,
    eye: Vec3,
) {
    for (from, velocity) in sweep_arc(at, eye) {
        commands.queue(spawn_particle(
            mesh.clone(),
            material.clone(),
            from,
            0.35,
            0.12,
            velocity,
        ));
    }
}

/// Shows each blow of a player on another on the player struck, where it is drawn (the server's
/// box when it is not), on the side facing its striker: white sparks where it was hurt, more for
/// a finisher, golden for a critical, killing or held blow, a riposte or a perfect parry, blue
/// when its guard stopped it, wooden shards when a shield was knocked down and steel shards when
/// a guard broke, warm embers for a momentum blow; dust and shards of stone all around a player
/// splatted against a wall, white specks at the feet of one up in a tech, dust at the feet of one
/// shaken by a plunge (and embers) or swept by a slide (and white sparks). The local player
/// struck in first person sees none: they would burst in its eyes, and the hit marker and the
/// camera tell it.
#[allow(clippy::too_many_arguments)]
pub fn show_player_strikes(
    mut commands: Commands,
    mut struck: MessageReader<PlayerStruckSeen>,
    mut sparks: ResMut<StrikeSparks>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    players: Query<(&Player, &Transform, Has<CurrentPlayerMarker>)>,
    view_mode: Option<Res<ViewMode>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        struck.clear();
        return;
    };
    let first_person = view_mode.is_none_or(|mode| *mode == ViewMode::FirstPerson);
    let mut rng = rand::thread_rng();
    for PlayerStruckSeen(blow) in struck.read() {
        let drawn = |id| {
            players
                .iter()
                .find(|(player, ..)| player.id == id)
                .map(|(_, transform, local)| (transform.translation, local))
        };
        let (at, local) = drawn(blow.target).unwrap_or((blow.at, false));
        if local && first_person {
            continue;
        }
        let from = drawn(blow.striker).map_or(at, |(from, _)| from);
        let point = impact_point(at, from);
        let looks = materials_of(&mut sparks, &mut meshes, &mut materials);
        let mesh = &looks.mesh;
        let (material, count) = match blow.kind {
            StruckKind::Splat => {
                shards(
                    &mut commands,
                    &mut rng,
                    (mesh, &looks.dust),
                    at,
                    SPLAT_SHARDS,
                );
                (&looks.white, PLAIN_SPARKS)
            }
            StruckKind::Tech => {
                let feet = at - Vec3::Y * PLAYER_HEIGHT * 0.45;
                burst(
                    &mut commands,
                    &mut rng,
                    (mesh, &looks.white),
                    feet,
                    TECH_SPECKS,
                );
                continue;
            }
            StruckKind::Plunge | StruckKind::Sweep | StruckKind::Shove => {
                let feet = at - Vec3::Y * PLAYER_HEIGHT * 0.45;
                shards(
                    &mut commands,
                    &mut rng,
                    (mesh, &looks.dust),
                    feet,
                    FEET_DUST,
                );
                if blow.kind == StruckKind::Plunge {
                    (&looks.ember, PLUNGE_EMBERS)
                } else {
                    (&looks.white, PLAIN_SPARKS)
                }
            }
            StruckKind::Momentum => (&looks.ember, MOMENTUM_EMBERS),
            StruckKind::Plain => (&looks.white, PLAIN_SPARKS),
            StruckKind::Finisher => (&looks.white, FINISHER_SPARKS),
            StruckKind::Critical | StruckKind::Riposte | StruckKind::Held => {
                (&looks.gold, CRITICAL_SPARKS)
            }
            StruckKind::Kill => (&looks.gold, KILL_SPARKS),
            StruckKind::Backstab => (&looks.gold, FINISHER_SPARKS),
            StruckKind::Hooked => {
                shards(
                    &mut commands,
                    &mut rng,
                    (mesh, &looks.steel),
                    point,
                    SHARDS / 2,
                );
                (&looks.blue, PLAIN_SPARKS)
            }
            StruckKind::PerfectParry => (&looks.gold, PERFECT_SPARKS),
            StruckKind::Parried | StruckKind::Shielded => (&looks.blue, PARRIED_SPARKS),
            // A blow dodged meets nothing: its whoosh is all
            StruckKind::Dodged => continue,
            StruckKind::ShieldDown | StruckKind::GuardBroken => {
                let shard = if blow.kind == StruckKind::ShieldDown {
                    &looks.wood
                } else {
                    &looks.steel
                };
                shards(&mut commands, &mut rng, (&looks.mesh, shard), point, SHARDS);
                (&looks.blue, PARRIED_SPARKS)
            }
        };
        burst(
            &mut commands,
            &mut rng,
            (&looks.mesh, material),
            point,
            count,
        );
    }
}

pub fn show_strikes(
    mut commands: Commands,
    mut hurts: MessageReader<MobHurt>,
    mut sparks: ResMut<StrikeSparks>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        hurts.clear();
        return;
    };
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    for hurt in hurts.read() {
        let Some(strike) = hurt.struck else {
            continue;
        };
        let SparkLooks {
            mesh, gold, white, ..
        } = materials_of(&mut sparks, &mut meshes, &mut materials);
        let size = hurt.kind.size();
        match strike {
            Strike::Critical => {
                let top = hurt.at + Vec3::Y * size.y * 0.3;
                burst(
                    &mut commands,
                    &mut rng,
                    (&mesh, &gold),
                    top,
                    CRITICAL_SPARKS,
                );
            }
            Strike::Sweep => {
                let eye = eye.unwrap_or(hurt.at + Vec3::Z * 3.0);
                arc(&mut commands, (&mesh, &white), hurt.at, eye);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arc_of_a_sweep_crosses_the_mob_from_one_side_to_the_other() {
        let at = Vec3::new(0.0, 1.0, -3.0);
        let arc = sweep_arc(at, Vec3::new(0.0, 1.6, 0.0));
        let (first, last) = (arc[0].0, arc[arc.len() - 1].0);
        // From one side of the mob to the other, at its height
        assert!(first.x * last.x < 0.0, "{first} {last}");
        assert!(arc.iter().all(|(p, _)| p.y == at.y && p.distance(at) < 2.0));
    }

    #[test]
    fn a_blow_on_a_player_bursts_on_the_side_facing_its_striker() {
        let at = Vec3::new(10.0, 64.0, 10.0);
        let east = impact_point(at, at + Vec3::new(3.0, 0.0, 0.0));
        let west = impact_point(at, at + Vec3::new(-3.0, 0.5, 0.0));
        assert!(east.x > at.x && west.x < at.x, "{east} {west}");
        assert!(east.y > at.y && east.y < at.y + PLAYER_HEIGHT / 2.0);
        // A striker standing in the target bursts in its middle
        assert_eq!(impact_point(at, at).xz(), at.xz());
    }
}
