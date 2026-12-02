//! The bar at the top of the screen during a round, and the lines of the results, by default.

use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::PlayerId;

use crate::game::{Ctx, ResultLine, Standing, COLOURS, TICKS_PER_SECOND};
use crate::sidebar::clock;

/// The scores the bar shows at most.
pub const MAX_ENTRIES: usize = 6;
/// The colour of an entry that is no one's: the gold of the identity.
pub const GOLD: u32 = 0xFFC14D;

/// The bar by default: the time, then, with teams, the players left of each; without, each
/// participant (greyed once out) while there are at most [`MAX_ENTRIES`], else the players left.
pub fn default_hud(ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
    let mut entries = Vec::new();
    let teams = &ctx.settings().teams;
    if teams.is_empty() {
        let participants = ctx.participants();
        if participants.len() <= MAX_ENTRIES {
            for player in participants {
                entries.push(HudEntry {
                    label: ctx.name(player),
                    value: String::new(),
                    color: ctx.colour_of(player),
                    you: player == viewer,
                    out: !ctx.is_alive(player),
                });
            }
        } else {
            entries.push(HudEntry {
                label: "minigame.hud.alive".to_string(),
                value: format!("{}/{}", ctx.alive().len(), participants.len()),
                color: GOLD,
                you: false,
                out: false,
            });
        }
    } else {
        for (index, name) in teams.iter().enumerate().take(MAX_ENTRIES) {
            let alive = ctx
                .team(index)
                .into_iter()
                .filter(|&player| ctx.is_alive(player))
                .count();
            entries.push(HudEntry {
                label: name.clone(),
                value: alive.to_string(),
                color: COLOURS[index % COLOURS.len()],
                you: ctx.team_of(viewer) == Some(index),
                out: alive == 0,
            });
        }
    }
    Some(RoundHud {
        clock: clock(ctx.elapsed_ticks()),
        urgent: false,
        entries,
        objective: String::new(),
    })
}

/// `ms` as `m:ss.d`, the tenths of a time.
pub fn clock_ms(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}.{}", seconds / 60, seconds % 60, ms % 1000 / 100)
}

/// The line of `standing` by default: its time (`minigame.results.time`) when it finished, else
/// its score (`minigame.results.score`).
pub fn default_result_line(standing: &Standing) -> ResultLine {
    match standing.time_ms {
        Some(ms) => ResultLine {
            score: clock_ms(ms),
            stat: "minigame.results.time".to_string(),
        },
        None => ResultLine {
            score: standing.score.to_string(),
            stat: "minigame.results.score".to_string(),
        },
    }
}

/// The line of a survival (`Ctx::survival_standings`, whose score is the seconds survived): the
/// time survived (`minigame.results.survived`).
pub fn survival_line(standing: &Standing) -> ResultLine {
    let seconds = u64::try_from(standing.score).unwrap_or(0);
    ResultLine {
        score: clock(seconds * TICKS_PER_SECOND),
        stat: "minigame.results.survived".to_string(),
    }
}
