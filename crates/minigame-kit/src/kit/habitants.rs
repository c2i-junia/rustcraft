//! The habitants of the kit: on the official network ([`Host::habitants`]) the bots that fill a
//! round are habitants (`docs/HABITANTS.md`), players of the crate `rustcraft-habitants` whom the
//! people of the game do not tell from a person: a persona of the population online now, never
//! twice on the server nor named as a player there, its skin, its level, a skill set against the
//! people of the round between rounds, and a mood.
//!
//! The hub's policy ([`Host::habitants_policy`]) has the last word: no persona it excludes
//! (another server runs it, or an account has its name) is drawn, and one already there leaves
//! the waiting room; while the admins turned the habitants off, a waiting room takes no bot at
//! all (not even the kit's own, which would show), those in it leave one by one within seconds,
//! and those of a round play it out (and the series) before they leave. Its population factor is
//! the lobby's only: a round wants as many as the option Bots says. The kit tells the hub the
//! personas it runs ([`Host::report_habitants`]) on its first tick and at each change.
//!
//! What the kit keeps of each ([`Habitant`]) is saved with its state, as the bots' minds.

use rustcraft_habitants::{self as population, Mood, MoodEvent, Persona, SkillTuner, Trigger};
use rustcraft_modapi::bots::HabitantLook;
use rustcraft_modapi::{PlayerId, Vec3};
use serde::{Deserialize, Serialize};

use super::MiniGame;
use crate::bot_ai::{chance, noise, Temper};
use crate::game::{Game, Phase, Role};
use crate::host::Host;

/// The skill of the median person of a game, on the 0–1 scale of the personas: the kit does not
/// know the people's level, and the tuner of each habitant corrects it from the results.
pub const HUMAN_MEDIAN_SKILL: f32 = 0.5;
/// The skill of the 90th percentile of the people: no habitant plays above it.
pub const HUMAN_P90_SKILL: f32 = 0.8;

/// The personas online the kit draws a habitant among: the first ones of
/// [`online_now`](population::online_now), less likely to be drawn by another instance too.
const POOL: usize = 24;

/// How many of the last habitants who left the kit does not draw again.
const GONE_KEPT: usize = 12;

/// The ticks before the first habitant comes to a waiting room, and between two of them; a late
/// one ([`Habits::late_to_waiting_room`](population::Habits)) comes later still.
const FIRST_ARRIVAL: (u64, u64) = (20, 80);
const NEXT_ARRIVAL: (u64, u64) = (30, 100);
const LATE_ARRIVAL: (u64, u64) = (100, 300);

/// The ticks a habitant takes to say it is ready, patient or not.
const READY_TICKS: (u64, u64) = (40, 300);
/// The ticks a habitant takes to say it is ready once every person is.
const HURRY: (u64, u64) = (20, 80);
/// The ticks a habitant who replays at once takes to choose it on the results, and one who
/// thinks it over.
const AGAIN_SOON: (u64, u64) = (20, 100);
const AGAIN_LATE: (u64, u64) = (100, 220);
/// The ticks a habitant who leaves stays on the results.
const LEAVE_TICKS: (u64, u64) = (40, 200);

/// The ticks of a minute.
const MINUTE: u64 = 60 * crate::game::TICKS_PER_SECOND;

/// The tries at a habitant whose name the server finds taken, before the kit's own bot.
const TRIES: usize = 8;

/// The ticks before the first of the habitants sent away from a waiting room leaves (the admins
/// turned them off, or the hub gave their persona to another server), and between two of them:
/// one by one, as people who log off.
const SENT_AWAY: (u64, u64) = (10, 40);
const SENT_AWAY_NEXT: (u64, u64) = (20, 80);

