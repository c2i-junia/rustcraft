//! The panel of the group of the official network, in the column at the top left of the screen,
//! under the effects (`ServerToClientMessage::Party`): its members, the leader first, each with
//! a mark of where it is (in the lobby, in a game, offline), and a hint of who chooses the game;
//! then the invites the player has not answered. The winner of a Game Night wears its crown
//! before its name, each member its Braise level (`♦7`), and the leader is told how to start one
//! (`/night`). The server sends it in a lobby only and takes
//! it away in a game, so that it stays out of the way of a round.

use bevy::prelude::*;
use shared::messages::{PartyPanelMember, PartyPanelPlace, PartyPanelView};

use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::corner::TopLeftColumn;
use crate::ui::hud::round_intro::{EMBER, GOLD};
use crate::ui::menus::game_night::CROWN;
use crate::ui::menus::profile::level_label;
use crate::ui::theme;

/// How opaque the ground of the panel is, as the side panel's.
const GROUND_ALPHA: f32 = 0.6;

/// The mark before each member: a character of the pixel font.
const MARK: &str = "•";

/// The group the server sent last; `None` once taken away.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PartyPanel(pub Option<PartyPanelView>);

/// The node of the panel in the top-left column; its children are drawn again each time the
/// group changes.
#[derive(Component)]
pub struct PartyPanelRoot;

/// Forgets the group of an earlier session.
pub fn forget_party(mut party: ResMut<PartyPanel>) {
    party.0 = None;
}

