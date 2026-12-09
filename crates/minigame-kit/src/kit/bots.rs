//! The bots of the kit: the option Bots of the waiting room fills the round with players of the
//! server that no one plays ([`Host::spawn_bot`]), moved by the game ([`Game::bot_tick`]).
//!
//! While the players wait, the kit keeps as many bots as the option asks: a full round (`max`,
//! the default), enough for the game to start (`min`: `min_players`, at least two, at least one
//! per team), or none (`off`), the players counted first; none while no player is there. A player who comes to a
//! round full of bots takes the place of one, and waits again for its friends
//! ([`crate::Settings::people_wait_secs`]): the bots never start a round alone, nor are they
//! asked whether they are ready (`/start` is the players'). The bots are participants, dealt
//! into the teams; the game moves them in the round, and the kit stands still those out of it.
//! They have no account, so the hub never hears of them, and they are taken away where a player
//! would be sent to the lobby: at the end of the results, or of the series. A round whose last
//! player left takes its bots away, and ends.

use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::PlayerId;

use super::{reset, MiniGame};
use crate::game::{Game, Phase, Role};
use crate::host::Host;
use crate::options::GameOption;

/// The id of the option Bots.
pub const BOTS: &str = "bots";

/// The names the bots take, in turn (the server puts `Bot ` before them).
pub const BOT_NAMES: [&str; 16] = [
    "Ada", "Basil", "Cleo", "Dov", "Esme", "Finn", "Gus", "Hana", "Ivo", "Jun", "Kit", "Lux", "Mo",
    "Nell", "Otto", "Pia",
];

/// The option Bots: none, enough to start, or a full round (the default: a lone player finds a
/// game to play).
pub fn bots_option() -> GameOption {
    GameOption::new(
        BOTS,
        "minigame.option.bots",
        &[
            ("off", "minigame.option.bots.off"),
            ("min", "minigame.option.bots.min"),
            ("max", "minigame.option.bots.max"),
        ],
    )
    .with_default("max")
}

impl<G: Game> MiniGame<G> {
    /// Whether `player` is a bot of the round.
    pub(super) fn is_bot(&self, player: PlayerId) -> bool {
        self.state
            .roster
            .get(player)
            .is_some_and(|member| member.bot)
    }

    /// Whether `player` is a bot of the kit's own, ready as soon as it comes.
    pub(super) fn always_ready(&self, player: PlayerId) -> bool {
        self.state
            .roster
            .get(player)
            .is_some_and(|member| member.always_ready())
    }

    /// The bots of the round, in the order they came.
    pub(super) fn bots(&self) -> Vec<PlayerId> {
        self.state
            .roster
            .members
            .iter()
            .filter(|member| member.bot && member.connected)
            .map(|member| member.id)
            .collect()
    }

    /// The connected players who are not bots.
    pub(super) fn humans(&self) -> Vec<PlayerId> {
        self.connected()
            .into_iter()
            .filter(|&player| !self.is_bot(player))
            .collect()
    }

    /// How many bots the option asks for, with `humans` participants waiting.
    fn bots_wanted(&self, humans: usize) -> usize {
        if humans == 0 {
            return 0;
        }
        let settings = &self.settings;
        let total = match self.option(BOTS) {
            "min" => (settings.min_players as usize)
                .max(2)
                .max(settings.teams.len()),
            "max" => settings.max_players as usize,
            _ => 0,
        };
        total
            .min(settings.max_players as usize)
            .saturating_sub(humans)
    }

    /// While the players wait, adds or takes away bots until there are as many as the option
    /// asks for; the countdown follows.
    pub(super) fn sync_bots(&mut self, host: &mut dyn Host) {
        if !matches!(self.state.phase, Phase::Waiting { .. }) {
            return;
        }
        let humans = self
            .gathered()
            .into_iter()
            .filter(|&player| !self.is_bot(player))
            .count();
        let wanted = self.bots_wanted(humans);
        if host.habitants() {
            // the admins turned the habitants off: no bot, not even the kit's own
            if !self.habitants_sent_away(host) {
                self.sync_habitants(host, wanted);
            }
            return;
        }
        let bots = self.bots();
        if bots.len() == wanted {
            return;
        }
        if bots.len() > wanted {
            for &bot in bots.iter().rev().take(bots.len() - wanted) {
                self.remove_bot(host, bot);
            }
            return;
        }
        for _ in bots.len()..wanted {
            if self.add_bot(host, None).is_none() {
                break;
            }
        }
        self.update_countdown(host);
        self.tell_phase(host);
    }

    /// Adds a bot to the waiting room: a habitant on the official network, else (or when the
    /// server refuses one) a bot of the kit, `Bot` and a name of [`BOT_NAMES`]. A habitant is
    /// `persona` when it can.
    pub(super) fn add_bot(
        &mut self,
        host: &mut dyn Host,
        persona: Option<u32>,
    ) -> Option<PlayerId> {
        let at = self.settings.waiting_spawn;
        let habitant = if host.habitants() {
            self.spawn_habitant(host, at, persona)
        } else {
            None
        };
        let bot = match habitant {
            Some(bot) => bot,
            None => {
                let taken: Vec<String> = self
                    .state
                    .roster
                    .members
                    .iter()
                    .map(|member| member.name.clone())
                    .collect();
                let name = BOT_NAMES
                    .iter()
                    .find(|name| !taken.iter().any(|taken| taken == &format!("Bot {name}")))
                    .unwrap_or(&BOT_NAMES[0]);
                host.spawn_bot(name, at)?
            }
        };
        self.arrive(host, bot, Role::Participant);
        if let Some(member) = self.state.roster.get_mut(bot) {
            member.bot = true;
            // never on the hub, whatever the server says
            member.account = None;
        }
        if habitant.is_some() {
            self.tune_habitants(host);
            self.react(bot, rustcraft_habitants::Trigger::Join, None);
        }
        reset(host, &self.settings, bot);
        host.teleport(bot, at);
        host.set_spawn(bot, Some(at));
        Some(bot)
    }

    /// Takes the bot `bot` away from the server, and out of the round as a player who left.
    pub(super) fn remove_bot(&mut self, host: &mut dyn Host, bot: PlayerId) {
        host.remove_bot(bot);
        self.forget_habitant(bot);
        self.player_left(host, bot);
        // a bot is not waited for: it is forgotten at once
        self.state.roster.members.retain(|member| member.id != bot);
    }

    /// Each tick: the game moves the bots in play, the others stand still. A round with bots
    /// and no player left takes them away, which ends it.
    pub(super) fn drive_bots(&mut self, host: &mut dyn Host) {
        let bots = self.bots();
        if bots.is_empty() {
            return;
        }
        let playing = matches!(self.state.phase, Phase::Intro { .. } | Phase::Playing);
        if playing && self.humans().is_empty() {
            for bot in bots {
                self.remove_bot(host, bot);
            }
            return;
        }
        let still: Orders = standing();
        for bot in bots {
            let member = self.state.roster.get(bot);
            let in_play = self.state.phase == Phase::Playing
                && member.is_some_and(|member| member.alive() && !member.dead);
            if in_play {
                let (game, mut ctx) = self.parts(host);
                game.bot_tick(&mut ctx, bot);
            } else {
                host.order_bot(bot, &still);
            }
        }
        self.check_over(host);
    }

    /// A player comes to a waiting room full with bots: one of them leaves it its place. True
    /// when one did.
    pub(super) fn make_room(&mut self, host: &mut dyn Host) -> bool {
        match self.bots().last() {
            Some(&bot) => {
                self.remove_bot(host, bot);
                true
            }
            None => false,
        }
    }
}
