//! What the mods have the clients draw in the world (`scenery` of the mod API): floating labels
//! (`labels`), the films of light of the portals (`films`), the marks on the mobs and blocks a
//! right click uses (`marks`), the players shut in ice (`frost`), and the veil over the screen of a player standing in a film
//! (`veil`). The server sends all of it at the join, then what changes
//! (`ServerToClientMessage::Scenery`), kept here; each part draws it from this resource.

use std::collections::HashMap;

use bevy::prelude::*;
use shared::messages::{InteractMark, PlayerId, PortalFilm, SceneryChange, SceneryLabel};
use shared::world::MobId;

use crate::state::GameState;

pub mod films;
pub mod frost;
pub mod labels;
pub mod marks;
pub mod veil;

/// The scenery of the server, as it was last told.
#[derive(Resource, Default, Debug)]
pub struct Scenery {
    pub labels: HashMap<String, SceneryLabel>,
    pub films: HashMap<String, PortalFilm>,
    pub mobs: HashMap<MobId, InteractMark>,
    pub blocks: HashMap<IVec3, InteractMark>,
    /// The players drawn frozen, and for how long, in ms.
    pub frozen: HashMap<PlayerId, u32>,
}

impl Scenery {
    /// Applies the changes the server sent, in order.
    pub fn apply(&mut self, changes: Vec<SceneryChange>) {
        for change in changes {
            match change {
                SceneryChange::Label { id, label } => set(&mut self.labels, id, label),
                SceneryChange::Film { id, film } => set(&mut self.films, id, film),
                SceneryChange::MobMark { mob, mark } => set(&mut self.mobs, mob, mark),
                SceneryChange::BlockMark { pos, mark } => set(&mut self.blocks, pos, mark),
                SceneryChange::Frozen { player, ms } => set(&mut self.frozen, player, ms),
            }
        }
    }
}

fn set<K: std::hash::Hash + Eq, V>(map: &mut HashMap<K, V>, key: K, value: Option<V>) {
    match value {
        Some(value) => {
            map.insert(key, value);
        }
        None => {
            map.remove(&key);
        }
    }
}

/// Forgets the scenery of the last server: a new world, or a transfer to another server, sends
/// its own.
fn forget_scenery(mut scenery: ResMut<Scenery>) {
    *scenery = Scenery::default();
}

