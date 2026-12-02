//! The Arena's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) for two teams. Each player appears in its team's base with a sword, a
//! bow, arrows and a suit of armour, worn; a death is not the end: it scores an elimination for
//! the team of the killer, and five seconds later the player is back in its base, armed again,
//! whether or not it clicked Respawn. The first team to 20 eliminations wins, or the best score
//! after five minutes.

use common::{Tally, Verdict, Viewer};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, COLOURS, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;

/// The names of the teams on the bar, keys of the language files, in the order of
/// `common::TEAMS`.
const TEAM_KEYS: [&str; 2] = ["arena.team.red", "arena.team.blue"];
/// The ticks left from which the clock of the bar shows red.
const URGENT_TICKS: u64 = 30 * TICKS_PER_SECOND;

/// The arrows each player gets at each appearance.
const ARROWS: u32 = 32;
/// The pieces of armour each player gets, in the order of the armour slots.
const ARMOUR: [&str; 4] = [
    "iron_helmet",
    "iron_chestplate",
    "iron_leggings",
    "iron_boots",
];

/// The state of the round: the equipment, the scores, and the dead who wait to go back.
#[derive(Serialize, Deserialize)]
struct Arena {
    sword: ItemId,
    bow: ItemId,
    arrow: ItemId,
    armour: [ItemId; 4],
    /// The eliminations of each team.
    scores: [i64; 2],
    /// The eliminations and deaths of each player who had one.
    tallies: Vec<(PlayerId, u32, u32)>,
    /// The players who died, with the tick of the round they go back to their base at.
    returning: Vec<(PlayerId, u64)>,
    /// The second of the round the action bars last showed.
    shown_second: Option<u64>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

impl Arena {
    /// Counts an elimination (`kill`) or a death for `player`.
    fn count(&mut self, player: PlayerId, kill: bool) {
        let index = match self.tallies.iter().position(|(id, ..)| *id == player) {
            Some(index) => index,
            None => {
                self.tallies.push((player, 0, 0));
                self.tallies.len() - 1
            }
        };
        let (_, kills, deaths) = &mut self.tallies[index];
        *if kill { kills } else { deaths } += 1;
    }

    fn tally_of(&self, player: PlayerId) -> Tally {
        self.tallies
            .iter()
            .find(|(id, ..)| *id == player)
            .map_or_else(Tally::default, |&(_, kills, deaths)| Tally {
                kills,
                deaths,
            })
    }

    /// Puts `player` in its base, healed, armed and armoured; it comes back to its team's room of
    /// the dead when it dies.
    fn deploy(&self, ctx: &mut Ctx, player: PlayerId) {
        let Some(team) = ctx.team_of(player) else {
            return;
        };
        let slot = ctx
            .team(team)
            .iter()
            .position(|&other| other == player)
            .unwrap_or(0);
        let host = &mut *ctx.host;
        host.clear_inventory(player);
        host.set_health(player, 20);
        host.set_hunger(player, 20);
        // the round breaks and places nothing, and a sword and a bow work in Adventure
        host.set_game_mode(player, GameMode::Adventure);
        host.give_item(player, self.sword, 1);
        host.give_item(player, self.bow, 1);
        host.give_item(player, self.arrow, ARROWS);
        for piece in self.armour {
            // worn; a host that cannot puts it in the inventory, to be shift-clicked on
            if !host.equip(player, piece) {
                host.give_item(player, piece, 1);
            }
        }
        host.teleport(player, vec3(common::base_spawn(team, slot)));
        host.set_spawn(player, Some(vec3(common::room_spawn(team))));
    }

