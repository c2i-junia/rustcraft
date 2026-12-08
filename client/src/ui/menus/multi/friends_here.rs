//! The friends in the places of the Multiplayer screen: the card of the official server and of
//! each realm says who of the friends is in it ("Casey is here", "2 friends here", the names in
//! its tooltip), and the detail pane names them, with where each plays on the official network.
//! They follow the friends' view as the syncs bring it, without building the cards again.

use bevy::prelude::*;

use super::super::text;
use crate::friends::here::{card_line, in_realm, names_line, on_official, pane_lines};
use crate::friends::Friends;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::tooltip::Tooltip;

/// The side of the pip before the line of a card.
const PIP_SIDE: f32 = 6.0;

/// A place friends may be in.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The official network: its lobbies and its games.
    Official,
    /// The realm `name`, one of the realms named `listed` on the tab.
    Realm { name: String, listed: Vec<String> },
}

/// What says which friends are in `place`: the line of a card, or the lines of the pane. Hidden
/// while none is.
#[derive(Component, Debug)]
pub struct FriendsHere {
    place: Place,
    pane: bool,
    /// The lines shown, to build them again only when they change.
    shown: Option<Vec<String>>,
}

/// The line of a card: a pip and "Casey is here", the names in its tooltip.
pub fn card_friends(place: Place) -> impl Bundle {
    (
        FriendsHere {
            place,
            pane: false,
            shown: None,
        },
        Node {
            display: Display::None,
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: px(theme::space_xs() + 2.0),
            ..default()
        },
    )
}

/// The lines of the pane: "2 friends here", then a line per friend.
pub fn pane_friends(place: Place) -> impl Bundle {
    (
        FriendsHere {
            place,
            pane: true,
            shown: None,
        },
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            margin: UiRect::top(px(theme::space_s())),
            min_width: px(0),
            ..default()
        },
    )
}

pub(super) fn plugin(app: &mut App) {
    // after what spawned the spots, and before the layout: they show filled in their first frame,
    // and the buttons under them never jump
    app.add_systems(
        PostUpdate,
        show_friends_here.before(bevy::ui::UiSystems::Prepare),
    );
}

/// Shows which friends are in each place, once one shows or the view changed.
fn show_friends_here(
    friends: Res<Friends>,
    mut spots: Query<(Entity, &mut FriendsHere, &mut Node)>,
    mut seen: Local<Option<(u64, bool)>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    // a spot just spawned has shown nothing yet
    let fresh = spots.iter().any(|(_, here, _)| here.shown.is_none());
    // a view gone stale says nothing more, without waiting for an answer of the hub
    let key = (friends.revision(), friends.current().is_some());
    if *seen == Some(key) && !fresh {
        return;
    }
    *seen = Some(key);
    let font: Handle<Font> = assets.load(FONT_PATH);
    for (entity, mut here, mut node) in &mut spots {
        let found = match (friends.current(), &here.place) {
            (None, _) => Vec::new(),
            (Some(view), Place::Official) => on_official(view),
            (Some(view), Place::Realm { name, listed }) => {
                let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
                in_realm(view, name, &listed)
            }
        };
        let lines = if here.pane {
            pane_lines(&found, here.place == Place::Official)
        } else {
            card_line(&found)
                .map(|line| vec![line, names_line(&found)])
                .unwrap_or_default()
        };
        if here.shown.as_ref() == Some(&lines) {
            continue;
        }
        let display = if lines.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        // the spot may go in this frame, with the card or the pane built again: then nothing
        let (pane, shown, font) = (here.pane, lines.clone(), font.clone());
        commands
            .entity(entity)
            .queue_silenced(move |mut spot: EntityWorldMut| {
                spot.despawn_related::<Children>();
                spot.remove::<Tooltip>();
                if pane {
                    spot.with_children(|spot| {
                        for (index, line) in shown.iter().enumerate() {
                            let color = if index == 0 {
                                theme::ok()
                            } else {
                                theme::text()
                            };
                            spot.spawn(text(line, theme::font_s(), color, &font));
                        }
                    });
                } else if let [line, names] = shown.as_slice() {
                    spot.with_children(|spot| {
                        spot.spawn((
                            Node {
                                width: px(PIP_SIDE),
                                height: px(PIP_SIDE),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(theme::ok()),
                            Pickable::IGNORE,
                        ));
                        spot.spawn((
                            text(line, theme::font_s(), theme::ok(), &font),
                            Pickable::IGNORE,
                        ));
                    });
                    spot.insert(Tooltip {
                        title: names.clone(),
                        ..default()
                    });
                }
            });
        here.shown = Some(lines);
    }
}
