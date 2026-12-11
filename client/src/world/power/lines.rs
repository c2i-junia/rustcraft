//! The overhead lines as a client sees them (`shared::world::power::lines`): the server tells
//! all of them (`PowerMsg::Lines`), which win over those the client predicted with its wire
//! spool, and they are drawn from the tie of a pole to that of the other, sagging between, as the
//! cables of the ziplines are (`player::zipline::pieces`), thinner and dark. They are drawn
//! again only when they change.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use shared::features::FeatureCodec;
use shared::messages::FeatureMessage;
use shared::world::power::{PowerMsg, POWER_FEATURE};
use shared::world::ChunkMap;

use crate::player::zipline::pieces;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// How thick a line is drawn, in blocks.
const THICKNESS: f32 = 0.035;
/// The colour of a line: a dark, insulated wire.
const WIRE: Color = Color::srgb(0.07, 0.07, 0.08);

/// A piece of a line, drawn by `draw_lines`, which keeps as many as the lines need.
#[derive(Component)]
pub struct LinePiece;

/// The `PowerLines::version` drawn, and the mesh and the material of the lines, made once.
#[derive(Resource, Default)]
pub struct DrawnLines {
    version: Option<u64>,
    assets: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
}

/// Takes the lines the server told in `msg` into `blocks`, in place of those known: whether it
/// told the lines. They are known at once, whatever the state of the game, for the server tells
/// them as a player joins, before the world shows.
pub fn receive_lines(blocks: &mut ChunkMap, msg: &FeatureMessage) -> bool {
    if msg.feature != POWER_FEATURE {
        return false;
    }
    match PowerMsg::decode(msg) {
        Ok(PowerMsg::Lines(lines)) => {
            blocks.power_lines_mut().replace(lines);
            true
        }
        _ => false,
    }
}

/// Draws every line of the world when they changed.
pub fn draw_lines(
    mut commands: Commands,
    world: Res<ClientWorldMap>,
    mut drawn: ResMut<DrawnLines>,
    mut pieces_drawn: Query<(&mut Transform, &mut Visibility), With<LinePiece>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let lines = world.blocks.power_lines();
    if drawn.version == Some(lines.version()) {
        return;
    }
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    drawn.version = Some(lines.version());
    let mut wanted = lines
        .iter()
        .flat_map(|line| {
            let (a, b) = line.ends();
            pieces(a, b)
        })
        .map(|piece| {
            let length = piece.scale.z;
            piece.with_scale(Vec3::new(THICKNESS, THICKNESS, length))
        });
    for (mut transform, mut visibility) in &mut pieces_drawn {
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
    let (mesh, material) = drawn
        .assets
        .get_or_insert_with(|| {
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: WIRE,
                    perceptual_roughness: 0.7,
                    ..default()
                }),
            )
        })
        .clone();
    for piece in wanted {
        commands.spawn((
            LinePiece,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            piece,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// The pieces drawn go with the game left: the next game draws its lines afresh.
pub fn forget_lines(mut drawn: ResMut<DrawnLines>) {
    drawn.version = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::power::PowerLine;

    #[test]
    fn the_lines_told_replace_the_lines_known_and_other_messages_change_nothing() {
        let mut blocks = ChunkMap::default();
        let predicted = PowerLine::new(IVec3::ZERO, IVec3::new(8, 0, 0));
        blocks.power_lines_mut().insert(predicted);
        let told = PowerLine::new(IVec3::new(0, 4, 0), IVec3::new(0, 4, 12));
        let msg = PowerMsg::Lines(vec![told]).encode().unwrap();
        assert!(receive_lines(&mut blocks, &msg));
        let known: Vec<PowerLine> = blocks.power_lines().iter().copied().collect();
        assert_eq!(known, vec![told]);

        let arc = PowerMsg::Arc {
            from: Vec3::ZERO,
            to: Vec3::X,
        }
        .encode()
        .unwrap();
        assert!(!receive_lines(&mut blocks, &arc));
        assert!(blocks.power_lines().contains(&told));
    }
}