/// The colour of `rgb`, `0xRRGGBB`.
pub fn color_of(rgb: u32) -> Color {
    Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub fn scenery_plugin(app: &mut App) {
    app.init_resource::<Scenery>()
        .add_systems(OnEnter(GameState::PreGameLoading), forget_scenery)
        .add_systems(OnExit(GameState::Game), forget_scenery);
    labels::plugin(app);
    films::plugin(app);
    frost::plugin(app);
    marks::plugin(app);
    veil::plugin(app);
}

#[cfg(test)]
mod tests {
    use super::films::{sync_films, FilmMaterial, FilmSheet};
    use super::labels::{face_labels, sync_labels, LabelSprite, LABELS_DRAWN_PER_FRAME};
    use super::marks::{hint_text, show_hint, sync_cues, AimHint, AimedMark, MarkCue, MarkTarget};
    use super::*;
    use shared::messages::{FilmStyle, LangText};

    fn text(key: &str) -> LangText {
        LangText {
            key: key.to_string(),
            args: Vec::new(),
        }
    }

    fn label(key: &str) -> SceneryLabel {
        SceneryLabel {
            pos: Vec3::new(0.0, 80.0, 0.0),
            text: text(key),
            color: 0xFFC14D,
            size: 2.5,
            max_distance: 128.0,
            subtitle: Some(text("2-8")),
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<FilmMaterial>()
            .init_resource::<Scenery>()
            .add_systems(Update, (sync_labels, sync_films));
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    fn sprites(app: &mut App) -> Vec<(String, String)> {
        let mut sprites = app.world_mut().query::<&LabelSprite>();
        sprites
            .iter(app.world())
            .map(|sprite| (sprite.id.clone(), sprite.texts.0.clone()))
            .collect()
    }

    #[test]
    fn a_label_is_drawn_changed_and_taken_away() {
        let mut app = app();
        let set = |app: &mut App, label: Option<SceneryLabel>| {
            let id = "lobby/replica".to_string();
            app.world_mut()
                .resource_mut::<Scenery>()
                .apply(vec![SceneryChange::Label { id, label }]);
            app.update();
        };
        set(&mut app, Some(label("Replica")));
        assert_eq!(
            sprites(&mut app),
            [("lobby/replica".into(), "Replica".into())]
        );
        // moved only: the same entity
        let entity = |app: &mut App| {
            let mut q = app
                .world_mut()
                .query_filtered::<Entity, With<LabelSprite>>();
            q.single(app.world()).unwrap()
        };
        let before = entity(&mut app);
        let mut moved = label("Replica");
        moved.pos.y = 90.0;
        set(&mut app, Some(moved));
        assert_eq!(entity(&mut app), before);
        let mut q = app.world_mut().query::<(&LabelSprite, &Transform)>();
        assert_eq!(q.single(app.world()).unwrap().1.translation.y, 90.0);
        // its text changed: drawn again
        set(&mut app, Some(label("The Wall")));
        assert_eq!(
            sprites(&mut app),
            [("lobby/replica".into(), "The Wall".into())]
        );
        set(&mut app, None);
        assert!(sprites(&mut app).is_empty());
    }

    #[test]
    fn many_labels_are_drawn_over_a_few_frames_and_none_is_lost() {
        let mut app = app();
        let count = LABELS_DRAWN_PER_FRAME * 3;
        app.world_mut().resource_mut::<Scenery>().apply(
            (0..count)
                .map(|i| SceneryChange::Label {
                    id: format!("lobby/{i}"),
                    label: Some(label(&format!("Pad {i}"))),
                })
                .collect(),
        );
        app.update();
        let first = sprites(&mut app).len();
        assert!(first > 0 && first <= LABELS_DRAWN_PER_FRAME, "{first}");
        for _ in 0..count {
            app.update();
        }
        let mut drawn: Vec<_> = sprites(&mut app).into_iter().map(|(id, _)| id).collect();
        drawn.sort();
        drawn.dedup();
        assert_eq!(drawn.len(), count);
    }

    #[test]
    fn a_label_shown_again_reuses_its_image() {
        let mut app = app();
        let set = |app: &mut App, label: Option<SceneryLabel>| {
            let id = "lobby/replica".to_string();
            app.world_mut()
                .resource_mut::<Scenery>()
                .apply(vec![SceneryChange::Label { id, label }]);
            app.update();
        };
        set(&mut app, Some(label("Replica")));
        let images = |app: &App| app.world().resource::<Assets<Image>>().len();
        let drawn = images(&app);
        set(&mut app, None);
        set(&mut app, Some(label("Replica")));
        assert_eq!(sprites(&mut app).len(), 1);
        assert_eq!(images(&app), drawn);
        // another text is drawn
        set(&mut app, Some(label("The Wall")));
        assert!(images(&app) > drawn);
    }

    #[test]
    fn a_still_camera_leaves_the_labels_unchanged() {
        #[derive(Resource, Default)]
        struct Turned(bool);
        let mut app = app();
        app.init_resource::<Turned>().add_systems(
            Update,
            (
                face_labels,
                |labels: Query<Ref<Transform>, With<LabelSprite>>, mut turned: ResMut<Turned>| {
                    turned.0 = labels.iter().any(|transform| transform.is_changed());
                },
            )
                .chain()
                .after(sync_labels),
        );
        let look = |from: Vec3| {
            GlobalTransform::from(
                Transform::from_translation(from).looking_at(Vec3::new(0.0, 80.0, 0.0), Vec3::Y),
            )
        };
        let camera = app
            .world_mut()
            .spawn((
                crate::camera::CameraController::default(),
                look(Vec3::new(20.0, 80.0, 0.0)),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Scenery>()
            .apply(vec![SceneryChange::Label {
                id: "lobby/replica".into(),
                label: Some(label("Replica")),
            }]);
        app.update();
        // the visibility the rendering plugins would require
        let sprites: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<LabelSprite>>()
            .iter(app.world())
            .collect();
        for sprite in sprites {
            app.world_mut()
                .entity_mut(sprite)
                .insert(Visibility::default());
        }
        // turned to the camera, then left as it is
        app.update();
        assert!(app.world().resource::<Turned>().0, "turned to the camera");
        app.update();
        assert!(
            !app.world().resource::<Turned>().0,
            "turned by a still camera"
        );
        // the camera turns: the label with it
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            look(Vec3::new(0.0, 80.0, 20.0));
        app.update();
        assert!(app.world().resource::<Turned>().0);
    }

    #[test]
    fn a_film_is_drawn_and_taken_away() {
        let mut app = app();
        let film = PortalFilm {
            min: Vec3::new(0.0, 64.0, 0.0),
            max: Vec3::new(4.0, 69.0, 0.2),
            color: 0x9B5CFF,
            style: FilmStyle::Prism,
        };
        app.world_mut()
            .resource_mut::<Scenery>()
            .apply(vec![SceneryChange::Film {
                id: "lobby/gate".into(),
                film: Some(film),
            }]);
        app.update();
        let mut sheets = app.world_mut().query::<(&FilmSheet, &Transform)>();
        let (sheet, transform) = sheets.single(app.world()).unwrap();
        assert_eq!(sheet.id, "lobby/gate");
        assert_eq!(transform.translation, Vec3::new(2.0, 66.5, 0.1));
        app.world_mut()
            .resource_mut::<Scenery>()
            .apply(vec![SceneryChange::Film {
                id: "lobby/gate".into(),
                film: None,
            }]);
        app.update();
        let mut sheets = app.world_mut().query::<&FilmSheet>();
        assert_eq!(sheets.iter(app.world()).count(), 0);
    }

    #[test]
    fn a_mark_has_a_cue_and_its_hint_shows_when_it_is_aimed() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<Scenery>()
            .init_resource::<AimedMark>();
        crate::i18n::on_the_test_thread(&mut app);
        let mark = InteractMark {
            prompt: text("Talk"),
            color: 0x5FE1FF,
        };
        let pos = IVec3::new(3, 64, -2);
        app.world_mut()
            .resource_mut::<Scenery>()
            .apply(vec![SceneryChange::BlockMark {
                pos,
                mark: Some(mark.clone()),
            }]);
        app.add_systems(Startup, marks::setup_looks)
            .add_systems(Update, (sync_cues, show_hint).chain());
        // the hint, hidden, with its two texts
        app.world_mut()
            .spawn((AimHint, Visibility::Hidden))
            .with_children(|hint| {
                hint.spawn((Text::new(""), marks::HintKey))
                    .with_child((TextSpan::new(""), marks::HintPrompt));
            });
        app.update();
        let mut cues = app.world_mut().query::<&MarkCue>();
        let cues: Vec<MarkTarget> = cues.iter(app.world()).map(|cue| cue.target).collect();
        assert_eq!(cues, [MarkTarget::Block(pos)]);
        let shown = |app: &mut App| {
            let mut q = app
                .world_mut()
                .query_filtered::<&Visibility, With<AimHint>>();
            *q.single(app.world()).unwrap() != Visibility::Hidden
        };
        assert!(!shown(&mut app));

        app.insert_resource(AimedMark(Some((MarkTarget::Block(pos), mark.clone()))));
        app.update();
        assert!(shown(&mut app));
        let mut keys = app
            .world_mut()
            .query_filtered::<&Text, With<marks::HintKey>>();
        let key = keys.single(app.world()).unwrap().0.clone();
        let mut prompts = app
            .world_mut()
            .query_filtered::<&TextSpan, With<marks::HintPrompt>>();
        let prompt = prompts.single(app.world()).unwrap().0.clone();
        assert_eq!(key + &prompt, "[Right click] Talk");
        assert_eq!(hint_text(&mark).1, "Talk");

        app.insert_resource(AimedMark(None));
        app.update();
        assert!(!shown(&mut app));
    }
}
