//! The side panel of each phase.

use rustcraft_modapi::PlayerId;

use crate::game::{Ctx, Member, Phase, Role, Settings, Standing, TICKS_PER_SECOND};

/// The lines a side panel shows at most.
pub const MAX_LINES: usize = 15;
/// The characters a line, or the title, shows at most.
pub const MAX_CHARS: usize = 40;

/// `text` cut to [`MAX_CHARS`] characters.
pub fn clip(text: &str) -> String {
    text.chars().take(MAX_CHARS).collect()
}

/// `lines` cut to [`MAX_LINES`] lines of [`MAX_CHARS`] characters.
pub fn clip_lines(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .take(MAX_LINES)
        .map(|line| clip(&line))
        .collect()
}

/// `ticks` as `m:ss`.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks / TICKS_PER_SECOND;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The panel while the players gather; `ready` are those who said so (`/start`).
pub fn waiting(
    settings: &Settings,
    members: &[Member],
    ready: &[PlayerId],
    countdown: Option<u64>,
) -> Vec<String> {
    let gathered: Vec<&Member> = members
        .iter()
        .filter(|member| member.connected && member.role == Role::Participant)
        .collect();
    let count = gathered.len();
    let voted = gathered
        .iter()
        .filter(|member| member.bot || ready.contains(&member.id))
        .count();
    let mut lines = vec![
        format!("Players: {count}/{}", settings.max_players),
        format!("Ready: {voted}/{count}"),
        String::new(),
    ];
    match countdown {
        Some(ticks) => lines.push(format!("Starting in {}s", ticks.div_ceil(TICKS_PER_SECOND))),
        None => {
            let missing = (settings.min_players as usize).saturating_sub(count);
            lines.push("Waiting for players".to_string());
            lines.push(format!("{missing} more to start"));
        }
    }
    lines.push(String::new());
    lines.push("/start when ready".to_string());
    lines.push("/lobby to leave".to_string());
    lines
}

/// The panel while the intro card shows: the players, and that the round is about to start.
pub fn intro(members: &[Member]) -> Vec<String> {
    let count = members
        .iter()
        .filter(|member| member.connected && member.alive())
        .count();
    vec![
        format!("Players: {count}"),
        String::new(),
        "Get ready!".to_string(),
    ]
}

/// The panel of the round, by default: the time, the players left, and each team's.
pub fn default_playing(ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
    let mut lines = vec![
        format!("Time: {}", clock(ctx.elapsed_ticks())),
        format!("Alive: {}", ctx.alive().len()),
    ];
    for (index, name) in ctx.settings().teams.iter().enumerate() {
        let alive = ctx
            .team(index)
            .into_iter()
            .filter(|&player| ctx.is_alive(player))
            .count();
        lines.push(format!("{name}: {alive} alive"));
    }
    lines.push(String::new());
    if ctx.is_alive(viewer) {
        if let Some(team) = ctx.team_of(viewer) {
            lines.push(format!("Team: {}", ctx.settings().teams[team]));
        }
    } else {
        lines.push("Spectating".to_string());
    }
    lines
}

/// The panel of the podium: the first three, and the place of `viewer`.
pub fn podium(ctx: &Ctx, standings: &[Standing], viewer: PlayerId) -> Vec<String> {
    let mut lines = vec!["Game over".to_string(), String::new()];
    for standing in standings.iter().take(3) {
        lines.push(format!(
            "{}. {} ({})",
            standing.placement,
            ctx.name(standing.player),
            standing.score
        ));
    }
    if let Some(mine) = standings.iter().find(|standing| standing.player == viewer) {
        lines.push(String::new());
        lines.push(format!("You: #{}", mine.placement));
    }
    if let Phase::Ending { left } = ctx.phase() {
        lines.push(String::new());
        lines.push(format!("Lobby in {}s", left.div_ceil(TICKS_PER_SECOND)));
    }
    lines
}