/// Spawns the panel in the top-left column, under the effects.
pub fn spawn_party_panel(mut commands: Commands, corner: Single<Entity, With<TopLeftColumn>>) {
    commands.spawn((
        PartyPanelRoot,
        Name::new("Group"),
        DespawnOnExit(GameState::Game),
        ChildOf(*corner),
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

/// The colour of the mark of a member where it is.
fn place_colour(place: PartyPanelPlace) -> Color {
    match place {
        PartyPanelPlace::Lobby => theme::ok(),
        PartyPanelPlace::Game => theme::accent(),
        PartyPanelPlace::Offline => theme::muted(),
    }
}

/// What the panel says of a member after its name: whether it leads, and where it is.
pub fn member_detail(member: &PartyPanelMember) -> String {
    let place = tr(match member.place {
        PartyPanelPlace::Lobby => "party.place.lobby",
        PartyPanelPlace::Game => "party.place.game",
        PartyPanelPlace::Offline => "party.place.offline",
    });
    if member.leader {
        format!("{} · {place}", tr("party.panel.leader"))
    } else {
        place.to_string()
    }
}

/// Draws the panel again when the server changed the group, or when the HUD was spawned again.
pub fn draw_party_panel(
    mut commands: Commands,
    party: Res<PartyPanel>,
    roots: Query<(Entity, Ref<PartyPanelRoot>)>,
    assets: Res<AssetServer>,
) {
    for (root, marker) in &roots {
        if !party.is_changed() && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some(party) = &party.0 else {
            continue;
        };
        let font = assets.load(FONT_PATH);
        let text = |text: &str, color: Color| {
            (
                Text::new(text),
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
                    padding: UiRect::all(px(theme::space_s())),
                    row_gap: px(theme::space_xs()),
                    min_width: px(160.),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        if !party.members.is_empty() {
            commands.spawn((
                text(tr("party.panel.title"), theme::accent()),
                ChildOf(panel),
            ));
        }
        for member in &party.members {
            let row = commands
                .spawn((
                    Node {
                        column_gap: px(theme::space_s()),
                        align_items: AlignItems::Baseline,
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(panel),
                ))
                .id();
            commands.spawn((text(MARK, place_colour(member.place)), ChildOf(row)));
            commands.spawn((text(&level_label(member.level), EMBER), ChildOf(row)));
            let name_colour = match member.place {
                PartyPanelPlace::Offline => theme::muted(),
                _ if member.you => theme::accent_hi(),
                _ => theme::text(),
            };
            // the winner of a Game Night wears its crown
            let (name, name_colour) = if member.crown {
                (format!("{CROWN} {}", member.name), GOLD)
            } else {
                (member.name.clone(), name_colour)
            };
            commands.spawn((text(&name, name_colour), ChildOf(row)));
            commands.spawn((text(&member_detail(member), theme::muted()), ChildOf(row)));
        }
        let leader = party.members.iter().find(|member| member.leader);
        match leader {
            Some(leader) if leader.you => {
                commands.spawn((text(tr("party.panel.lead"), theme::muted()), ChildOf(panel)));
                commands.spawn((text(tr("party.panel.night"), GOLD), ChildOf(panel)));
            }
            Some(leader) => {
                let hint = trf("party.panel.follow", &[("name", &leader.name)]);
                commands.spawn((text(&hint, theme::muted()), ChildOf(panel)));
            }
            None => {}
        }
        for name in &party.invited_by {
            let invite = trf("party.panel.invite", &[("name", name)]);
            commands.spawn((text(&invite, theme::accent()), ChildOf(panel)));
        }
        if !party.invited_by.is_empty() {
            commands.spawn((
                text(tr("party.panel.accept"), theme::muted()),
                ChildOf(panel),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::corner::spawn_top_left_column;

    fn member(name: &str, leader: bool, you: bool, place: PartyPanelPlace) -> PartyPanelMember {
        PartyPanelMember {
            name: name.to_string(),
            leader,
            you,
            place,
            crown: name == "Alex",
            level: name.len() as u32 + 2,
        }
    }

    /// A pair in the lobby, the player led by its friend (who won a Game Night), a third member
    /// in a game, and an invite from someone else.
    fn group() -> PartyPanelView {
        PartyPanelView {
            members: vec![
                member("Alex", true, false, PartyPanelPlace::Lobby),
                member("Blair", false, true, PartyPanelPlace::Lobby),
                member("Casey", false, false, PartyPanelPlace::Game),
                member("Dana", false, false, PartyPanelPlace::Offline),
            ],
            invited_by: vec!["Eden".to_string()],
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<PartyPanel>()
            .add_systems(Startup, (spawn_top_left_column, spawn_party_panel).chain())
            .add_systems(Update, draw_party_panel);
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    /// Every text of the panel, in order.
    fn shown(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<PartyPanelRoot>>()
            .single(world)
            .unwrap();
        let mut texts = Vec::new();
        let mut stack = vec![root];
        while let Some(entity) = stack.pop() {
            if let Some(text) = world.get::<Text>(entity) {
                texts.push(text.0.clone());
            }
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter().rev());
            }
        }
        texts
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_panel() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden
            .world_mut()
            .insert_resource(PartyPanel(Some(group())));
        golden.run_system(spawn_top_left_column);
        golden.run_system(spawn_party_panel);
        golden.run_system(draw_party_panel);
        golden.wait_for_fonts();
        golden.assert_matches("party_panel");
    }

    #[test]
    fn the_panel_shows_the_group_the_server_sent_last_and_goes_with_it() {
        let mut app = app();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(PartyPanel(Some(group())));
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "Group",
                "•",
                "♦6",
                "\u{265B} Alex",
                "leader · in the lobby",
                "•",
                "♦7",
                "Blair",
                "in the lobby",
                "•",
                "♦7",
                "Casey",
                "in a game",
                "•",
                "♦6",
                "Dana",
                "offline",
                "Alex chooses the game",
                "Eden invites you",
                "/party accept to join",
            ]
        );
        // the leader is told the group follows it; an invite alone shows without a group
        let mut led = group();
        led.members[0].you = true;
        led.members[1].you = false;
        app.insert_resource(PartyPanel(Some(led)));
        app.update();
        let texts = shown(&mut app);
        assert!(texts.contains(&"Take a portal: the group follows".to_string()));
        assert!(texts.contains(&"/night: a Game Night, 5 games and a finale".to_string()));
        let invited = PartyPanelView {
            members: vec![],
            invited_by: vec!["Eden".to_string()],
        };
        app.insert_resource(PartyPanel(Some(invited)));
        app.update();
        assert_eq!(
            shown(&mut app),
            ["Eden invites you", "/party accept to join"]
        );
        app.insert_resource(PartyPanel(None));
        app.update();
        assert!(shown(&mut app).is_empty());
    }
}
