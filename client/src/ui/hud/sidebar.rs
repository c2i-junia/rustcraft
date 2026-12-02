//! The side panel a mod of the server shows to the local player, on the right of the screen,
//! halfway down: a title over at most 15 lines, which the server cut to 40 characters
//! (`ServerToClientMessage::ModSidebar`). It stays until the server changes it or takes it away,
//! hidden while the waiting room of a mini-game shows in its place (`super::waiting_room`).

use bevy::prelude::*;

use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::waiting_room::WaitingRoom;
use crate::ui::theme;

/// How opaque the ground of the panel is: the world shows through, as behind the chat.
const GROUND_ALPHA: f32 = 0.6;

/// The panel the server sent last: its title and lines; `None` once taken away. Changed by the
/// network, drawn by `draw_sidebar`.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ModSidebar(pub Option<(String, Vec<String>)>);

/// The column at the right of the screen that holds the panel, spawned with the HUD; its
/// children are drawn again each time the panel changes.
#[derive(Component)]
pub struct SidebarRoot;

/// Forgets the panel of an earlier session.
pub fn forget_sidebar(mut sidebar: ResMut<ModSidebar>) {
    sidebar.0 = None;
}

pub fn spawn_sidebar(mut commands: Commands) {
    commands.spawn((
        SidebarRoot,
        Name::new("Sidebar"),
        Node {
            position_type: PositionType::Absolute,
            top: px(0.),
            bottom: px(0.),
            right: percent(1.),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            ..default()
        },
        // under the panels, like the columns of the corners
        GlobalZIndex(-1),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
    ));
}

/// Draws the panel again when the server changed it, when a waiting room came or went, or when
/// the HUD was spawned again.
pub fn draw_sidebar(
    mut commands: Commands,
    sidebar: Res<ModSidebar>,
    room: Option<Res<WaitingRoom>>,
    roots: Query<(Entity, Ref<SidebarRoot>)>,
    assets: Res<AssetServer>,
) {
    let waiting = room.as_ref().is_some_and(|room| room.0.is_some());
    let room_changed = room.as_ref().is_some_and(|room| room.is_changed());
    for (root, marker) in &roots {
        if !sidebar.is_changed() && !room_changed && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some((title, lines)) = &sidebar.0 else {
            continue;
        };
        if waiting {
            continue;
        }
        let font = assets.load(FONT_PATH);
        let text = |text: &str, color: Color| {
            (
                // an empty line keeps its height
                Text::new(if text.is_empty() { " " } else { text }),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(theme::font_s()).into(),
                    ..default()
                },
                TextColor(color),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: theme::bevel_lo(),
                },
                Pickable::IGNORE,
            )
        };
        let panel = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                    row_gap: px(theme::space_xs() / 2.0),
                    min_width: px(160.),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        if !title.is_empty() {
            commands.spawn((
                Node {
                    align_self: AlignSelf::Center,
                    margin: UiRect::bottom(px(theme::space_xs())),
                    ..default()
                },
                text(title, theme::accent()),
                ChildOf(panel),
            ));
        }
        for line in lines {
            commands.spawn((text(line, theme::text()), ChildOf(panel)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sidebar_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<ModSidebar>()
            .add_systems(Startup, spawn_sidebar)
            .add_systems(Update, draw_sidebar);
        app.update();
        app
    }

    /// The texts of the panel, in order: its title, then its lines.
    fn shown(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<SidebarRoot>>()
            .single(world)
            .unwrap();
        let children = |entity: Entity| -> Vec<Entity> {
            world
                .get::<Children>(entity)
                .map(|children| children.to_vec())
                .unwrap_or_default()
        };
        children(root)
            .into_iter()
            .flat_map(children)
            .map(|line| world.get::<Text>(line).unwrap().0.clone())
            .collect()
    }

    fn send(app: &mut App, sidebar: Option<(&str, &[&str])>) {
        app.world_mut().resource_mut::<ModSidebar>().0 = sidebar.map(|(title, lines)| {
            (
                title.to_string(),
                lines.iter().map(|line| line.to_string()).collect(),
            )
        });
        app.update();
    }

    /// The panel of a game, as a mod of the official network fills it: its longest line is
    /// the 40 characters the server lets through.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_panel() {
        let mut golden = crate::ui::golden::UiGolden::new();
        let lines = [
            "",
            "Players left: 7",
            "Floor: 2 of 3",
            "",
            "Coins: 42",
            "Wins: 3",
            "",
            "A line of the forty characters at most..",
            "",
            "rustcraft.example.net",
        ];
        golden.world_mut().insert_resource(ModSidebar(Some((
            "Breaking Ground".into(),
            lines.map(String::from).to_vec(),
        ))));
        golden.run_system(spawn_sidebar);
        golden.run_system(draw_sidebar);
        golden.wait_for_fonts();
        golden.assert_matches("sidebar");
    }

    #[test]
    fn the_panel_shows_what_the_server_sent_last_and_goes_when_taken_away() {
        let mut app = sidebar_app();
        assert!(shown(&mut app).is_empty());
        send(&mut app, Some(("Floor", &["a", "", "b"])));
        assert_eq!(shown(&mut app), ["Floor", "a", " ", "b"]);
        send(&mut app, Some(("Course", &["c"])));
        assert_eq!(shown(&mut app), ["Course", "c"]);
        send(&mut app, None);
        assert!(shown(&mut app).is_empty());
    }
}
