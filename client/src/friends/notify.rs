//! What changed from one view of the friends to the next, told to the player: the hub keeps no
//! queue of notifications, the game compares the views (`rustcraft_protocol::friends`).

use rustcraft_protocol::friends::{FriendsView, PlayInvite};
use uuid::Uuid;

/// Something worth a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// This player asks to be friends.
    Request(String),
    /// So many requests wait, on the first view after the game started or logged in.
    Requests(usize),
    /// This player accepted the request sent to it: they are friends now.
    Accepted(String),
    /// This friend came online.
    Online { account: Uuid, name: String },
    /// A friend invites the player to play.
    Invite(PlayInvite),
}

/// What changed from `before` to `after`. The first view (`before` is `None`) tells only what
/// waits for the player: the requests, in one notice, and the invites; a friend coming online is
/// told only when `online` and never on the first view.
pub fn notices(before: Option<&FriendsView>, after: &FriendsView, online: bool) -> Vec<Notice> {
    let mut found = Vec::new();
    let Some(before) = before else {
        match after.incoming.as_slice() {
            [] => {}
            [one] => found.push(Notice::Request(one.player.name.clone())),
            many => found.push(Notice::Requests(many.len())),
        }
        found.extend(after.invites.iter().cloned().map(Notice::Invite));
        return found;
    };
    for request in &after.incoming {
        let known = before
            .incoming
            .iter()
            .any(|old| old.player.account == request.player.account);
        if !known {
            found.push(Notice::Request(request.player.name.clone()));
        }
    }
    for friend in &after.friends {
        let was = before
            .friends
            .iter()
            .find(|old| old.account == friend.account);
        match was {
            None => {
                let asked = before
                    .outgoing
                    .iter()
                    .any(|request| request.player.account == friend.account);
                if asked {
                    found.push(Notice::Accepted(friend.name.clone()));
                }
            }
            Some(was) if online && !was.is_online() && friend.is_online() => {
                found.push(Notice::Online {
                    account: friend.account,
                    name: friend.name.clone(),
                });
            }
            Some(_) => {}
        }
    }
    for invite in &after.invites {
        let old = before
            .invites
            .iter()
            .find(|old| old.from.account == invite.from.account);
        // sent again since: it started anew
        if old.is_none_or(|old| invite.sent_secs < old.sent_secs) {
            found.push(Notice::Invite(invite.clone()));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use rustcraft_protocol::friends::{Friend, FriendRequest, Player, Presence};

    use super::*;

    fn player(id: u128, name: &str) -> Player {
        Player {
            account: Uuid::from_u128(id),
            name: name.into(),
        }
    }

    fn request(id: u128, name: &str) -> FriendRequest {
        FriendRequest {
            player: player(id, name),
            sent_secs: 10,
        }
    }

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

    fn invite(id: u128, name: &str, sent_secs: u64) -> PlayInvite {
        PlayInvite {
            from: player(id, name),
            place: Presence::Lobby,
            sent_secs,
            expires_secs: 300 - sent_secs,
        }
    }

    const OFFLINE: Presence = Presence::Offline { seen_secs: None };

    #[test]
    fn the_first_view_tells_what_waits_and_nobody_coming_online() {
        let view = FriendsView {
            friends: vec![friend(1, "Casey", Presence::Lobby)],
            incoming: vec![request(2, "Robin"), request(3, "Sam")],
            invites: vec![invite(1, "Casey", 20)],
            ..Default::default()
        };
        assert_eq!(
            notices(None, &view, true),
            [Notice::Requests(2), Notice::Invite(invite(1, "Casey", 20))]
        );
        let one = FriendsView {
            incoming: vec![request(2, "Robin")],
            ..Default::default()
        };
        assert_eq!(notices(None, &one, true), [Notice::Request("Robin".into())]);
        assert!(notices(None, &FriendsView::default(), true).is_empty());
    }

    #[test]
    fn a_new_request_an_accepted_one_and_a_friend_coming_online_are_told() {
        let before = FriendsView {
            friends: vec![friend(1, "Casey", OFFLINE)],
            outgoing: vec![request(4, "Alex")],
            ..Default::default()
        };
        let after = FriendsView {
            friends: vec![
                friend(1, "Casey", Presence::Menus),
                friend(4, "Alex", Presence::Lobby),
            ],
            incoming: vec![request(2, "Robin")],
            ..Default::default()
        };
        assert_eq!(
            notices(Some(&before), &after, true),
            [
                Notice::Request("Robin".into()),
                Notice::Online {
                    account: Uuid::from_u128(1),
                    name: "Casey".into()
                },
                Notice::Accepted("Alex".into()),
            ]
        );
        // muted: nobody coming online
        assert_eq!(
            notices(Some(&before), &after, false),
            [
                Notice::Request("Robin".into()),
                Notice::Accepted("Alex".into())
            ]
        );
        // nothing new the next time
        assert!(notices(Some(&after), &after, true).is_empty());
    }

    #[test]
    fn a_friend_accepted_by_the_player_or_going_offline_is_not_told() {
        let before = FriendsView {
            friends: vec![friend(1, "Casey", Presence::Lobby)],
            incoming: vec![request(2, "Robin")],
            ..Default::default()
        };
        let after = FriendsView {
            friends: vec![
                friend(1, "Casey", OFFLINE),
                friend(2, "Robin", Presence::Menus),
            ],
            ..Default::default()
        };
        assert!(notices(Some(&before), &after, true).is_empty());
    }

    #[test]
    fn an_invite_is_told_once_and_again_when_sent_anew() {
        let before = FriendsView {
            invites: vec![invite(1, "Casey", 20)],
            ..Default::default()
        };
        let later = FriendsView {
            invites: vec![invite(1, "Casey", 23)],
            ..Default::default()
        };
        assert!(notices(Some(&before), &later, true).is_empty());
        let anew = FriendsView {
            invites: vec![invite(1, "Casey", 1)],
            ..Default::default()
        };
        assert_eq!(
            notices(Some(&later), &anew, true),
            [Notice::Invite(invite(1, "Casey", 1))]
        );
    }
}
