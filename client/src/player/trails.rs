//! The trail of a blade (`docs/design/combat.md`, B4): for a moment after each swing of a weapon
//! (`blows::Swung`), small glowing specks are left along the path of its tip, in the colour of
//! the swinger's team (`PlayerTeams`), or a pale neutral one. Everyone sees the trails of the
//! others' swings on their models; the local player sees its own along the item of its view model
//! in first person.
//!
//! The glow of a charge (C2): while a player charges a held blow, or winds up a finisher, under
//! crossing blades, golden specks rise from the tip of its blade, for everyone to read it.

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::players::{Player, ViewMode};

use super::blows::{PoseHold, Swung};
use super::hand::{Grip, HeldItemMesh, ItemHolder, ViewModelFrame};
use super::off_hand::OffHandHolder;
use super::{CurrentPlayerMarker, PlayerTeams};
use crate::portal::particles::Particle;
use crate::portal::VIEW_MODEL_LAYER;
use crate::state::GameState;

/// How long a trail is drawn after a swing, in seconds: most of the strike of the arm.
const TRAIL_SECONDS: f32 = 0.22;
/// How long a speck of a trail lasts, shrinking, in seconds.
const SPECK_SECONDS: f32 = 0.16;
/// How big a speck is and how far apart they are laid, in blocks, on a model.
const SPECK_SIZE: f32 = 0.07;
const SPECK_SPACING: f32 = 0.09;
/// The same in the frame of the view model, drawn a tenth of the size and as near the eye.
const VIEW_SPECK_SIZE: f32 = 0.006;
const VIEW_SPECK_SPACING: f32 = 0.008;
/// The most specks laid in a frame for a trail: a slow frame leaves a sparser trail, not more.
const MOST_SPECKS: usize = 6;
/// How often a charging blade throws a speck of its glow, in seconds, and how far up they rise,
/// in blocks a second.
const GLOW_EVERY: f32 = 0.035;
const GLOW_RISE: f32 = 0.6;
/// The colour of the glow of a charge: gold.
const GLOW: u32 = 0xFFD15A;
/// The tip of the picture of an item held, in its own space: the corner across from its handle
/// (`hand::HANDLE`).
const TIP: Vec3 = Vec3::new(0.42, 0.42, 0.0);

/// The trail of a player in no team: a pale steel.
pub const NEUTRAL: u32 = 0xE8EEF5;
/// The colours of the teams the games name (as `minigame-kit`'s `COLOURS`): Braise and Givre,
/// then jade, amethyst, copper and bone.
const PALETTE: [u32; 6] = [0xFF6A1A, 0x5FE1FF, 0x4ED69A, 0xB07CFF, 0xD4874A, 0xF3E9DC];
const NAMED: [(&str, u32); 11] = [
    ("braise", 0xFF6A1A),
    ("givre", 0x5FE1FF),
    ("jade", 0x4ED69A),
    ("moss", 0x4ED69A),
    ("amethyst", 0xB07CFF),
    ("copper", 0xD4874A),
    ("bone", 0xF3E9DC),
    // the four more teams of Bed Wars (its `common::TEAMS`)
    ("garnet", 0xE8344A),
    ("amber", 0xFFD23F),
    ("pearl", 0xF2F2F2),
    ("coral", 0xFF7FB2),
];

/// The colour of the team named `team`, as `0xRRGGBB`: that of its name in the games (Braise,
/// Givre...), whatever its case or its prefix; another name always has the same colour of the
/// palette.
pub fn team_colour(team: &str) -> u32 {
    let name = team.rsplit('.').next().unwrap_or(team).to_lowercase();
    if let Some((_, colour)) = NAMED.iter().find(|(named, _)| *named == name) {
        return *colour;
    }
    // FNV-1a: the same name gives the same colour on every client
    let hash = name.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    PALETTE[hash as usize % PALETTE.len()]
}

/// A trail being drawn after a swing.
#[derive(Component, Debug)]
pub struct Trail {
    /// The seconds it is still drawn.
    left: f32,
    /// Where the tip was the frame before, in the space the specks are laid in.
    last_tip: Option<Vec3>,
    /// Whether it is laid in the frame of the view model.
    in_view: bool,
    colour: u32,
}

