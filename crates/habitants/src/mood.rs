//! How a habitant feels, and how good it should be.
//!
//! [`Mood`] moves with what happens to it ([`MoodEvent`]) and changes how it plays, talks and
//! when it leaves. [`target_skill`] sets its level against the people of its game: the median
//! person wins about 55 % of the duels against a habitant, some habitants of a game are better
//! than everyone and some clearly worse, and none is above the 90th percentile of the people.
//! [`SkillTuner`] corrects the level between rounds, never during one.

use serde::{Deserialize, Serialize};

use crate::clock;
use crate::persona::{Persona, Traits};

/// What happens to a habitant that moves its mood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoodEvent {
    /// It died.
    Died,
    /// It died a silly death (fell, walked into the void, its own trap).
    DiedStupidly,
    /// It killed someone.
    Killed,
    /// It won the game or the round.
    Won,
    /// It lost the game or the round.
    Lost,
    /// Someone mocked it.
    Mocked,
    /// Someone greeted it.
    Greeted,
    /// Someone said "gg" or praised it.
    Praised,
    /// A round started.
    RoundStarted,
    /// A minute passed (call it each minute of a session).
    MinutePassed,
    /// A minute passed with nothing to do (waiting, spectating).
    Idle,
    /// It spoke in the chat.
    Spoke,
}

/// The mood of a habitant, each part in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    /// How sure of itself it is (confiance).
    pub confidence: f32,
    /// How annoyed it is after losses and mockeries (tilt).
    pub tilt: f32,
    /// How tired it is (fatigue): it grows through a session, faster late at night.
    pub fatigue: f32,
    /// How bored it is (ennui).
    pub boredom: f32,
    /// How much it wants to talk now (envie de parler).
    pub chattiness: f32,
    /// The games it lost in a row.
    pub losses_in_row: u32,
    /// The traits of its persona, which set how much each event moves it.
    traits: Traits,
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

impl Mood {
    /// The mood of `persona` coming online at `unix_time`: rested but less so late at night,
    /// as sure of itself as it is good.
    pub fn new(persona: &Persona, unix_time: u64) -> Self {
        let hour = clock::paris_hour(unix_time);
        let fatigue = match hour {
            0..=1 => 0.3,
            2..=6 => 0.45,
            7..=9 | 23 => 0.15,
            _ => 0.05,
        };
        let t = persona.traits;
        Mood {
            confidence: clamp01(0.5 + (t.skill - 0.5) * 0.4),
            tilt: 0.0,
            fatigue,
            boredom: 0.0,
            chattiness: clamp01(t.talkativeness * 0.6),
            losses_in_row: 0,
            traits: t,
        }
    }

    /// The mood after `event`.
    pub fn on(&mut self, event: MoodEvent) {
        let t = self.traits;
        let prone = 0.3 + t.tilt_proneness;
        match event {
            MoodEvent::Died => {
                self.confidence -= 0.04;
                self.tilt += 0.06 * prone;
            }
            MoodEvent::DiedStupidly => {
                self.confidence -= 0.07;
                self.tilt += 0.1 * prone;
                self.chattiness += 0.1;
            }
            MoodEvent::Killed => {
                self.confidence += 0.05;
                self.tilt -= 0.03;
            }
            MoodEvent::Won => {
                self.confidence += 0.12;
                self.tilt *= 0.5;
                self.boredom -= 0.15;
                self.chattiness += 0.2;
                self.losses_in_row = 0;
            }
            MoodEvent::Lost => {
                self.confidence -= 0.08;
                self.tilt += 0.18 * prone;
                self.chattiness += 0.05 + 0.1 * t.tilt_proneness;
                self.losses_in_row += 1;
            }
            MoodEvent::Mocked => {
                self.tilt += 0.15 * prone;
                self.chattiness += 0.2;
            }
            MoodEvent::Greeted => self.chattiness += 0.3,
            MoodEvent::Praised => {
                self.chattiness += 0.15;
                self.tilt -= 0.05;
            }
            MoodEvent::RoundStarted => self.boredom -= 0.2,
            MoodEvent::MinutePassed => {
                self.fatigue += 1.0 / 240.0;
                self.tilt *= 0.96;
                self.confidence += (0.5 - self.confidence) * 0.02;
                let rest = t.talkativeness * 0.6;
                self.chattiness += (rest - self.chattiness) * 0.1;
            }
            MoodEvent::Idle => self.boredom += 0.05 * (1.2 - t.patience),
            MoodEvent::Spoke => self.chattiness -= 0.3,
        }
        self.confidence = clamp01(self.confidence);
        self.tilt = clamp01(self.tilt);
        self.fatigue = clamp01(self.fatigue);
        self.boredom = clamp01(self.boredom);
        self.chattiness = clamp01(self.chattiness);
    }

