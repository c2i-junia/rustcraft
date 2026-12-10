//! The side panel of each phase. Its lines are keys of the language files with their
//! arguments ([`lang`]), which each client shows in its language, or texts shown as they are.

use rustcraft_modapi::PlayerId;

pub use rustcraft_modapi::client::{lang_line as lang, LANG_MARK};

use crate::game::{Ctx, Member, Phase, Role, Settings, Standing, TICKS_PER_SECOND};

/// The lines a side panel shows at most.
pub const MAX_LINES: usize = 15;
/// The characters a line, or the title, shows at most, its colour tags not counted.
pub const MAX_CHARS: usize = 40;
/// The colour tags of a line (`client::set_sidebar`), which colour what follows them: what the
/// players read leaves them out.
const TAGS: [&str; 8] = [
    "{ember}", "{gold}", "{frost}", "{green}", "{red}", "{grey}", "{white}", "{/}",
];

/// `text` cut to [`MAX_CHARS`] characters of what it reads, its colour tags not counted and
/// never cut, as the server cuts it (`client::set_sidebar`): a line coloured to the full width
/// keeps its last column.
pub fn clip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut left = MAX_CHARS;
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        if left == 0 {
            break;
        }
        if let Some(tag) = TAGS.iter().find(|&&tag| rest.starts_with(tag)) {
            out.push_str(tag);
            rest = &rest[tag.len()..];
        } else {
            out.push(next);
            left -= 1;
            rest = &rest[next.len_utf8()..];
        }
    }
    out
}

/// `lines` cut to [`MAX_LINES`] lines of [`MAX_CHARS`] characters; a line of the language files
/// ([`lang`]) is left whole, each client cutting it once translated.
pub fn clip_lines(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .take(MAX_LINES)
        .map(|line| {
            if line.starts_with(LANG_MARK) {
                line
            } else {
                clip(&line)
            }
        })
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
        .filter(|member| member.always_ready() || ready.contains(&member.id))
        .count();
    let mut lines = vec![
        lang(
            "minigame.sidebar.players_of",
            &[&count.to_string(), &settings.max_players.to_string()],
        ),
        lang(
            "minigame.sidebar.ready",
            &[&voted.to_string(), &count.to_string()],
        ),
        String::new(),
    ];
    match countdown {
        Some(ticks) => lines.push(lang(
            "minigame.sidebar.starting_in",
            &[&ticks.div_ceil(TICKS_PER_SECOND).to_string()],
        )),
        None => {
            let missing = (settings.min_players as usize).saturating_sub(count);
            lines.push(lang("minigame.sidebar.waiting", &[]));
            lines.push(lang(
                "minigame.sidebar.more_to_start",
                &[&missing.to_string()],
            ));
        }
    }
    lines.push(String::new());
    lines.push(lang("minigame.sidebar.start_hint", &[]));
    lines.push(lang("minigame.sidebar.lobby_hint", &[]));
    lines
}

/// The panel while the intro card shows: the players, and that the round is about to start.
pub fn intro(members: &[Member]) -> Vec<String> {
    let count = members
        .iter()
        .filter(|member| member.connected && member.alive())
        .count();
    vec![
        lang("minigame.sidebar.players", &[&count.to_string()]),
        String::new(),
        lang("minigame.sidebar.get_ready", &[]),
    ]
}

/// The panel of the round, by default: the time, the players left, and each team's.
pub fn default_playing(ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
    let mut lines = vec![
        lang("minigame.sidebar.time", &[&clock(ctx.elapsed_ticks())]),
        lang("minigame.sidebar.alive", &[&ctx.alive().len().to_string()]),
    ];
    for (index, name) in ctx.settings().teams.iter().enumerate() {
        let alive = ctx
            .team(index)
            .into_iter()
            .filter(|&player| ctx.is_alive(player))
            .count();
        lines.push(lang(
            "minigame.sidebar.team_alive",
            &[name, &alive.to_string()],
        ));
    }
    lines.push(String::new());
    if ctx.is_alive(viewer) {
        if let Some(team) = ctx.team_of(viewer) {
            lines.push(lang(
                "minigame.sidebar.team",
                &[&ctx.settings().teams[team]],
            ));
        }
    } else {
        lines.push(lang("minigame.spectating", &[]));
    }
    lines
}

/// The panel of the podium: the first three, and the place of `viewer`.
pub fn podium(ctx: &Ctx, standings: &[Standing], viewer: PlayerId) -> Vec<String> {
    let mut lines = vec![lang("minigame.over", &[]), String::new()];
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
        lines.push(lang(
            "minigame.sidebar.your_place",
            &[&mine.placement.to_string()],
        ));
    }
    if let Phase::Ending { left } = ctx.phase() {
        lines.push(String::new());
        lines.push(lang(
            "minigame.sidebar.lobby_in",
            &[&left.div_ceil(TICKS_PER_SECOND).to_string()],
        ));
    }
    lines
}