/// The mesh of the specks and their material of each colour, made the first time.
#[derive(Resource, Default)]
pub struct TrailLooks {
    mesh: Option<Handle<Mesh>>,
    materials: HashMap<u32, Handle<StandardMaterial>>,
}

impl TrailLooks {
    /// The mesh of the specks and their material in `colour`.
    fn of(
        &mut self,
        colour: u32,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        let mesh = self
            .mesh
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone();
        let material = self
            .materials
            .entry(colour)
            .or_insert_with(|| {
                let colour =
                    Color::srgb_u8((colour >> 16) as u8, (colour >> 8) as u8, colour as u8);
                materials.add(StandardMaterial {
                    base_color: colour,
                    emissive: colour.to_linear() * 1.5,
                    unlit: true,
                    alpha_mode: AlphaMode::Add,
                    ..default()
                })
            })
            .clone();
        (mesh, material)
    }
}

/// The tip of the blade `player` holds, in the frame of the view model (and that frame) when
/// `in_view`, else in the world on its model.
#[allow(clippy::type_complexity)]
fn blade_tip(
    player: Entity,
    in_view: bool,
    children: &Query<&Children>,
    holders: &Query<(Entity, &ItemHolder), Without<OffHandHolder>>,
    blades: &Query<&GlobalTransform, With<HeldItemMesh>>,
    frame: &Query<(Entity, &GlobalTransform), With<ViewModelFrame>>,
) -> Option<(Vec3, Option<Entity>)> {
    let blade_of = |holder: Entity| {
        children
            .get(holder)
            .ok()?
            .iter()
            .find_map(|child| blades.get(child).ok())
    };
    if in_view {
        let (frame, frame_at) = frame.single().ok()?;
        holders
            .iter()
            .filter(|(_, holder)| holder.grip == Grip::FirstPerson)
            .find_map(|(holder, _)| blade_of(holder))
            .map(|blade| {
                let tip = blade.transform_point(TIP);
                (
                    frame_at.affine().inverse().transform_point3(tip),
                    Some(frame),
                )
            })
    } else {
        children
            .iter_descendants(player)
            .filter(|part| {
                holders
                    .get(*part)
                    .is_ok_and(|(_, holder)| holder.grip == Grip::ThirdPerson)
            })
            .find_map(blade_of)
            .map(|blade| (blade.transform_point(TIP), None))
    }
}

/// Starts a trail on each player who swung a weapon, in the colour of its team.
pub fn start_trails(
    mut commands: Commands,
    mut swung: MessageReader<Swung>,
    players: Query<&Player>,
    teams: Res<PlayerTeams>,
) {
    for swing in swung.read() {
        let colour = players
            .get(swing.entity)
            .ok()
            .and_then(|player| teams.0.get(&player.id))
            .map_or(NEUTRAL, |team| team_colour(team));
        commands.entity(swing.entity).try_insert(Trail {
            left: TRAIL_SECONDS,
            last_tip: None,
            in_view: false,
            colour,
        });
    }
}