    /// How much of its skill it shows now, 0.6–1.1: sure of itself it plays better, tilted or
    /// tired worse.
    pub fn skill_factor(&self) -> f32 {
        (1.0 + 0.15 * (self.confidence - 0.5) - 0.2 * self.tilt - 0.15 * self.fatigue)
            .clamp(0.6, 1.1)
    }

    /// How careful it plays, 0–1: a fearful one flees at low health and keeps away from the
    /// edges; tilt makes it rash.
    pub fn caution(&self) -> f32 {
        clamp01(
            0.1 + 0.6 * (1.0 - self.traits.aggression) + 0.3 * (1.0 - self.confidence)
                - 0.35 * self.tilt,
        )
    }

    /// How much more (or less) it talks than its traits say, 0–2: chattiness and tilt make it
    /// talk, fatigue quiet.
    pub fn chat_factor(&self) -> f32 {
        (0.4 + 1.2 * self.chattiness + 0.3 * self.tilt - 0.3 * self.fatigue).clamp(0.0, 2.0)
    }

    /// The chance it leaves in the coming minute, `minutes_online` into its session: tiredness,
    /// boredom, tilt against patience, and losses in a row past its habit.
    pub fn leave_chance(&self, persona: &Persona, minutes_online: u32) -> f32 {
        let habits = persona.habits();
        if let Some(limit) = habits.leaves_after_losses {
            if self.losses_in_row >= limit {
                return 0.6;
            }
        }
        let impatience = 1.0 - self.traits.patience;
        let long = if minutes_online > 90 { 0.01 } else { 0.0 };
        let mut p = 0.002 + 0.02 * self.fatigue.powi(2) + 0.02 * self.boredom * impatience + long;
        if self.tilt > 0.7 {
            p += habits.rage_quit * self.tilt * 0.3;
        }
        p.clamp(0.0, 0.9)
    }

    /// Whether it leaves in the coming minute, with `roll` drawn in `[0, 1)`.
    pub fn wants_to_leave(&self, persona: &Persona, minutes_online: u32, roll: f32) -> bool {
        roll < self.leave_chance(persona, minutes_online)
    }
}

/// The spread of the duel model: a gap of this much skill makes the better one win about 73 %.
pub const DUEL_SPREAD: f32 = 0.15;
/// The share of the duels the median person should win against a habitant.
pub const HUMAN_WIN_TARGET: f32 = 0.55;

/// The chance a person of skill `human` wins a duel against a habitant of skill `habitant`
/// (skills on the persona's 0–1 scale): a logistic of their gap over [`DUEL_SPREAD`].
pub fn human_win_chance(human: f32, habitant: f32) -> f32 {
    1.0 / (1.0 + (-(human - habitant) / DUEL_SPREAD).exp())
}

/// How far each habitant of a game is from the level of the game, by its rank: the first is
/// better than everyone, the second clearly worse, the others in between. Averages near 0.
const RANK_OFFSETS: [f32; 8] = [0.16, -0.16, 0.06, -0.08, 0.1, -0.04, 0.02, -0.06];

/// The skill a habitant should play at in a game: `median_human` and `p90_human` are the median
/// and the 90th percentile of the skill of the people (of the game, or of the server), on the
/// persona's 0–1 scale; `persona_skill` its own ([`Persona::skill_at`]); `rank` its place among
/// the habitants of the game (0, 1, 2...). The median person wins about 55 % against the
/// habitants of the game on average; the persona's own skill pulls a quarter of the way; never
/// above `p90_human`.
pub fn target_skill(median_human: f32, p90_human: f32, persona_skill: f32, rank: usize) -> f32 {
    // The gap that gives the median person 55 %: SPREAD × ln(0.55 / 0.45).
    let even = median_human - DUEL_SPREAD * (HUMAN_WIN_TARGET / (1.0 - HUMAN_WIN_TARGET)).ln();
    let offset = RANK_OFFSETS[rank % RANK_OFFSETS.len()];
    let own = 0.25 * (persona_skill - median_human);
    (even + offset + own).clamp(0.02, p90_human.max(0.05))
}

/// The correction of the habitants' level from what happened in the duels, applied between
/// rounds: it moves the level of the next round toward the people winning 55 %.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillTuner {
    /// What is added to [`target_skill`], −0.2 to 0.2.
    pub offset: f32,
}

impl SkillTuner {
    /// The largest correction either way.
    pub const MAX_OFFSET: f32 = 0.2;

