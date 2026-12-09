//! The side panel a mod of the server shows to the local player, on the right of the screen,
//! halfway down: a title over at most 15 lines, which the server cut to 40 characters
//! (`ServerToClientMessage::ModSidebar`), below the minimap. It stays until the server changes it or takes it away,
//! hidden while the waiting room of a mini-game shows in its place (`super::waiting_room`). A
//! title that is a key of the language files, the name of a game, is translated, and so is a
//! line that is a text of the language files (`shared::markup::LANG_MARK`), with its arguments,
//! then cut to the 40 characters. A line coloured with tags (`shared::markup`) is drawn in its
//! parts.

use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;

use crate::i18n::{tr, tr_lang};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::corner::TopRightColumn;
use crate::ui::hud::waiting_room::WaitingRoom;
use crate::ui::markup::spawn_spans;
use crate::ui::theme;

/// The characters a line shows at most, as the server cuts a line of text.
const LINE_CHARS: usize = 40;

/// What `line` reads in the language of the game: a text of the language files translated with
/// its arguments (each a key too, or a text) and cut to `LINE_CHARS`; any other as it is.
pub fn shown_line(line: &str) -> String {
    match shared::markup::parse_lang_line(line) {
        Some((key, args)) => {
            let text = shared::messages::LangText {
                key: key.to_string(),
                args: args.into_iter().map(str::to_string).collect(),
            };
            shared::markup::cut_visible(tr_lang(&text), LINE_CHARS)
        }
        None => line.to_string(),
    }
}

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

