//! The groups of the official network (`/party`) in the games of teams: the members of a group
//! play in one team. The server knows the group of each player from the hub
//! ([`Host::party`](crate::Host::party), `players.party`); [`deal`] makes the teams of a round from
//! it. The kit deals the teams of [`Settings::teams`](crate::Settings::teams) so; a game that
//! makes its own teams (Bed Wars, Skyblock, The Cage) asks
//! [`Ctx::party_teams`](crate::Ctx::party_teams).

use std::cmp::Reverse;

use rustcraft_modapi::PlayerId;

use crate::{Host, Roster};

/// The team of each player of a round, in their order, from the group each is in (`parties`,
/// none for a player in no group and for a bot) and the team the game deals each when nobody is
/// in a group (`usual`, which sets how many players each team takes):
///
/// - the members of a group go together into a team that has room for them all, the one with
///   the least room that does, the biggest groups first;
/// - a group bigger than any room left is shared over the fewest teams: the most it can into
///   the team with the most room, then the rest likewise;
/// - the others, the players in no group, alone of theirs here, and the bots, keep their usual
///   team while it has room, else take the first place left. Without a group, every player has
///   its usual team: who plays with whom is the game's chance, the order they came in.
pub fn deal(parties: &[Option<String>], usual: &[usize]) -> Vec<usize> {
    let players = parties.len().min(usual.len());
    let mut room = vec![0; usual[..players].iter().max().map_or(0, |&team| team + 1)];
    for &team in &usual[..players] {
        room[team] += 1;
    }
    let mut teams: Vec<Option<usize>> = vec![None; players];
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (index, party) in parties[..players].iter().enumerate() {
        let Some(party) = party.as_deref() else {
            continue;
        };
        match groups.iter_mut().find(|(key, _)| *key == party) {
            Some((_, members)) => members.push(index),
            None => groups.push((party, vec![index])),
        }
    }
    // the biggest first, those of a size in the order their first member came
    groups.sort_by_key(|(_, members)| Reverse(members.len()));
    for (_, members) in groups.iter().filter(|(_, members)| members.len() > 1) {
        let mut left = &members[..];
        while !left.is_empty() {
            let fits = (0..room.len())
                .filter(|&team| room[team] >= left.len())
                .min_by_key(|&team| (room[team], team));
            let most = (0..room.len())
                .filter(|&team| room[team] > 0)
                .max_by_key(|&team| (room[team], Reverse(team)));
            let Some(team) = fits.or(most) else {
                break;
            };
            let taken = left.len().min(room[team]);
            for &index in &left[..taken] {
                teams[index] = Some(team);
            }
            room[team] -= taken;
            left = &left[taken..];
        }
    }
    // those whose usual team the groups filled take the places the groups left
    let others: Vec<usize> = (0..players).filter(|&i| teams[i].is_none()).collect();
    let mut bumped = Vec::new();
    for &index in &others {
        let team = usual[index];
        if room[team] > 0 {
            room[team] -= 1;
            teams[index] = Some(team);
        } else {
            bumped.push(index);
        }
    }
    for index in bumped {
        let team = (0..room.len()).find(|&team| room[team] > 0).unwrap_or(0);
        if let Some(left) = room.get_mut(team) {
            *left = left.saturating_sub(1);
        }
        teams[index] = Some(team);
    }
    teams
        .into_iter()
        .enumerate()
        .map(|(index, team)| team.unwrap_or(usual[index]))
        .collect()
}

