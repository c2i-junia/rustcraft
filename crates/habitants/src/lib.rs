//! The habitants of the official network: AI players with a persona, a presence, a mood and a
//! voice, meant to be told apart from people no more than an average player is. This crate holds
//! the data and the decisions only; it calls nothing of the game.

pub mod clock;
pub mod mood;
pub mod names;
pub mod persona;
pub mod presence;
pub mod rng;
pub mod speech;

pub use mood::{human_win_chance, target_skill, Mood, MoodEvent, SkillTuner};
pub use persona::{
    by_id, by_name, is_habitant_name, population, Archetype, ChatStyle, Habits, Lang, Persona,
    Traits, BUILT_IN_SKIN_COUNT, POPULATION_SEED, POPULATION_SIZE,
};
pub use presence::{
    is_afk, next_change, online_now, population_target, session_at, Change, Session,
};
pub use speech::{
    classify, compose, lines, safe, should_speak, speak_chance, Context, Line, Trigger,
};