/// A habitant of the round, as the kit keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habitant {
    pub id: PlayerId,
    /// Its persona, an id of [`population::population`].
    pub persona: u32,
    pub mood: Mood,
    /// What the results said of its level against the people.
    pub tuner: SkillTuner,
    /// The skill it plays the round at before its mood, set between rounds.
    pub level: f32,
    /// When it came, in seconds since 1970.
    pub since: u64,
    /// The tick it says it is ready at, while the players wait.
    #[serde(default)]
    pub ready_at: Option<u64>,
    /// The tick it chooses to play again at, while the results show.
    #[serde(default)]
    pub again_at: Option<u64>,
    /// The tick it leaves the server at.
    #[serde(default)]
    pub leave_at: Option<u64>,
    /// The tick its mood last felt a minute pass.
    #[serde(default)]
    pub minute_at: u64,
    /// The lines it is about to say, each with the tick it sends it at.
    #[serde(default)]
    pub lines: Vec<(u64, String)>,
    /// The tick it was last asked whether it is a bot.
    #[serde(default)]
    pub asked_bot: Option<u64>,
}

impl Habitant {
    /// Its persona.
    pub fn persona(&self) -> &'static Persona {
        persona_of(self.persona)
    }

    /// How it plays now: its level for the round as its mood lets it show it.
    pub fn temper(&self) -> Temper {
        Temper {
            skill: (self.level * self.mood.skill_factor()).clamp(0.0, 1.0),
            caution: self.mood.caution(),
            confidence: self.mood.confidence,
            tilt: self.mood.tilt,
            fatigue: self.mood.fatigue,
        }
    }
}

/// The persona `id`; the first one for an id the population does not have (a state saved by
/// another version).
pub fn persona_of(id: u32) -> &'static Persona {
    population::by_id(id).unwrap_or(&population::population()[0])
}

/// The habitants of the instance, with what draws them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Habitants {
    /// The seed of the instance's draws: from the clock, when its first habitant came.
    pub seed: u64,
    /// The draws made, each a new number of the seed.
    pub draws: u64,
    /// In the order they came.
    pub people: Vec<Habitant>,
    /// The habitants on their way to the waiting room: the tick each comes at, and its persona.
    #[serde(default)]
    pub arrivals: Vec<(u64, u32)>,
    /// The personas of the last habitants who left, not drawn again soon.
    #[serde(default)]
    pub gone: Vec<u32>,
    /// The ticks of the lines of the chat in the last minute, everyone's.
    #[serde(default)]
    pub said: Vec<u64>,
    /// The personas last told to the hub ([`Host::report_habitants`]); none before the first
    /// tick on the network, which tells it the server runs none yet.
    #[serde(skip)]
    pub reported: Option<Vec<u32>>,
}

impl Habitants {
    /// A number in `0.0..1.0`, the next of the seed.
    pub fn roll(&mut self) -> f32 {
        self.draws += 1;
        chance(self.seed ^ noise(self.draws))
    }

    /// A number of ticks within `(least, most)`.
    pub fn ticks(&mut self, (least, most): (u64, u64)) -> u64 {
        least + (self.roll() * (most - least) as f32) as u64
    }

    /// A number in `0..n` (0 for none).
    pub fn index(&mut self, n: usize) -> usize {
        ((self.roll() * n as f32) as usize).min(n.saturating_sub(1))
    }

    pub fn get(&self, id: PlayerId) -> Option<&Habitant> {
        self.people.iter().find(|habitant| habitant.id == id)
    }

    pub fn get_mut(&mut self, id: PlayerId) -> Option<&mut Habitant> {
        self.people.iter_mut().find(|habitant| habitant.id == id)
    }
}

impl<G: Game> MiniGame<G> {
    /// Whether `player` is a habitant of the round.
    pub(super) fn is_habitant(&self, player: PlayerId) -> bool {
        self.state.habitants.get(player).is_some()
    }

    /// The time of the world outside, in seconds since 1970.
    fn unix_now(host: &dyn Host) -> u64 {
        host.unix_time_ms() / 1000
    }

