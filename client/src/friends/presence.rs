//! How the friends' screen tells where a friend is: the line under its name, the colour of its
//! dot, and how long ago something was, in the language of the game.

use bevy::prelude::Color;
use rustcraft_protocol::friends::{Friend, Presence};

use crate::i18n::{tr, trf};
use crate::ui::theme;

/// The line under the name of a friend: "In the lobby of the official server", "Playing Bed
/// Wars · waiting", "Hosting their world · 2/4", "Offline · seen 3 h ago"...
pub fn presence_line(presence: &Presence) -> String {
    match presence {
        Presence::Offline { seen_secs: None } => tr("friends.presence.offline").to_string(),
        Presence::Offline {
            seen_secs: Some(secs),
        } => trf("friends.presence.seen", &[("ago", &ago(*secs))]),
        Presence::Menus => tr("friends.presence.menus").to_string(),
        Presence::Solo => tr("friends.presence.solo").to_string(),
        Presence::Lobby => tr("friends.presence.lobby").to_string(),
        Presence::Game { game, phase } => {
            let playing = trf("friends.presence.game", &[("game", &game_name(game))]);
            match phase {
                Some(phase) => format!("{playing} \u{b7} {}", phase_name(phase)),
                None => playing,
            }
        }
        Presence::Realm { name: Some(name) } => trf("friends.presence.realm", &[("realm", name)]),
        Presence::Realm { name: None } => tr("friends.presence.a_realm").to_string(),
        Presence::Hosting { guests, max } => trf(
            "friends.presence.hosting",
            &[("guests", guests), ("max", max)],
        ),
        // the hub hides the host from those it must not be shown to
        Presence::Guest { host } if host.is_empty() => {
            tr("friends.presence.guest_hidden").to_string()
        }
        Presence::Guest { host } => trf("friends.presence.guest", &[("host", host)]),
        Presence::Elsewhere => tr("friends.presence.elsewhere").to_string(),
    }
}

/// The name of a game of the official network: its `<game>.name` text, else its id with a
/// capital, for a game this build does not know.
pub fn game_name(game: &str) -> String {
    let key = format!("{game}.name");
    let name = tr(&key);
    if name != key {
        return name.to_string();
    }
    let mut chars = game.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A phase of a game, as the hub names it (`waiting`, `playing`...): its text, else the word.
fn phase_name(phase: &str) -> String {
    let key = format!("friends.phase.{phase}");
    let name = tr(&key);
    if name == key {
        phase.replace('_', " ")
    } else {
        name.to_string()
    }
}

/// How a friend's dot looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dot {
    /// Online, in the menus, in a world or a realm: green.
    Online,
    /// In a game of the official network, busy: amber.
    Busy,
    /// Grey.
    Offline,
}

impl Dot {
    pub fn of(friend: &Friend) -> Self {
        match &friend.presence {
            Presence::Offline { .. } => Dot::Offline,
            // a game that takes players is one to join
            Presence::Game { .. } if !friend.joinable => Dot::Busy,
            _ => Dot::Online,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Dot::Online => theme::ok(),
            Dot::Busy => theme::accent(),
            Dot::Offline => theme::muted(),
        }
    }
}

/// How long ago `secs` seconds is: "just now", "5 min ago", "3 h ago", "2 d ago".
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => tr("friends.ago.now").to_string(),
        60..3_600 => trf("friends.ago.minutes", &[("count", &(secs / 60))]),
        3_600..86_400 => trf("friends.ago.hours", &[("count", &(secs / 3_600))]),
        _ => trf("friends.ago.days", &[("count", &(secs / 86_400))]),
    }
}

/// How long something still runs: "4 min", "30 s".
pub fn left(secs: u64) -> String {
    if secs >= 60 {
        trf("friends.left.minutes", &[("count", &secs.div_ceil(60))])
    } else {
        trf("friends.left.seconds", &[("count", &secs)])
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn friend(presence: Presence, joinable: bool) -> Friend {
        Friend {
            account: Uuid::from_u128(1),
            name: "Casey".into(),
            presence,
            joinable,
            level: None,
            friends_for_secs: 0,
        }
    }

    #[test]
    fn each_place_reads_as_a_sentence() {
        let line = |presence| presence_line(&presence);
        assert_eq!(line(Presence::Lobby), "In the lobby of the official server");
        assert_eq!(
            line(Presence::Game {
                game: "bedwars".into(),
                phase: Some("waiting".into())
            }),
            "Playing Bed Wars \u{b7} waiting"
        );
        assert_eq!(
            line(Presence::Game {
                game: "unknown_game".into(),
                phase: None
            }),
            "Playing Unknown_game"
        );
        assert_eq!(
            line(Presence::Realm {
                name: Some("Foo".into())
            }),
            "In the realm \"Foo\""
        );
        assert_eq!(line(Presence::Realm { name: None }), "In a realm");
        assert_eq!(
            line(Presence::Hosting { guests: 2, max: 4 }),
            "Hosting their world \u{b7} 2/4"
        );
        assert_eq!(
            line(Presence::Guest {
                host: "Robin".into()
            }),
            "In Robin's world"
        );
        assert_eq!(
            line(Presence::Guest {
                host: String::new()
            }),
            "In a friend's world"
        );
        assert_eq!(line(Presence::Menus), "In the menus");
        assert_eq!(line(Presence::Solo), "Playing alone");
        assert_eq!(line(Presence::Elsewhere), "On another server");
        assert_eq!(line(Presence::Offline { seen_secs: None }), "Offline");
        assert_eq!(
            line(Presence::Offline {
                seen_secs: Some(3 * 3_600 + 50)
            }),
            "Offline \u{b7} seen 3 h ago"
        );
    }

    #[test]
    fn times_are_rounded_to_the_unit_that_reads_best() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(60), "1 min ago");
        assert_eq!(ago(3_599), "59 min ago");
        assert_eq!(ago(7_200), "2 h ago");
        assert_eq!(ago(3 * 86_400 + 5), "3 d ago");
        assert_eq!(left(300), "5 min");
        assert_eq!(left(61), "2 min");
        assert_eq!(left(30), "30 s");
    }

    #[test]
    fn the_dot_is_green_online_amber_in_a_game_and_grey_offline() {
        assert_eq!(Dot::of(&friend(Presence::Lobby, true)), Dot::Online);
        assert_eq!(Dot::of(&friend(Presence::Menus, false)), Dot::Online);
        let game = || Presence::Game {
            game: "floor".into(),
            phase: Some("playing".into()),
        };
        assert_eq!(Dot::of(&friend(game(), false)), Dot::Busy);
        assert_eq!(Dot::of(&friend(game(), true)), Dot::Online);
        assert_eq!(
            Dot::of(&friend(Presence::Offline { seen_secs: None }, false)),
            Dot::Offline
        );
        assert_eq!(Dot::Busy.color(), theme::accent());
    }
}