    /// After a round where the people won `human_wins` duels against the habitants and lost
    /// `human_losses`: a step of at most 0.05 toward 55 %, smaller with fewer duels.
    pub fn after_round(&mut self, human_wins: u32, human_losses: u32) {
        let duels = human_wins + human_losses;
        if duels == 0 {
            return;
        }
        let rate = human_wins as f32 / duels as f32;
        let weight = (duels as f32 / 10.0).min(1.0);
        let step = ((rate - HUMAN_WIN_TARGET) * 0.25 * weight).clamp(-0.05, 0.05);
        // People winning too much: the habitants get better, and the other way.
        self.offset = (self.offset + step).clamp(-Self::MAX_OFFSET, Self::MAX_OFFSET);
    }

    /// The skill to play at, [`target_skill`] corrected, still under `p90_human`.
    pub fn skill(&self, median_human: f32, p90_human: f32, persona_skill: f32, rank: usize) -> f32 {
        (target_skill(median_human, p90_human, persona_skill, rank) + self.offset)
            .clamp(0.02, p90_human.max(0.05))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persona::by_name;

    #[test]
    fn losses_tilt_and_wins_calm() {
        let grump = by_name("kevlar_92").unwrap();
        let mut mood = Mood::new(grump, clock::EPOCH + 20 * 3600);
        let calm = mood.skill_factor();
        for _ in 0..3 {
            mood.on(MoodEvent::Lost);
        }
        assert!(mood.tilt > 0.4, "{}", mood.tilt);
        assert!(mood.skill_factor() < calm);
        assert!(mood.caution() < 0.5);
        assert_eq!(mood.losses_in_row, 3);
        mood.on(MoodEvent::Won);
        assert_eq!(mood.losses_in_row, 0);
        assert!(mood.confidence > 0.3);
    }

    #[test]
    fn the_grump_tilts_more_than_the_chill() {
        let mut grump = Mood::new(by_name("kevlar_92").unwrap(), clock::EPOCH);
        let mut chill = Mood::new(by_name("Mathou").unwrap(), clock::EPOCH);
        for _ in 0..2 {
            grump.on(MoodEvent::Mocked);
            chill.on(MoodEvent::Mocked);
        }
        assert!(grump.tilt > chill.tilt);
    }

    #[test]
    fn a_tryhard_leaves_after_two_losses_in_a_row() {
        let tryhard = by_name("Zeyrox").unwrap();
        let mut mood = Mood::new(tryhard, clock::EPOCH + 20 * 3600);
        assert!(!mood.wants_to_leave(tryhard, 10, 0.5));
        mood.on(MoodEvent::Lost);
        mood.on(MoodEvent::Lost);
        assert!(mood.wants_to_leave(tryhard, 10, 0.5));
    }

    #[test]
    fn minutes_tire_and_calm_down() {
        let mut mood = Mood::new(by_name("nyx").unwrap(), clock::EPOCH + 14 * 3600);
        mood.on(MoodEvent::Mocked);
        let tilt = mood.tilt;
        for _ in 0..60 {
            mood.on(MoodEvent::MinutePassed);
        }
        assert!(mood.tilt < tilt / 2.0);
        assert!(mood.fatigue > 0.2);
    }

    #[test]
    fn the_median_person_wins_about_55_percent() {
        for median in [0.2, 0.4, 0.5, 0.7] {
            let p90 = (median + 0.25f32).min(1.0);
            let games = 6;
            let mean: f32 = (0..games)
                .map(|rank| human_win_chance(median, target_skill(median, p90, median, rank)))
                .sum::<f32>()
                / games as f32;
            assert!((0.52..=0.58).contains(&mean), "{median}: {mean}");
            // One habitant is better than the median, one clearly worse.
            assert!(target_skill(median, p90, median, 0) > median + 0.08);
            assert!(target_skill(median, p90, median, 1) < median - 0.15);
        }
    }

    #[test]
    fn never_above_the_90th_percentile() {
        for rank in 0..10 {
            assert!(target_skill(0.8, 0.85, 1.0, rank) <= 0.85);
            let tuner = SkillTuner { offset: 0.2 };
            assert!(tuner.skill(0.8, 0.85, 1.0, rank) <= 0.85);
        }
    }

    #[test]
    fn the_tuner_moves_toward_55_percent_between_rounds() {
        let mut tuner = SkillTuner::default();
        // People win 9 duels in 10: the habitants get better.
        tuner.after_round(9, 1);
        assert!(tuner.offset > 0.0);
        let mut tuner = SkillTuner::default();
        tuner.after_round(1, 9);
        assert!(tuner.offset < 0.0);
        for _ in 0..50 {
            tuner.after_round(0, 20);
        }
        assert_eq!(tuner.offset, -SkillTuner::MAX_OFFSET);
        let before = tuner.offset;
        tuner.after_round(0, 0);
        assert_eq!(tuner.offset, before);
    }
}
