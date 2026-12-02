//! The progression of the players of the official network, as this server hands it to their
//! clients: the hub counts it all (`hub/src/network/progression.rs`), and its answers become the
//! views of the messages here. The experience of a round comes with the credit of its results
//! (`Mods::progress`), and shows on them; the levels come with the groups (`super::party`), and
//! show on the names; the profile comes to `/profile`.

use rustcraft_protocol::api::{Challenge, NetworkProfile, RoundProgress, Trophy, TrophyTier};
use shared::messages::{
    ChallengeView, GameBestView, ProfileView, RoundProgressView, TrophyTierView, TrophyView,
};

pub fn trophy_view(trophy: &Trophy) -> TrophyView {
    TrophyView {
        id: trophy.id.clone(),
        game: trophy.game.clone(),
        tier: match trophy.tier {
            TrophyTier::Bronze => TrophyTierView::Bronze,
            TrophyTier::Silver => TrophyTierView::Silver,
            TrophyTier::Gold => TrophyTierView::Gold,
        },
        unlocked: trophy.unlocked,
    }
}

pub fn challenge_view(challenge: &Challenge) -> ChallengeView {
    ChallengeView {
        id: challenge.id.clone(),
        game: challenge.game.clone(),
        progress: challenge.progress,
        goal: challenge.goal,
        done: challenge.done,
        xp: challenge.xp,
        shards: challenge.shards,
        partner: challenge.partner.clone(),
    }
}

/// The progression of a round as its results show it.
pub fn progress_view(progress: &RoundProgress) -> RoundProgressView {
    RoundProgressView {
        xp_before: progress.xp_before,
        xp_after: progress.xp_after,
        lines: progress
            .xp_lines
            .iter()
            .map(|line| (line.reason.clone(), line.xp))
            .collect(),
        trophies: progress.trophies.iter().map(trophy_view).collect(),
        challenges: progress.challenges.iter().map(challenge_view).collect(),
    }
}

/// The profile of the player `name` as its screen shows it.
pub fn profile_view(name: &str, profile: &NetworkProfile) -> ProfileView {
    ProfileView {
        name: name.to_string(),
        xp: profile.xp,
        shards: profile.coins,
        played: profile.played,
        wins: profile.wins,
        crown: profile.crown,
        trophies: profile.trophies.iter().map(trophy_view).collect(),
        challenges: profile.challenges.iter().map(challenge_view).collect(),
        games: profile
            .games
            .iter()
            .map(|game| GameBestView {
                game: game.game.clone(),
                played: game.played,
                wins: game.wins,
                best_score: game.best_score,
                best_time_ms: game.best_time_ms,
            })
            .collect(),
    }
}