/// Lays the specks of each trail along the path of the tip of the blade since the frame before:
/// on the model of the player, or in the view model for the local player in first person. A
/// trail waits while the pose of its player is held by a blow, and ends after `TRAIL_SECONDS`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_trails(
    mut commands: Commands,
    time: Res<Time>,
    mut trails: Query<(
        Entity,
        &mut Trail,
        Has<CurrentPlayerMarker>,
        Option<&PoseHold>,
    )>,
    children: Query<&Children>,
    holders: Query<(Entity, &ItemHolder), Without<OffHandHolder>>,
    blades: Query<&GlobalTransform, With<HeldItemMesh>>,
    frame: Query<(Entity, &GlobalTransform), With<ViewModelFrame>>,
    view_mode: Res<ViewMode>,
    mut looks: ResMut<TrailLooks>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    for (entity, mut trail, local, hold) in &mut trails {
        if !hold.is_some_and(|hold| hold.0.holds()) {
            trail.left -= time.delta_secs();
        }
        if trail.left <= 0.0 {
            commands.entity(entity).remove::<Trail>();
            continue;
        }
        let in_view = local && *view_mode == ViewMode::FirstPerson;
        let tip = blade_tip(entity, in_view, &children, &holders, &blades, &frame);
        let Some((tip, frame)) = tip else {
            continue;
        };
        let last = match trail.last_tip.replace(tip) {
            Some(last) if trail.in_view == in_view => last,
            _ => {
                trail.in_view = in_view;
                continue;
            }
        };
        let (size, spacing) = if in_view {
            (VIEW_SPECK_SIZE, VIEW_SPECK_SPACING)
        } else {
            (SPECK_SIZE, SPECK_SPACING)
        };
        let count = ((tip.distance(last) / spacing).ceil() as usize).min(MOST_SPECKS);
        if count == 0 {
            continue;
        }
        let (mesh, material) = looks.of(trail.colour, &mut meshes, &mut materials);
        for i in 1..=count {
            let at = last.lerp(tip, i as f32 / count as f32);
            let mut speck = commands.spawn((
                Particle::new(SPECK_SECONDS, size, Vec3::ZERO),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(at).with_scale(Vec3::splat(size)),
                NotShadowCaster,
                DespawnOnExit(GameState::Game),
            ));
            if let Some(frame) = frame {
                speck.insert((RenderLayers::layer(VIEW_MODEL_LAYER), ChildOf(frame)));
            }
        }
    }
}

/// Throws the golden specks of the glow from the blade of each player charging a held blow,
/// winding up a finisher or diving in a plunge (`Fencing::charging`, `Fencing::winding_up`,
/// `Fencing::plunging`), rising and fading.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn glow_charges(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(Entity, &Player, Has<CurrentPlayerMarker>)>,
    children: Query<&Children>,
    holders: Query<(Entity, &ItemHolder), Without<OffHandHolder>>,
    blades: Query<&GlobalTransform, With<HeldItemMesh>>,
    frame: Query<(Entity, &GlobalTransform), With<ViewModelFrame>>,
    view_mode: Res<ViewMode>,
    mut looks: ResMut<TrailLooks>,
    mut since: Local<HashMap<Entity, f32>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let mut glowing = Vec::new();
    for (entity, player, local) in &players {
        let fencing = &player.fencing;
        if !(fencing.charging() || fencing.winding_up() || fencing.plunging) {
            continue;
        }
        glowing.push(entity);
        let wait = since.entry(entity).or_insert(0.0);
        *wait -= time.delta_secs();
        if *wait > 0.0 {
            continue;
        }
        *wait = GLOW_EVERY;
        let in_view = local && *view_mode == ViewMode::FirstPerson;
        let Some((tip, frame)) = blade_tip(entity, in_view, &children, &holders, &blades, &frame)
        else {
            continue;
        };
        let (size, rise) = if in_view {
            (VIEW_SPECK_SIZE * 1.4, GLOW_RISE / 10.0)
        } else {
            (SPECK_SIZE * 1.4, GLOW_RISE)
        };
        let (mesh, material) = looks.of(GLOW, &mut meshes, &mut materials);
        let mut speck = commands.spawn((
            Particle::new(SPECK_SECONDS * 2.0, size, Vec3::Y * rise),
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(tip).with_scale(Vec3::splat(size)),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
        if let Some(frame) = frame {
            speck.insert((RenderLayers::layer(VIEW_MODEL_LAYER), ChildOf(frame)));
        }
    }
    since.retain(|entity, _| glowing.contains(entity));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_of_the_games_trails_in_its_own_colour_whatever_its_case() {
        assert_eq!(team_colour("Braise"), 0xFF6A1A);
        assert_eq!(team_colour("givre"), 0x5FE1FF);
        assert_eq!(team_colour("bedwars.team.amethyst"), 0xB07CFF);
        assert_eq!(team_colour("coral"), 0xFF7FB2);
    }

    #[test]
    fn another_team_always_trails_in_the_same_colour_of_the_palette() {
        let colour = team_colour("Red Lions");
        assert_eq!(colour, team_colour("red lions"));
        assert!(PALETTE.contains(&colour));
        assert_ne!(colour, NEUTRAL);
    }
}