/// The group of each of `players`, none for a bot of the kit (a habitant included).
pub(crate) fn of(host: &dyn Host, roster: &Roster, players: &[PlayerId]) -> Vec<Option<String>> {
    players
        .iter()
        .map(|&player| match roster.get(player) {
            Some(member) if member.bot => None,
            _ => host.party(player),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(keys: &[Option<&str>]) -> Vec<Option<String>> {
        keys.iter().map(|key| key.map(str::to_string)).collect()
    }

    /// How many players each team got.
    fn counts(teams: &[usize]) -> Vec<usize> {
        let mut counts = vec![0; teams.iter().max().map_or(0, |&t| t + 1)];
        for &team in teams {
            counts[team] += 1;
        }
        counts
    }

    /// Teams of `per_team` for `players`, dealt in blocks by the order they came (Bed Wars's).
    fn blocks(players: usize, per_team: usize) -> Vec<usize> {
        (0..players).map(|index| index / per_team).collect()
    }

    #[test]
    fn two_members_of_a_group_play_in_one_team_of_duo() {
        // four teams of two, the two friends among loners, wherever they came
        let usual = blocks(8, 2);
        for first in 0..usual.len() {
            for second in (first + 1)..usual.len() {
                let mut keys = vec![None; usual.len()];
                keys[first] = Some("friends");
                keys[second] = Some("friends");
                let teams = deal(&groups(&keys), &usual);
                assert_eq!(teams[first], teams[second], "{first} {second}");
                assert_eq!(counts(&teams), counts(&usual), "every team as it was");
            }
        }
    }

    #[test]
    fn a_group_of_three_in_duo_is_on_two_teams_not_three() {
        let usual = blocks(6, 2);
        for keys in [
            [Some("g"), None, Some("g"), None, Some("g"), None],
            [None, Some("g"), None, Some("g"), None, Some("g")],
            [Some("g"), Some("g"), Some("g"), None, None, None],
        ] {
            let teams = deal(&groups(&keys), &usual);
            let mut theirs: Vec<usize> = (0..keys.len())
                .filter(|&i| keys[i].is_some())
                .map(|i| teams[i])
                .collect();
            theirs.sort_unstable();
            theirs.dedup();
            assert_eq!(theirs.len(), 2, "{keys:?}: {teams:?}");
            assert_eq!(counts(&teams), counts(&usual));
        }
    }

    #[test]
    fn groups_that_fit_each_play_whole_and_apart() {
        // two groups of two and two of three, in four teams of four
        let usual = blocks(16, 4);
        let mut keys = vec![None; usual.len()];
        for (index, key) in [(0, "a"), (5, "a"), (1, "b"), (9, "b"), (2, "c")]
            .into_iter()
            .chain([(7, "c"), (11, "c"), (3, "d"), (4, "d"), (15, "d")])
        {
            keys[index] = Some(key);
        }
        let teams = deal(&groups(&keys), &usual);
        for group in ["a", "b", "c", "d"] {
            let mut theirs: Vec<usize> = (0..keys.len())
                .filter(|&i| keys[i] == Some(group))
                .map(|i| teams[i])
                .collect();
            theirs.dedup();
            assert_eq!(theirs.len(), 1, "group {group}: {teams:?}");
        }
        assert_eq!(counts(&teams), counts(&usual));
    }

    #[test]
    fn without_a_group_two_players_may_be_parted() {
        // nothing moves: each keeps the game's usual team, where two players come apart
        for usual in [blocks(4, 2), (0..4).map(|i| i % 2).collect(), blocks(6, 3)] {
            let alone = vec![None; usual.len()];
            let teams = deal(&alone, &usual);
            assert_eq!(teams, usual);
            assert!(teams.iter().any(|&team| team != teams[0]), "{teams:?}");
        }
        // nor for a member whose group plays elsewhere
        let usual = blocks(4, 2);
        assert_eq!(
            deal(&groups(&[None, Some("away"), None, None]), &usual),
            usual
        );
    }

    #[test]
    fn a_loner_moves_only_when_a_group_took_its_place() {
        // the friends came first and third: one of the second and the fourth moves, not both
        let usual = blocks(4, 2);
        let teams = deal(&groups(&[Some("f"), None, Some("f"), None]), &usual);
        assert_eq!(teams[0], teams[2]);
        let moved = [1, 3].iter().filter(|&&i| teams[i] != usual[i]).count();
        assert!(moved <= 1, "{teams:?}");
    }
}
