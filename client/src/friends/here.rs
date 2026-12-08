//! Which friends are where the player could go or already is: on the official network, in a
//! realm of the Realms tab, or among the players of the world it plays in. The Multiplayer
//! screen marks the places its friends are in, and the name plates mark the friends met in a
//! world. Only what the hub told of them counts: a guess shows nothing rather than a wrong mark.

use std::collections::HashSet;

use rustcraft_protocol::friends::{Friend, FriendsView, Presence};

use crate::i18n::{tr, trf};

use super::presence::game_name;

/// How many friends the detail pane names one per line; the others are counted.
pub const NAMED_IN_PANE: usize = 4;

/// The friends on the official network now, in a lobby or in a game, in the order of the view.
pub fn on_official(view: &FriendsView) -> Vec<&Friend> {
    view.friends
        .iter()
        .filter(|friend| matches!(friend.presence, Presence::Lobby | Presence::Game { .. }))
        .collect()
}

/// The friends in the realm named `name`, one of the realms named `listed` (those the player may
/// join, the only ones whose name the hub tells). The hub tells a realm by its name alone: when
/// two of `listed` share it (in any case), it cannot tell which, and none is marked.
pub fn in_realm<'a>(view: &'a FriendsView, name: &str, listed: &[&str]) -> Vec<&'a Friend> {
    let namesakes = listed
        .iter()
        .filter(|other| other.to_lowercase() == name.to_lowercase())
        .count();
    if namesakes > 1 {
        return Vec::new();
    }
    view.friends
        .iter()
        .filter(|friend| {
            matches!(&friend.presence, Presence::Realm { name: Some(theirs) } if theirs == name)
        })
        .collect()
}

/// The names of the friends, in lower case, for `is_friend`.
pub fn friend_names(view: &FriendsView) -> HashSet<String> {
    view.friends
        .iter()
        .map(|friend| friend.name.to_lowercase())
        .collect()
}

/// Whether the player named `name` in a world is one of `friends` (`friend_names`): the names of
/// the accounts are unique whatever their case.
pub fn is_friend(friends: &HashSet<String>, name: &str) -> bool {
    !name.is_empty() && friends.contains(&name.to_lowercase())
}

/// What a card says of the friends in its place: "Casey is here", "3 friends here"; `None`
/// without any.
pub fn card_line(friends: &[&Friend]) -> Option<String> {
    match friends {
        [] => None,
        [friend] => Some(trf("friends.here.one", &[("name", &friend.name)])),
        _ => Some(trf("friends.here.many", &[("count", &friends.len())])),
    }
}

/// The names of `friends`, as the tooltip of a card lists them: "Casey, Robin".
pub fn names_line(friends: &[&Friend]) -> String {
    friends
        .iter()
        .map(|friend| friend.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the detail pane says of the friends in its place: its heading, then a line per friend
/// (with where it is on the official network when `whereabouts`), the last ones counted.
pub fn pane_lines(friends: &[&Friend], whereabouts: bool) -> Vec<String> {
    if friends.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![match friends.len() {
        1 => tr("friends.here.title_one").to_string(),
        count => trf("friends.here.title", &[("count", &count)]),
    }];
    // the last line counts those left when it would name only one
    let named = if friends.len() > NAMED_IN_PANE {
        NAMED_IN_PANE - 1
    } else {
        friends.len()
    };
    for friend in &friends[..named] {
        let place = match &friend.presence {
            Presence::Lobby if whereabouts => Some(tr("friends.here.lobby").to_string()),
            Presence::Game { game, .. } if whereabouts => Some(game_name(game)),
            _ => None,
        };
        lines.push(match place {
            Some(place) => format!("{} \u{b7} {place}", friend.name),
            None => friend.name.clone(),
        });
    }
    if named < friends.len() {
        let more = friends.len() - named;
        lines.push(trf("friends.here.more", &[("count", &more)]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn friend(id: u128, name: &str, presence: Presence) -> Friend {
        Friend {
            account: Uuid::from_u128(id),
            name: name.into(),
            presence,
            joinable: false,
            level: None,
            friends_for_secs: 0,
        }
    }

    fn realm(name: Option<&str>) -> Presence {
        Presence::Realm {
            name: name.map(str::to_string),
        }
    }

    fn view() -> FriendsView {
        FriendsView {
            friends: vec![
                friend(1, "Casey", Presence::Lobby),
                friend(
                    2,
                    "Robin",
                    Presence::Game {
                        game: "bedwars".into(),
                        phase: Some("waiting".into()),
                    },
                ),
                friend(3, "Sam", realm(Some("Home"))),
                friend(4, "Alex", realm(None)),
                friend(5, "Lou", Presence::Offline { seen_secs: None }),
                friend(6, "Max", Presence::Menus),
                friend(7, "Kim", realm(Some("home"))),
            ],
            ..Default::default()
        }
    }

    fn names<'a>(friends: &[&'a Friend]) -> Vec<&'a str> {
        friends.iter().map(|friend| friend.name.as_str()).collect()
    }

    #[test]
    fn the_official_server_counts_the_friends_in_its_lobbies_and_games() {
        let view = view();
        assert_eq!(names(&on_official(&view)), ["Casey", "Robin"]);
        assert!(on_official(&FriendsView::default()).is_empty());
    }

    #[test]
    fn a_realm_counts_the_friends_the_hub_says_are_in_it_by_its_exact_name() {
        let view = view();
        let listed = ["Home", "Castle"];
        assert_eq!(names(&in_realm(&view, "Home", &listed)), ["Sam"]);
        assert!(in_realm(&view, "Castle", &listed).is_empty());
        // a realm whose name the hub hides is none of them
        assert!(in_realm(&view, "", &listed).is_empty());
    }

    #[test]
    fn two_realms_of_the_same_name_mark_no_friend() {
        let view = view();
        assert!(in_realm(&view, "Home", &["Home", "Castle", "Home"]).is_empty());
        assert!(in_realm(&view, "Home", &["Home", "HOME"]).is_empty());
        assert!(in_realm(&view, "Castle", &["Home", "Castle", "Home"]).is_empty());
    }

    #[test]
    fn a_player_is_a_friend_by_its_name_in_any_case() {
        let friends = friend_names(&view());
        assert!(is_friend(&friends, "casey"));
        assert!(is_friend(&friends, "ROBIN"));
        assert!(!is_friend(&friends, "Stranger"));
        assert!(!is_friend(&friends, ""));
        assert!(!is_friend(&friend_names(&FriendsView::default()), "Casey"));
    }

    #[test]
    fn the_card_names_one_friend_and_counts_more() {
        let view = view();
        let all: Vec<&Friend> = view.friends.iter().collect();
        assert_eq!(card_line(&[]), None);
        assert_eq!(card_line(&all[..1]), Some("Casey is here".into()));
        assert_eq!(card_line(&all[..2]), Some("2 friends here".into()));
        assert_eq!(names_line(&all[..2]), "Casey, Robin");
    }

    #[test]
    fn the_pane_names_the_friends_and_counts_those_beyond_its_room() {
        let view = view();
        let all: Vec<&Friend> = view.friends.iter().collect();
        assert!(pane_lines(&[], true).is_empty());
        assert_eq!(
            pane_lines(&all[..2], true),
            [
                "2 friends here",
                "Casey \u{b7} Lobby",
                "Robin \u{b7} Bed Wars"
            ]
        );
        assert_eq!(pane_lines(&all[2..3], false), ["1 friend here", "Sam"]);
        let many = pane_lines(&all, false);
        assert_eq!(
            many,
            ["7 friends here", "Casey", "Robin", "Sam", "and 4 more"]
        );
    }
}