/// Keeps the panel's column below the column of the top-right corner (the minimap, the FPS
/// counter), as it was laid out last frame: centred on the whole height, a panel of 15 lines ran
/// under the minimap at 1280 by 720.
pub fn keep_sidebar_below_the_corner(
    corner: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<TopRightColumn>>,
    mut roots: Query<&mut Node, With<SidebarRoot>>,
) {
    let bottom = corner
        .iter()
        .filter(|(node, _, visibility)| visibility.get() && node.size().y > 0.0)
        .map(|(node, transform, _)| {
            (transform.translation.y + node.size().y / 2.0) * node.inverse_scale_factor()
                + theme::space_s()
        })
        .fold(0.0, f32::max);
    let top = px(bottom);
    for mut root in &mut roots {
        if root.top != top {
            root.top = top;
        }
    }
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
        let font = TextFont {
            font: assets.load(FONT_PATH).into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        };
        let text = |text: &str, color: Color| {
            (
                // an empty line keeps its height
                Text::new(if text.is_empty() { " " } else { text }),
                font.clone(),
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
        // a line of colour tags is drawn in its parts
        let coloured = |commands: &mut Commands, entity: Entity, line: &str, color: Color| {
            if spawn_spans(commands, entity, line, &font, color) {
                commands.entity(entity).insert(Text::default());
            }
        };
        if !title.is_empty() {
            let title = tr(title);
            let entity = commands
                .spawn((
                    Node {
                        align_self: AlignSelf::Center,
                        margin: UiRect::bottom(px(theme::space_xs())),
                        ..default()
                    },
                    text(title, theme::accent()),
                    ChildOf(panel),
                ))
                .id();
            coloured(&mut commands, entity, title, theme::accent());
        }
        for line in lines {
            let line = shown_line(line);
            let entity = commands
                .spawn((text(&line, theme::text()), ChildOf(panel)))
                .id();
            coloured(&mut commands, entity, &line, theme::text());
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
        // a line of colour tags reads its parts
        children(root)
            .into_iter()
            .flat_map(children)
            .map(|line| {
                let spans: String = children(line)
                    .into_iter()
                    .map(|span| world.get::<TextSpan>(span).unwrap().0.clone())
                    .collect();
                world.get::<Text>(line).unwrap().0.clone() + &spans
            })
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

    /// The panel of a duel, coloured with the tags of every colour of the palette.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_a_panel_in_colours() {
        let mut golden = crate::ui::golden::UiGolden::new();
        let lines = [
            "",
            "{ember}Braise{/} 3 - 2 {frost}Givre",
            "",
            "{gold}Gold{/}, {green}green{/}, {red}red",
            "{grey}Grey{/} and {white}white",
        ];
        golden.world_mut().insert_resource(ModSidebar(Some((
            "{ember}Le Brasier".into(),
            lines.map(String::from).to_vec(),
        ))));
        golden.run_system(spawn_sidebar);
        golden.run_system(draw_sidebar);
        golden.wait_for_fonts();
        golden.assert_matches("sidebar_colours");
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
        // a game's name, as a key: translated
        send(&mut app, Some(("replica.name", &["d"])));
        assert_eq!(shown(&mut app), [tr("replica.name"), "d"]);
        assert_ne!(tr("replica.name"), "replica.name");
    }

    #[test]
    fn a_line_of_the_language_files_is_translated_with_its_arguments_and_cut() {
        use crate::i18n::{in_language, Language};
        use shared::markup::lang_line;
        in_language(Language::French, || {
            // an argument that is a key is translated too
            let line = lang_line("minigame.sidebar.team_alive", &["bedwars.team.braise", "2"]);
            assert_eq!(shown_line(&line), "Braise : 2 en vie");
            assert_eq!(
                shown_line(&lang_line("minigame.spectating", &[])),
                "Spectateur"
            );
            // a plain line stays as it is
            assert_eq!(shown_line("Kills: 3"), "Kills: 3");
            // cut to the 40 characters once translated, the colour tags not counted
            let long = "x".repeat(60);
            let shown = shown_line(&lang_line("minigame.sidebar.team_alive", &[&long, "1"]));
            assert_eq!(shared::markup::plain(&shown).chars().count(), LINE_CHARS);
        });
        in_language(Language::English, || {
            let line = lang_line("minigame.sidebar.team_alive", &["bedwars.team.braise", "2"]);
            assert_eq!(shown_line(&line), "Braise: 2 alive");
        });
    }

    #[test]
    fn the_columns_of_the_lobby_and_of_the_cage_stay_aligned_in_each_language() {
        use crate::i18n::{in_language, Language};
        use shared::markup::{lang_line, plain};
        for language in Language::ALL {
            in_language(language, || {
                // the lobby: the count of players ends at the same column for every game
                let ends: std::collections::BTreeSet<usize> =
                    ["floor", "bedwars", "skyway", "arena"]
                        .iter()
                        .map(|game| {
                            let line = lang_line(
                                "lobby.sidebar.game",
                                &[game, &format!("{game}.name"), "12"],
                            );
                            plain(&shown_line(&line)).chars().count()
                        })
                        .collect();
                assert_eq!(ends.len(), 1, "{language:?}: {ends:?}");
                // The Cage: each row as wide as the header, whatever the kit
                let header = plain(&shown_line(&lang_line("arena.sidebar.header", &[])));
                for kit in ["blade", "bow", "ember", "frost", "shield"] {
                    let row = lang_line(
                        "arena.sidebar.row",
                        &["{ember}", "Ann", &format!("arena.kit.{kit}"), "45", "1"],
                    );
                    let row = plain(&shown_line(&row));
                    assert_eq!(
                        row.chars().count(),
                        header.chars().count(),
                        "{language:?}: {row:?} under {header:?}"
                    );
                    // the column of the kit starts under its title
                    assert_eq!(
                        row.find(tr(&format!("arena.kit.{kit}"))),
                        header.find("Kit")
                    );
                }
            });
        }
    }

    #[test]
    fn a_line_of_colour_tags_is_drawn_in_its_coloured_parts() {
        let mut app = sidebar_app();
        send(
            &mut app,
            Some(("Duel", &["{ember}Braise{/} 3 - 2 {frost}Givre"])),
        );
        assert_eq!(shown(&mut app), ["Duel", "Braise 3 - 2 Givre"]);
        let world = app.world_mut();
        let colours: Vec<Color> = world
            .query::<(&TextSpan, &TextColor)>()
            .iter(world)
            .map(|(_, colour)| colour.0)
            .collect();
        let ember = crate::ui::markup::tint_color(shared::markup::Tint::Ember);
        let frost = crate::ui::markup::tint_color(shared::markup::Tint::Frost);
        assert_eq!(colours, [ember, theme::text(), frost]);
    }
}