    /// Draws the persona of a new habitant: one of those online now, none of `refused`, none
    /// already on the server or named as a player there, none the hub excludes (another server
    /// runs it, or an account has its name). None when the population has no one left.
    fn draw_persona(&mut self, host: &dyn Host, refused: &[u32]) -> Option<&'static Persona> {
        let now = Self::unix_now(host);
        if self.state.habitants.seed == 0 {
            self.state.habitants.seed = noise(host.unix_time_ms() ^ 0x4841_4249_5441_4E54) | 1;
        }
        let names: Vec<String> = host
            .connected()
            .into_iter()
            .filter_map(|player| host.name(player))
            .collect();
        let mut excluded: Vec<u32> = refused.to_vec();
        excluded.extend(host.habitants_policy().excluded);
        let habitants = &self.state.habitants;
        excluded.extend(habitants.people.iter().map(|h| h.persona));
        excluded.extend(habitants.arrivals.iter().map(|&(_, persona)| persona));
        excluded.extend(habitants.gone.iter().copied());
        excluded.extend(
            population::population()
                .iter()
                .filter(|persona| names.iter().any(|name| persona.is_named(name)))
                .map(|persona| persona.id),
        );
        let mut pool = population::online_now(now, &excluded, POOL, population::POPULATION_SEED);
        if pool.is_empty() {
            // no one of the population is in a session now: anyone not excluded
            pool = population::population()
                .iter()
                .map(|persona| persona.id)
                .filter(|id| !excluded.contains(id))
                .collect();
        }
        if pool.is_empty() {
            return None;
        }
        let chosen = pool[self.state.habitants.index(pool.len())];
        population::by_id(chosen)
    }

    /// Adds a habitant to the waiting room, its feet at `at`: a persona drawn, its skin and level.
    /// When the server refuses its name, another; when it refuses a habitant otherwise (or the
    /// kit plays off the network), none.
    /// `persona` is the one to try first.
    pub(super) fn spawn_habitant(
        &mut self,
        host: &mut dyn Host,
        at: Vec3,
        persona: Option<u32>,
    ) -> Option<PlayerId> {
        let now = Self::unix_now(host);
        let mut refused = Vec::new();
        let mut first = persona.and_then(population::by_id);
        for _ in 0..TRIES {
            let persona = match first.take() {
                Some(persona) => persona,
                None => self.draw_persona(host, &refused)?,
            };
            let look = HabitantLook {
                skin: u32::from(persona.skin),
                level: persona.level_at(now),
                title: None,
            };
            match host.spawn_habitant(&persona.name, at, &look, false) {
                Ok(bot) => {
                    let level = persona.skill_at(now);
                    self.state.habitants.people.push(Habitant {
                        id: bot,
                        persona: persona.id,
                        mood: Mood::new(persona, now),
                        tuner: SkillTuner::default(),
                        level,
                        since: now,
                        ready_at: None,
                        again_at: None,
                        leave_at: None,
                        minute_at: self.state.last_now.unwrap_or(0),
                        lines: Vec::new(),
                        asked_bot: None,
                    });
                    return Some(bot);
                }
                Err(why) if why == "the name is taken" => refused.push(persona.id),
                Err(why) => {
                    host.log(&format!("no habitant {}: {why}", persona.name));
                    return None;
                }
            }
        }
        None
    }

    /// Sets the level of each habitant against the people of the round, between rounds only: an
    /// opponent who weakens in the middle of one is noticed. Its rank among the habitants makes
    /// the first better than everyone and the second clearly worse; its tuner corrects the guess
    /// from the results, and its mood shows more or less of it.
    pub(super) fn tune_habitants(&mut self, host: &mut dyn Host) {
        let now = Self::unix_now(host);
        let present: Vec<PlayerId> = self
            .state
            .roster
            .members
            .iter()
            .filter(|member| member.connected && member.role == Role::Participant)
            .map(|member| member.id)
            .filter(|&player| self.is_habitant(player))
            .collect();
        for (rank, &bot) in present.iter().enumerate() {
            let Some(habitant) = self.state.habitants.get_mut(bot) else {
                continue;
            };
            let own = habitant.persona().skill_at(now);
            habitant.level = habitant
                .tuner
                .skill(HUMAN_MEDIAN_SKILL, HUMAN_P90_SKILL, own, rank);
            let skill = habitant.temper().skill;
            if let Some(style) = host.style_of_skill(skill) {
                host.set_style(bot, &style);
            }
        }
        self.show_tempers();
    }

    /// Writes the temper of each habitant where the games read it ([`crate::Ctx::temper`]).
    pub(super) fn show_tempers(&mut self) {
        for habitant in &self.state.habitants.people {
            if let Some(member) = self.state.roster.get_mut(habitant.id) {
                member.temper = Some(habitant.temper());
            }
        }
    }

    /// The round is over: each habitant's tuner learns how the people fared against it, a duel
    /// won by the one placed before the other.
    pub(super) fn habitants_after_round(&mut self) {
        let standings = self.state.standings.clone();
        let placement = |player: PlayerId| {
            standings
                .iter()
                .find(|standing| standing.player == player)
                .map(|standing| standing.placement)
        };
        let humans: Vec<u32> = standings
            .iter()
            .filter(|standing| !self.is_bot(standing.player))
            .map(|standing| standing.placement)
            .collect();
        for habitant in &mut self.state.habitants.people {
            let Some(own) = placement(habitant.id) else {
                continue;
            };
            let wins = humans.iter().filter(|&&human| human < own).count() as u32;
            let losses = humans.iter().filter(|&&human| human > own).count() as u32;
            habitant.tuner.after_round(wins, losses);
        }
    }

    /// Forgets the habitant `bot`, gone; its persona is not drawn again soon.
    pub(super) fn forget_habitant(&mut self, bot: PlayerId) {
        let habitants = &mut self.state.habitants;
        if let Some(habitant) = habitants.get(bot) {
            habitants.gone.push(habitant.persona);
            let extra = habitants.gone.len().saturating_sub(GONE_KEPT);
            habitants.gone.drain(..extra);
        }
        habitants.people.retain(|habitant| habitant.id != bot);
    }

    /// The tick of the server now.
    fn tick_now(&self) -> u64 {
        self.state.last_now.unwrap_or(0)
    }

    /// Tells the hub the personas of the habitants on the server when they changed (one came, or
    /// left), and once on the first tick: none.
    pub(super) fn report_habitants(&mut self, host: &mut dyn Host) {
        if !host.habitants() {
            return;
        }
        let mut ids: Vec<u32> = self
            .state
            .habitants
            .people
            .iter()
            .map(|h| h.persona)
            .collect();
        ids.sort_unstable();
        if self.state.habitants.reported.as_ref() != Some(&ids) {
            host.report_habitants(&ids);
            self.state.habitants.reported = Some(ids);
        }
    }

    /// While the players wait, sends away the habitants the hub's policy no longer lets play:
    /// all of them while the admins turned them off, those whose persona it excludes otherwise.
    /// They leave one by one within seconds, as people who log off, and no habitant on its way
    /// comes. True while the admins turned them off: the round then takes no bot at all.
    pub(super) fn habitants_sent_away(&mut self, host: &mut dyn Host) -> bool {
        let policy = host.habitants_policy();
        let now = self.tick_now();
        let habitants = &mut self.state.habitants;
        if policy.enabled {
            habitants
                .arrivals
                .retain(|(_, persona)| !policy.excluded.contains(persona));
        } else {
            habitants.arrivals.clear();
        }
        let leaving: Vec<PlayerId> = habitants
            .people
            .iter()
            .filter(|h| h.leave_at.is_none())
            .filter(|h| !policy.enabled || policy.excluded.contains(&h.persona))
            .map(|h| h.id)
            .collect();
        if !leaving.is_empty() {
            let mut at = now + habitants.ticks(SENT_AWAY);
            for &bot in &leaving {
                if let Some(habitant) = habitants.get_mut(bot) {
                    habitant.leave_at = Some(at);
                }
                at += habitants.ticks(SENT_AWAY_NEXT);
            }
            self.react_some(&leaving, Trigger::Leave, None);
        }
        !policy.enabled
    }

    /// While the players wait, brings the waiting room to `wanted` bots as people come: one at a
    /// time, a few seconds apart, some late; those no longer wanted leave as players do, the
    /// last come first.
    pub(super) fn sync_habitants(&mut self, host: &mut dyn Host, wanted: usize) {
        let now = self.tick_now();
        let bots = self.bots();
        if bots.len() >= wanted {
            self.state.habitants.arrivals.clear();
            if bots.len() > wanted {
                for &bot in bots.iter().rev().take(bots.len() - wanted) {
                    self.remove_bot(host, bot);
                }
                self.update_countdown(host);
                self.tell_phase(host);
            }
            return;
        }
        let missing = wanted - bots.len();
        let arrivals = &mut self.state.habitants.arrivals;
        arrivals.sort_unstable();
        arrivals.truncate(missing);
        while self.state.habitants.arrivals.len() < missing {
            let Some(persona) = self.draw_persona(host, &[]) else {
                break;
            };
            let habitants = &mut self.state.habitants;
            let rank = (bots.len() + habitants.arrivals.len()) as u64;
            let mut at = now + habitants.ticks(FIRST_ARRIVAL);
            for _ in 0..rank {
                at += habitants.ticks(NEXT_ARRIVAL);
            }
            if habitants.roll() < persona.habits().late_to_waiting_room {
                at += habitants.ticks(LATE_ARRIVAL);
            }
            habitants.arrivals.push((at, persona.id));
        }
        let due: Vec<u32> = self
            .state
            .habitants
            .arrivals
            .iter()
            .filter(|&&(at, _)| at <= now)
            .map(|&(_, persona)| persona)
            .collect();
        if due.is_empty() {
            return;
        }
        self.state.habitants.arrivals.retain(|&(at, _)| at > now);
        for persona in due {
            if self.add_bot(host, Some(persona)).is_none() {
                break;
            }
        }
        self.update_countdown(host);
        self.tell_phase(host);
    }

    /// Each tick: the habitants say they are ready while the players wait, choose to play again
    /// on the results, and leave when they decided to.
    pub(super) fn live_habitants(&mut self, host: &mut dyn Host) {
        if self.state.habitants.people.is_empty() {
            return;
        }
        self.pass_minutes();
        let now = self.tick_now();
        let waiting = matches!(self.state.phase, Phase::Waiting { .. });
        let ending = matches!(self.state.phase, Phase::Ending { .. }) && !self.series_goes_on();
        let people_ready = self
            .gathered()
            .into_iter()
            .filter(|&player| !self.is_bot(player))
            .all(|player| self.state.ready.contains(&player));
        let ids: Vec<PlayerId> = self.state.habitants.people.iter().map(|h| h.id).collect();
        for bot in ids {
            let Some(habitant) = self.state.habitants.get(bot) else {
                continue;
            };
            let (ready_at, again_at, leave_at) =
                (habitant.ready_at, habitant.again_at, habitant.leave_at);
            let patience = habitant.persona().traits.patience;
            // it goes once it said what it had to
            if leave_at.is_some_and(|at| at <= now) && self.last_line_at(bot).is_none() {
                self.remove_bot(host, bot);
                continue;
            }
            if waiting && !self.state.ready.contains(&bot) && leave_at.is_none() {
                // everyone else ready: it does not keep them waiting
                let hurry = now + HURRY.1;
                if people_ready && ready_at.is_some_and(|at| at > hurry) {
                    let ticks = self.state.habitants.ticks(HURRY);
                    self.set_habitant(bot, |h| h.ready_at = Some(now + ticks));
                    continue;
                }
                match ready_at {
                    Some(at) if at <= now => {
                        let _ = self.vote(host, bot);
                        self.set_habitant(bot, |h| h.ready_at = None);
                    }
                    Some(_) => {}
                    None => {
                        // the patient take their time
                        let ticks = self.state.habitants.ticks(READY_TICKS);
                        let ticks = (ticks as f32 * (0.5 + patience)) as u64;
                        let ticks = match people_ready {
                            true => ticks.min(self.state.habitants.ticks(HURRY)),
                            false => ticks,
                        };
                        self.set_habitant(bot, |h| h.ready_at = Some(now + ticks));
                    }
                }
            }
            if ending && again_at.is_some_and(|at| at <= now) {
                self.set_habitant(bot, |h| h.again_at = None);
                if !self.state.again.contains(&bot) {
                    let _ = self.choose_again(host, bot);
                }
            }
        }
        self.speak_due(host);
    }

    /// Tells the mood of the habitant `bot`, if it is one, what happened to it.
    pub(super) fn feel(&mut self, bot: PlayerId, event: MoodEvent) {
        if let Some(habitant) = self.state.habitants.get_mut(bot) {
            habitant.mood.on(event);
            let temper = habitant.temper();
            if let Some(member) = self.state.roster.get_mut(bot) {
                member.temper = Some(temper);
            }
        }
    }

    /// Each minute of each habitant: tiredness grows, tilt fades; a minute waiting bores it.
    fn pass_minutes(&mut self) {
        let now = self.tick_now();
        let idle = matches!(
            self.state.phase,
            Phase::Waiting { .. } | Phase::Ending { .. }
        );
        let mut changed = false;
        for habitant in &mut self.state.habitants.people {
            if now >= habitant.minute_at + MINUTE {
                habitant.minute_at = now;
                habitant.mood.on(MoodEvent::MinutePassed);
                if idle {
                    habitant.mood.on(MoodEvent::Idle);
                }
                changed = true;
            }
        }
        if changed {
            self.show_tempers();
        }
    }

    fn set_habitant(&mut self, bot: PlayerId, change: impl FnOnce(&mut Habitant)) {
        if let Some(habitant) = self.state.habitants.get_mut(bot) {
            change(habitant);
        }
    }

    /// The round is over: each habitant feels its win or its loss, then decides whether it plays
    /// again (soon, as its habit says, or after a while) or leaves: after too many losses, tired,
    /// bored or tilted. Within a series, it plays on.
    pub(super) fn habitants_decide(&mut self, host: &dyn Host) {
        let now = self.tick_now();
        let unix = Self::unix_now(host);
        let standings = self.state.standings.clone();
        let series = self.series_goes_on();
        let ids: Vec<PlayerId> = self.state.habitants.people.iter().map(|h| h.id).collect();
        let policy = host.habitants_policy();
        let winner = standings
            .iter()
            .find(|standing| standing.won)
            .and_then(|standing| self.state.roster.get(standing.player))
            .map(|member| member.name.clone());
        let (mut won, mut lost, mut leaving) = (Vec::new(), Vec::new(), Vec::new());
        for bot in ids {
            let Some(standing) = standings.iter().find(|standing| standing.player == bot) else {
                continue;
            };
            let habitants = &mut self.state.habitants;
            let roll = habitants.roll();
            let soon = habitants.roll();
            let again_soon = habitants.ticks(AGAIN_SOON);
            let again_late = habitants.ticks(AGAIN_LATE);
            let leave = habitants.ticks(LEAVE_TICKS);
            let Some(habitant) = habitants.get_mut(bot) else {
                continue;
            };
            habitant.ready_at = None;
            habitant.mood.on(if standing.won {
                MoodEvent::Won
            } else {
                MoodEvent::Lost
            });
            if standing.won {
                won.push(bot);
            } else {
                lost.push(bot);
            }
            if series {
                continue;
            }
            let persona = habitant.persona();
            let minutes = unix.saturating_sub(habitant.since) / 60;
            // enough losses in a row and it goes, else the chance of a minute, once a round
            let losses = persona.habits().leaves_after_losses;
            let beaten = losses.is_some_and(|most| habitant.mood.losses_in_row >= most);
            // the admins turned the habitants off, or the hub gave its persona to another server
            let sent_away = !policy.enabled || policy.excluded.contains(&habitant.persona);
            if sent_away || beaten || habitant.mood.wants_to_leave(persona, minutes as u32, roll) {
                habitant.leave_at = Some(now + leave);
                leaving.push(bot);
            } else if soon < persona.habits().replays_at_once {
                habitant.again_at = Some(now + again_soon);
            } else {
                habitant.again_at = Some(now + again_late);
            }
        }
        self.react_some(&won, Trigger::Win, None);
        self.react_some(&lost, Trigger::Loss, winner.as_deref());
        for bot in leaving {
            self.react(bot, Trigger::Leave, None);
        }
        self.show_tempers();
    }
}
