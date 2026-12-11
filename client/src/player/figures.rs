//! The statues of the Hall of Records of the official network's lobby
//! (`ServerToClientMessage::Figures`): the holder of the record of each game, and the player
//! crowned by a Game Night, standing still on their plinths in the skin they wore in their last
//! round, a crown of gold on the head of the crowned. Over each, its name and what it holds,
//! shown to a player near enough to read it.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use shared::messages::{FigureHolds, FigureView};
use shared::players::PLAYER_HEIGHT;

use super::ghost::GhostLabel;
use super::model::{skin_material, spawn_player_model};
use super::skin::skin_texture;
use super::{body_transform, spawn_plate};
use crate::i18n::tr;
use crate::state::GameState;
use crate::ui::menus::profile::{game_name, record_text};
use crate::ui::theme;

/// The statues the server last sent.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct Figures(pub Vec<FigureView>);

/// Takes the statues the server sent: the same as those standing leave them standing, as the
/// server sends them again and again, and `stand_figures` builds every statue anew.
pub fn take_figures(figures: Vec<FigureView>) -> impl Command {
    move |world: &mut World| match world.get_resource_mut::<Figures>() {
        Some(mut standing) => {
            standing.set_if_neq(Figures(figures));
        }
        None => world.insert_resource(Figures(figures)),
    }
}

/// A statue standing, and the label over it.
#[derive(Component)]
pub struct Statue;
#[derive(Component)]
pub struct StatueLabel;

/// A label shown only within this many blocks of the camera, and within this angle of where it
/// looks, in radians; of those, only the one looked at most nearly: of the statues side by side,
/// the one looked at says who it is.
#[derive(Component)]
pub struct NearLabel {
    pub reach: f32,
    pub cone: f32,
}

impl NearLabel {
    /// The angle from where the camera `camera` looks to what the label names, at `at`, when the
    /// label may read.
    pub fn looked(&self, camera: &GlobalTransform, at: Vec3) -> Option<f32> {
        let to = at - camera.translation();
        let angle = camera.forward().angle_between(to);
        (to.length() <= self.reach && angle <= self.cone).then_some(angle)
    }
}

/// How far the label of a statue reads, in blocks, and how near where the camera looks.
const LABEL_REACH: f32 = 9.0;
const LABEL_CONE: f32 = 0.3;
/// The gold of the records and of the crown.
const GOLD: Color = Color::srgb(1.0, 0.76, 0.3);

/// What a statue holds, as its label says it: `The Maze · 1:01.0`, `Crowned at Game Night`.
pub fn caption(holds: &FigureHolds) -> String {
    match holds {
        FigureHolds::Record { game, record } => {
            format!("{} · {}", game_name(game), record_text(*record))
        }
        FigureHolds::Crown => tr("hall.crown").to_string(),
    }
}

/// Stands the statues the server sent, in place of those before.
#[allow(clippy::too_many_arguments)]
pub fn stand_figures(
    figures: Res<Figures>,
    statues: Query<Entity, Or<(With<Statue>, With<StatueLabel>)>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    for statue in &statues {
        commands.entity(statue).despawn();
    }
    let gold = materials.add(StandardMaterial {
        base_color: GOLD,
        emissive: LinearRgba::from(GOLD) * 0.4,
        perceptual_roughness: 0.4,
        metallic: 0.8,
        ..default()
    });
    for figure in &figures.0 {
        let texture = skin_texture(&figure.skin, &assets, &mut images);
        let material = materials.add(skin_material(texture));
        let centre = figure.at + Vec3::Y * PLAYER_HEIGHT / 2.0;
        let statue = commands
            .spawn((
                Statue,
                DespawnOnExit(GameState::Game),
                Transform::from_translation(centre)
                    .with_rotation(Quat::from_rotation_y(figure.yaw)),
                Visibility::default(),
                Name::new(format!("Statue {}", figure.name)),
            ))
            .with_children(|parent| {
                parent
                    .spawn((body_transform(PLAYER_HEIGHT, 1.0), Visibility::default()))
                    .with_children(|body| {
                        spawn_player_model(
                            body,
                            &mut meshes,
                            material,
                            PLAYER_HEIGHT,
                            RenderLayers::layer(0),
                        );
                    });
                if figure.holds == FigureHolds::Crown {
                    spawn_crown(parent, &mut meshes, gold.clone());
                }
            })
            .id();
        spawn_label(&mut commands, &assets, statue, figure);
    }
}

/// A crown of gold over the head of a statue: a band, and a point at each corner.
fn spawn_crown(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    gold: Handle<StandardMaterial>,
) {
    let top = PLAYER_HEIGHT / 2.0;
    let band = meshes.add(Cuboid::new(0.56, 0.1, 0.56));
    parent.spawn((
        Mesh3d(band),
        MeshMaterial3d(gold.clone()),
        Transform::from_xyz(0.0, top + 0.03, 0.0),
    ));
    let point = meshes.add(Cuboid::new(0.1, 0.12, 0.1));
    for (x, z) in [(-0.23, -0.23), (0.23, -0.23), (-0.23, 0.23), (0.23, 0.23)] {
        parent.spawn((
            Mesh3d(point.clone()),
            MeshMaterial3d(gold.clone()),
            Transform::from_xyz(x, top + 0.14, z),
        ));
    }
}

/// The name over a statue, and what it holds under it in gold.
fn spawn_label(commands: &mut Commands, assets: &AssetServer, statue: Entity, figure: &FigureView) {
    let label = spawn_plate(
        commands,
        assets,
        statue,
        &figure.name,
        theme::text(),
        Some((caption(&figure.holds), GOLD)),
    );
    commands.entity(label).insert((
        // shown in first person too, as a ghost's: it is never the player's own
        GhostLabel,
        StatueLabel,
        NearLabel {
            reach: LABEL_REACH,
            cone: LABEL_CONE,
        },
    ));
}

/// Forgets the statues of an earlier session.
pub fn forget_figures(mut figures: ResMut<Figures>) {
    figures.0.clear();
}

#[cfg(test)]
mod tests {
    use shared::messages::RecordView;

    use super::*;

    #[test]
    fn the_same_statues_sent_again_are_not_stood_again() {
        #[derive(Resource, Default)]
        struct Stood(usize);
        let mut app = App::new();
        app.init_resource::<Figures>()
            .init_resource::<Stood>()
            .add_systems(
                Update,
                (|mut stood: ResMut<Stood>| stood.0 += 1).run_if(resource_changed::<Figures>),
            );
        app.update();
        let send = |app: &mut App, name: &str| {
            let figure = FigureView {
                name: name.into(),
                ..default()
            };
            app.world_mut().commands().queue(take_figures(vec![figure]));
            app.update();
            app.world().resource::<Stood>().0
        };
        let first = send(&mut app, "Ada");
        assert_eq!(send(&mut app, "Ada"), first);
        assert_eq!(send(&mut app, "Ada"), first);
        assert!(send(&mut app, "Grace") > first);
    }

    #[test]
    fn a_statue_says_the_game_and_its_record_or_its_crown() {
        crate::i18n::in_language(crate::i18n::Language::English, || {
            let record = |record| FigureHolds::Record {
                game: "course".into(),
                record,
            };
            assert_eq!(
                caption(&record(RecordView::Time(61_000))),
                "The Maze · 1:01.0"
            );
            assert_eq!(
                caption(&record(RecordView::Score(50))),
                "The Maze · 50 points"
            );
            assert_eq!(caption(&record(RecordView::Wins(7))), "The Maze · 7 wins");
            assert_eq!(caption(&FigureHolds::Crown), "Crowned at Game Night");
        });
    }
}
