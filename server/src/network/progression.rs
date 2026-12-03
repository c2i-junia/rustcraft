//! The progression of the players of the official network, as this server hands it to their
//! clients: the hub counts it all (`hub/src/network/progression.rs`), and its answers become the
//! views of the messages here. The experience of a round comes with the credit of its results
//! (`Mods::progress`), and shows on them; the levels come with the groups (`super::party`), and
//! show on the names; the profile comes to `/profile`, the Workshop to `/workshop`, and what the
//! players wear with the groups too.

use rustcraft_protocol::api::{
    Challenge, HallFigure, HallView, NetworkProfile, RecordValue, Rival, RoundProgress,
    SeasonPhase, SeasonStanding, Trophy, TrophyTier, WorkshopView,
};
use rustcraft_protocol::cosmetics::Looks;
use shared::messages::{
    ChallengeView, FigureHolds, FigureView, GameBestView, LooksView, ProfileView, RecordView,
    RivalView, RoundProgressView, SeasonPhaseView, SeasonProgressView, SeasonView, TrophyTierView,
    TrophyView, WorkshopScreenView,
};
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};

use crate::mods::{HallPlinth, HallSlot};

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
        season: progress.season.as_ref().map(|season| SeasonProgressView {
            number: season.number,
            xp_before: season.xp_before,
            xp_after: season.xp_after,
        }),
    }
}

/// The season of a profile, as its track shows it.
pub fn season_view(season: &SeasonStanding) -> SeasonView {
    SeasonView {
        number: season.number,
        phase: match season.phase {
            SeasonPhase::Upcoming => SeasonPhaseView::Upcoming,
            SeasonPhase::Running => SeasonPhaseView::Running,
            SeasonPhase::Over => SeasonPhaseView::Over,
        },
        week: season.week,
        days: season.days,
        featured: season.featured.clone(),
        xp: season.xp,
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
        cosmetics: profile.cosmetics.clone(),
        looks: looks_view(&profile.looks),
        rivals: profile.rivals.iter().map(rival_view).collect(),
        open_rivals: false,
        season: profile.season.as_ref().map(season_view),
    }
}

/// A record, as the clients show it.
pub fn record_view(record: RecordValue) -> RecordView {
    match record {
        RecordValue::Time(ms) => RecordView::Time(ms),
        RecordValue::Score(score) => RecordView::Score(score),
        RecordValue::Wins(wins) => RecordView::Wins(wins),
    }
}

/// A rival of the Carnet, as the profile shows it.
fn rival_view(rival: &Rival) -> RivalView {
    RivalView {
        name: rival.name.clone(),
        rounds: rival.rounds,
        wins: rival.wins,
        losses: rival.losses,
        streak: rival.streak,
        nemesis: rival.nemesis,
        bests: rival
            .bests
            .iter()
            .map(|best| {
                (
                    best.game.clone(),
                    record_view(best.mine),
                    record_view(best.theirs),
                )
            })
            .collect(),
    }
}

/// The statues of the Hall of Records on `plinths`, as the hub told it: a plinth whose game has
/// no record, or whose crown no one wears, stays bare.
pub fn figures(plinths: &[HallPlinth], hall: &HallView) -> Vec<FigureView> {
    let figure = |plinth: &HallPlinth, holder: &HallFigure, holds: FigureHolds| FigureView {
        at: plinth.at,
        yaw: plinth.yaw,
        skin: match &holder.skin {
            Some(skin) if BUILT_IN_SKINS.contains(&skin.as_str()) => {
                PlayerSkin::BuiltIn(skin.clone())
            }
            _ => PlayerSkin::default(),
        },
        name: holder.name.chars().take(40).collect(),
        holds,
    };
    plinths
        .iter()
        .filter_map(|plinth| match &plinth.slot {
            HallSlot::Record(game) => {
                let record = hall.records.iter().find(|record| &record.game == game)?;
                let holds = FigureHolds::Record {
                    game: game.clone(),
                    record: record_view(record.value),
                };
                Some(figure(plinth, &record.holder, holds))
            }
            HallSlot::Crown(rank) => {
                let holder = hall.crowns.get(usize::try_from(*rank).ok()?)?;
                Some(figure(plinth, holder, FigureHolds::Crown))
            }
        })
        .collect()
}

/// What a player wears, as the clients draw it.
pub fn looks_view(looks: &Looks) -> LooksView {
    LooksView {
        trail: looks.trail.clone(),
        aura: looks.aura.clone(),
        feather: looks.feather.clone(),
        title: looks.title.clone(),
    }
}

/// The Workshop as its screen shows it.
pub fn workshop_view(workshop: &WorkshopView) -> WorkshopScreenView {
    WorkshopScreenView {
        shards: workshop.coins,
        owned: workshop.owned.clone(),
        looks: looks_view(&workshop.looks),
        refused: workshop.refused.clone(),
    }
}