    /// The players of each team still in the round.
    fn alive(ctx: &Ctx) -> [usize; 2] {
        [0, 1].map(|team| {
            ctx.team(team)
                .into_iter()
                .filter(|&player| ctx.is_alive(player))
                .count()
        })
    }
}

impl Game for Arena {
    fn setup(_: &mut Registry) -> Self {
        // the players fight each other and nothing else: no hunger, no mob, nothing dropped (the
        // equipment of the dead would pile up), no harm from a fall
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        Arena {
            sword: item("iron_sword"),
            bow: item("bow"),
            arrow: item("arrow"),
            armour: ARMOUR.map(item),
            scores: [0; 2],
            tallies: Vec::new(),
            returning: Vec::new(),
            shown_second: None,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("Arena", 4, 16, vec3(common::WAITING_SPAWN));
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.teams = common::TEAMS.iter().map(|team| team.to_string()).collect();
        settings.display_name = "arena.name".to_string();
        settings.intro_goal = "arena.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("iron_sword", "arena.intro.fight"),
            rule("red_wool", "arena.intro.back"),
            rule("bow", "arena.intro.time"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.scores = [0; 2];
        self.tallies.clear();
        self.returning.clear();
        self.shown_second = None;
        for player in ctx.alive() {
            self.deploy(ctx, player);
        }
        ctx.tell_all(&format!(
            "Red against Blue: the first team to {} eliminations wins, or the best after {}",
            common::TARGET,
            common::clock(common::TIME_LIMIT_TICKS)
        ));
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        // the dead who waited long enough and came back to life go back to their base; those
        // still dead are brought back without waiting for their click on Respawn, and go there
        // once the server tells they did (`on_respawn`). A host that cannot respawn them leaves
        // it to the click.
        let mut ready = Vec::new();
        let mut fallen = Vec::new();
        self.returning.retain(|&(player, at)| {
            if at > now {
                return true;
            }
            if ctx.member(player).is_none_or(|member| member.dead) {
                fallen.push(player);
                return true;
            }
            ready.push(player);
            false
        });
        for player in fallen {
            ctx.host.respawn(player);
        }
        for player in ready {
            if ctx.is_alive(player) {
                self.deploy(ctx, player);
            }
        }
        // the time left, and the wait of the dead, once a second
        let second = now / TICKS_PER_SECOND;
        if self.shown_second != Some(second) {
            self.shown_second = Some(second);
            let left = common::clock(common::time_left(now));
            for player in ctx.connected() {
                let text = match self.returning.iter().find(|(id, _)| *id == player) {
                    Some(&(_, at)) => format!(
                        "Back in your base in {}s",
                        at.saturating_sub(now).div_ceil(TICKS_PER_SECOND)
                    ),
                    None => format!("Time left: {left}"),
                };
                ctx.host.action_bar(player, &text);
            }
        }
    }

    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let victim_team = ctx.team_of(player);
        let killer = killer.filter(|&killer| ctx.is_alive(killer));
        let killer_team = killer.and_then(|killer| ctx.team_of(killer));
        self.count(player, false);
        let name = ctx.name(player);
        match (common::scorer(victim_team, killer_team), killer) {
            (Some(team), Some(killer)) => {
                self.scores[team] += 1;
                self.count(killer, true);
                let by = ctx.name(killer);
                let [red, blue] = self.scores;
                ctx.tell_all(&format!("{by} eliminated {name} (Red {red} - {blue} Blue)"));
            }
            _ => ctx.tell_all(&format!("{name} died")),
        }
        // not out: it comes back in its team's room, and goes back to its base 5 s after its death
        if let Some(team) = victim_team {
            ctx.host
                .set_spawn(player, Some(vec3(common::room_spawn(team))));
        }
        let at = ctx.elapsed_ticks() + common::RESPAWN_TICKS;
        self.returning.retain(|(id, _)| *id != player);
        self.returning.push((player, at));
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let now = ctx.elapsed_ticks();
        match self.returning.iter().position(|(id, _)| *id == player) {
            Some(index) if self.returning[index].1 > now => {
                // it waits in its room, with nothing in hand, until its 5 s are over (`on_tick`)
                ctx.host.clear_inventory(player);
                ctx.host.set_game_mode(player, GameMode::Adventure);
            }
            Some(index) => {
                self.returning.remove(index);
                self.deploy(ctx, player);
            }
            None => self.deploy(ctx, player),
        }
    }

    fn on_leave(&mut self, _: &mut Ctx, player: PlayerId) {
        self.returning.retain(|(id, _)| *id != player);
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        common::is_over(self.scores, ctx.elapsed_ticks(), Self::alive(ctx))
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let mut standings = ctx.team_standings(&self.scores);
        // a team left alone wins whatever the scores, and a draw is no one's victory
        let verdict = common::verdict(self.scores, Self::alive(ctx));
        for standing in &mut standings {
            let team = ctx.team_of(standing.player);
            match verdict {
                Verdict::Winner(winner) => {
                    standing.won = team == Some(winner);
                    standing.placement = if standing.won { 1 } else { 2 };
                }
                Verdict::Draw => {
                    standing.won = false;
                    standing.placement = 1;
                }
            }
        }
        standings.sort_by_key(|standing| standing.placement);
        standings
    }

    /// The players chose to play again: the scores go; the map never changes.
    fn reset(&mut self, _: &mut Ctx) {
        self.scores = [0; 2];
        self.tallies.clear();
        self.returning.clear();
        self.shown_second = None;
    }

    /// The time left and the score of each team.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let left = common::time_left(ctx.elapsed_ticks());
        let entries = (0..2)
            .map(|team| HudEntry {
                label: TEAM_KEYS[team].to_string(),
                value: self.scores[team].to_string(),
                color: COLOURS[team],
                you: ctx.team_of(viewer) == Some(team),
                out: false,
            })
            .collect();
        Some(RoundHud {
            clock: clock(left),
            urgent: left <= URGENT_TICKS,
            entries,
            objective: "arena.hud.objective".to_string(),
        })
    }

    /// The player's eliminations, for the trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let kills = self.tally_of(standing.player).kills;
        vec![("kills".to_string(), i64::from(kills))]
    }

    /// The player's own eliminations; its team's score made the placement.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: self.tally_of(standing.player).kills.to_string(),
            stat: "arena.results.kills".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let mut best: Vec<(String, u32)> = self
            .tallies
            .iter()
            .filter(|(_, kills, _)| *kills > 0)
            .map(|&(player, kills, _)| (ctx.name(player), kills))
            .collect();
        best.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let viewer = match ctx.team_of(viewer).filter(|_| ctx.is_alive(viewer)) {
            Some(team) => Viewer::Player(team, self.tally_of(viewer)),
            None => Viewer::Spectating,
        };
        common::sidebar(ctx.elapsed_ticks(), self.scores, &best, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Arena>);
