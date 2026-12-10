//! What the habitants say in the chat: they answer the people's lines (the hook `chat`, which
//! the kit relays as [`MiniGame::chat`]) and react to what happens to them in a round, through
//! the speech of `rustcraft-habitants`: [`classify`](speech::classify) a line, decide with
//! [`should_speak`](speech::should_speak), [`compose`](speech::compose) the lines, and send each
//! through [`Host::say`] after its delay, counted in ticks, one habitant's lines in turn.
//!
//! The room is not flooded: the busier the chat was in the last minute, the less they speak; one
//! habitant at most answers a line (the one it names, else one drawn among those it concerns);
//! a habitant never answers itself and seldom another habitant. A second "are you a bot?" to the
//! same habitant within a few minutes is an insistence, which it answers plainly
//! (`docs/reference/architecture/habitants.md`): a habitant never claims to be a person.

use rustcraft_habitants::speech::{
    self, classify::name_forms, safety::normalize, Context, Trigger,
};
use rustcraft_habitants::MoodEvent;
use rustcraft_modapi::PlayerId;

use super::MiniGame;
use crate::bot_ai::noise;
use crate::game::{Game, TICKS_PER_SECOND};
use crate::host::Host;

/// The ticks of the chat's recent past, whose lines make a busy room.
const RECENT: u64 = 60 * TICKS_PER_SECOND;
/// The ticks within which a second "are you a bot?" to a habitant is an insistence.
const INSIST: u64 = 5 * 60 * TICKS_PER_SECOND;
/// The chance a habitant answers another habitant's line at all, before its own chance.
const ANSWERS_HABITANT: f32 = 0.08;
/// The most habitants who speak on one event of a round (its end, its start).
const MOST_REACTIONS: usize = 2;

/// Whether `text` names the habitant `name`, as people write it.
fn names(text: &str, name: &str) -> bool {
    let normal = normalize(text);
    let words: Vec<&str> = normal.split(' ').collect();
    name_forms(name)
        .iter()
        .any(|form| words.contains(&form.as_str()))
}

impl<G: Game> MiniGame<G> {
    /// `player` said `message` in the chat, to everyone (a habitant's lines come back here too):
    /// at most one habitant it concerns may answer, in its time.
    pub fn chat(&mut self, host: &mut dyn Host, player: PlayerId, message: &str) {
        let now = self.state.last_now.unwrap_or(0);
        let said = &mut self.state.habitants.said;
        said.push(now);
        said.retain(|&at| at + RECENT > now);
        if self.state.habitants.people.is_empty() {
            return;
        }
        let from_habitant = self.is_habitant(player);
        if from_habitant && self.state.habitants.roll() >= ANSWERS_HABITANT {
            return;
        }
        let author = host
            .name(player)
            .or_else(|| self.state.roster.get(player).map(|m| m.name.clone()))
            .unwrap_or_default();
        // those the line concerns, by what it is to each; the ones it names first
        let mut concerned: Vec<(PlayerId, Trigger, bool)> = Vec::new();
        for habitant in &self.state.habitants.people {
            if habitant.id == player || habitant.leave_at.is_some() {
                continue;
            }
            let name = &habitant.persona().name;
            let Some(trigger) = speech::classify(message, name) else {
                continue;
            };
            // between habitants, no questions of what the other is
            if from_habitant && matches!(trigger, Trigger::AskedIfBot | Trigger::InsistedIfBot) {
                continue;
            }
            concerned.push((habitant.id, trigger, names(message, name)));
        }
        if concerned.iter().any(|&(_, _, named)| named) {
            concerned.retain(|&(_, _, named)| named);
        }
        if concerned.is_empty() {
            return;
        }
        let index = self.state.habitants.index(concerned.len());
        let (bot, mut trigger, _) = concerned[index];
        if matches!(trigger, Trigger::AskedIfBot | Trigger::InsistedIfBot) {
            let Some(habitant) = self.state.habitants.get_mut(bot) else {
                return;
            };
            if habitant.asked_bot.is_some_and(|at| at + INSIST > now) {
                trigger = Trigger::InsistedIfBot;
            }
            habitant.asked_bot = Some(now);
        }
        match trigger {
            Trigger::Mocked => self.feel(bot, MoodEvent::Mocked),
            Trigger::Greeted => self.feel(bot, MoodEvent::Greeted),
            Trigger::GgReceived => self.feel(bot, MoodEvent::Praised),
            _ => {}
        }
        self.react(bot, trigger, Some(&author));
    }

    /// The lines of the chat in the last minute.
    fn recent_lines(&self) -> u32 {
        let now = self.state.last_now.unwrap_or(0);
        let said = &self.state.habitants.said;
        said.iter().filter(|&&at| at + RECENT > now).count() as u32
    }

    /// The habitant `bot` may speak on `trigger` (`name`: the other player of it): if it does,
    /// its lines go after those it still has to send. True when it speaks.
    pub(super) fn react(&mut self, bot: PlayerId, trigger: Trigger, name: Option<&str>) -> bool {
        let recent = self.recent_lines();
        let now = self.state.last_now.unwrap_or(0);
        let roll = self.state.habitants.roll();
        self.state.habitants.draws += 1;
        let seed = noise(self.state.habitants.seed ^ self.state.habitants.draws);
        let Some(habitant) = self.state.habitants.get_mut(bot) else {
            return false;
        };
        let persona = habitant.persona();
        if !speech::should_speak(persona, &habitant.mood, trigger, recent, roll) {
            return false;
        }
        let context = Context { name, count: None };
        let lines = speech::compose(persona, &habitant.mood, trigger, &context, seed);
        if lines.is_empty() {
            return false;
        }
        let mut at = habitant.lines.last().map_or(now, |&(at, _)| at.max(now));
        for line in lines {
            at += (u64::from(line.delay_ms) * TICKS_PER_SECOND)
                .div_ceil(1000)
                .max(1);
            habitant.lines.push((at, line.text));
        }
        habitant.mood.on(MoodEvent::Spoke);
        true
    }

    /// Each of `bots` may speak on `trigger`, at most [`MOST_REACTIONS`] of them, in a drawn
    /// order: an event of a round does not make the whole room talk.
    pub(super) fn react_some(&mut self, bots: &[PlayerId], trigger: Trigger, name: Option<&str>) {
        let mut order = bots.to_vec();
        let mut spoke = 0;
        while !order.is_empty() && spoke < MOST_REACTIONS {
            let index = self.state.habitants.index(order.len());
            let bot = order.swap_remove(index);
            if self.react(bot, trigger, name) {
                spoke += 1;
            }
        }
    }

    /// Sends the lines of the habitants whose time came.
    pub(super) fn speak_due(&mut self, host: &mut dyn Host) {
        let now = self.state.last_now.unwrap_or(0);
        let mut due = Vec::new();
        for habitant in &mut self.state.habitants.people {
            while habitant.lines.first().is_some_and(|&(at, _)| at <= now) {
                let (_, text) = habitant.lines.remove(0);
                due.push((habitant.id, text));
            }
        }
        for (bot, text) in due {
            host.say(bot, &text);
        }
    }

    /// The tick the last line of the habitant `bot` goes at; none when it has nothing to say.
    pub(super) fn last_line_at(&self, bot: PlayerId) -> Option<u64> {
        let habitant = self.state.habitants.get(bot)?;
        habitant.lines.last().map(|&(at, _)| at)
    }
}
