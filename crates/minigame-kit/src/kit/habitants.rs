//! The habitants of the kit: on the official network ([`Host::habitants`]) the bots that fill a
//! round are habitants (`docs/HABITANTS.md`), players of the crate `rustcraft-habitants` whom the
//! people of the game do not tell from a person: a persona of the population online now, never
//! twice on the server nor named as a player there, its skin, its level, a skill set against the
//! people of the round between rounds, and a mood.
//!
//! What the kit keeps of each ([`Habitant`]) is saved with its state, as the bots' minds.

use rustcraft_habitants::{self as population, Mood, Persona, SkillTuner};
use rustcraft_modapi::bots::HabitantLook;
use rustcraft_modapi::{PlayerId, Vec3};
use serde::{Deserialize, Serialize};

use super::MiniGame;
use crate::bot_ai::{chance, noise, Temper};
use crate::game::{Game, Role};
use crate::host::Host;

/// The skill of the median person of a game, on the 0–1 scale of the personas: the kit does not
/// know the people's level, and the tuner of each habitant corrects it from the results.
pub const HUMAN_MEDIAN_SKILL: f32 = 0.5;
/// The skill of the 90th percentile of the people: no habitant plays above it.
pub const HUMAN_P90_SKILL: f32 = 0.8;

/// The personas online the kit draws a habitant among: the first ones of
/// [`online_now`](population::online_now), less likely to be drawn by another instance too.
const POOL: usize = 24;

/// The tries at a habitant whose name the server finds taken, before the kit's own bot.
const TRIES: usize = 4;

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
}

impl Habitants {
    /// A number in `0.0..1.0`, the next of the seed.
    pub fn roll(&mut self) -> f32 {
        self.draws += 1;
        chance(self.seed ^ noise(self.draws))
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
    /// already on the server or named as a player there. None when the population has no one
    /// left.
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
        excluded.extend(self.state.habitants.people.iter().map(|h| h.persona));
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
    pub(super) fn spawn_habitant(&mut self, host: &mut dyn Host, at: Vec3) -> Option<PlayerId> {
        let now = Self::unix_now(host);
        let mut refused = Vec::new();
        for _ in 0..TRIES {
            let persona = self.draw_persona(host, &refused)?;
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

    /// Forgets the habitant `bot`, gone.
    pub(super) fn forget_habitant(&mut self, bot: PlayerId) {
        self.state
            .habitants
            .people
            .retain(|habitant| habitant.id != bot);
    }
}
