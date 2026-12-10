//! The habitants of the official network: AI players with a persona, a presence, a mood and a
//! voice, meant to be told apart from people no more than an average player is.
//!
//! This crate holds the data and the decisions only: it calls nothing of the game, depends on
//! `serde` alone, and builds for `wasm32-wasip2` (the kit of the mini-games, the lobby's mod) as
//! natively (the hub). Everything it draws is deterministic: the same seed gives the same answer on
//! every machine. The design, the guardrails and how to use it:
//! `docs/reference/architecture/habitants.md`.
//!
//! - [`persona`]: who a habitant is. [`population`] is a fixed list of [`POPULATION_SIZE`]
//!   personas, found by [`by_id`] or [`by_name`]; each has a name, an [`Archetype`], its
//!   [`Traits`], a skin, a [`Lang`], a [`ChatStyle`], a weekly schedule and a level.
//! - [`presence`]: how many habitants a server wants ([`population_target`]), who is online
//!   ([`online_now`], [`session_at`], [`is_afk`]) and the next arrival or departure
//!   ([`next_change`]).
//! - [`mood`]: how a habitant feels ([`Mood`], moved by [`MoodEvent`]s) and the skill it plays at
//!   ([`target_skill`], corrected between rounds by [`SkillTuner`]).
//! - [`speech`]: when it speaks ([`should_speak`]), what and how ([`compose`] gives [`Line`]s
//!   with their delays), what a person's line is to it ([`classify`]), and the filter every line
//!   goes through ([`safe`]).
//! - [`clock`] (the hour in Paris) and [`rng`] (the deterministic chance) serve them.
//!
//! The guardrails hold in the data and are tested: no line claims to be human, a serious
//! insistence on its being a bot is always answered plainly, and every line of the banks passes
//! [`safe`] (no link, no long number, no insult, no personal question).
//!
//! ```
//! use rustcraft_habitants::{by_name, classify, compose, should_speak, Context, Mood, Trigger};
//!
//! let persona = by_name("Mathou").unwrap();
//! let mood = Mood::new(persona, 1_796_655_600);
//! let trigger = classify("slt mathou", &persona.name);
//! assert_eq!(trigger, Some(Trigger::Greeted));
//! let context = Context { name: Some("lou_tchoupi"), count: None };
//! if should_speak(persona, &mood, Trigger::Greeted, 0, 0.1) {
//!     for line in compose(persona, &mood, Trigger::Greeted, &context, 7) {
//!         assert!(rustcraft_habitants::safe(&line.text));
//!         // Send `line.text` as the habitant, `line.delay_ms` after the line before.
//!     }
//! }
//! ```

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
