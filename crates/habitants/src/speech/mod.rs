//! What a habitant says, and when. Something happens ([`Trigger`]); the habitant may speak
//! ([`should_speak`]: most people speak little, the quiet ones almost never); if it does, it
//! picks a line of its archetype's bank, types it in its style with its typos, and sends it after
//! the time it takes to read and type ([`compose`]). [`classify`] tells what a person's line is
//! to a habitant, and every line goes through [`safe`].
//!
//! On "are you a bot?" a habitant dodges or jokes, and never says it is human; on a serious
//! insistence, it says plainly it is an AI player of the server, always.

pub mod bank_en;
pub mod bank_fr;
pub mod classify;
pub mod safety;
pub mod typing;

use serde::{Deserialize, Serialize};

pub use classify::classify;
pub use safety::{claims_human, safe, MAX_LINE_CHARS};

use crate::mood::Mood;
use crate::persona::{Archetype, Lang, Persona};
use crate::rng::Rng;

/// What makes a habitant maybe say something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Trigger {
    /// It comes online (on the lobby).
    Join,
    /// It leaves the server.
    Leave,
    /// A round starts.
    RoundStart,
    /// It won the game.
    Win,
    /// It lost the game (`{name}`: the winner).
    Loss,
    /// It died (`{name}`: who killed it).
    Death,
    /// It died a silly death: a fall, the void.
    StupidDeath,
    /// It killed someone (`{name}`: who).
    Kill,
    /// Someone said "gg" or "well played" (`{name}`: who).
    GgReceived,
    /// Someone greeted it or the room (`{name}`: who).
    Greeted,
    /// Someone asked a question (`{name}`: a player who might know).
    Question,
    /// Someone asked whether it is a bot.
    AskedIfBot,
    /// Someone insists, seriously, on knowing whether it is a bot or an AI.
    InsistedIfBot,
    /// Someone mocked it.
    Mocked,
    /// It sees again a player who beat it, or whom it beat (`{name}`).
    SeesRival,
    /// It found an ember of the lobby (`{n}`: how many it still misses).
    FoundEmber,
    /// It is back from being AFK (after someone spoke to it meanwhile).
    BackFromAfk,
    /// Someone wrote its name.
    Mentioned,
}

impl Trigger {
    /// Every trigger, in order.
    pub const ALL: [Trigger; 18] = [
        Trigger::Join,
        Trigger::Leave,
        Trigger::RoundStart,
        Trigger::Win,
        Trigger::Loss,
        Trigger::Death,
        Trigger::StupidDeath,
        Trigger::Kill,
        Trigger::GgReceived,
        Trigger::Greeted,
        Trigger::Question,
        Trigger::AskedIfBot,
        Trigger::InsistedIfBot,
        Trigger::Mocked,
        Trigger::SeesRival,
        Trigger::FoundEmber,
        Trigger::BackFromAfk,
        Trigger::Mentioned,
    ];

    /// The chance an average talker answers it, before its traits, mood and the room.
    fn base_chance(self) -> f32 {
        match self {
            Trigger::Join => 0.35,
            Trigger::Leave => 0.4,
            Trigger::RoundStart => 0.08,
            Trigger::Win => 0.55,
            Trigger::Loss => 0.35,
            Trigger::Death => 0.1,
            Trigger::StupidDeath => 0.3,
            Trigger::Kill => 0.08,
            Trigger::GgReceived => 0.4,
            Trigger::Greeted => 0.6,
            Trigger::Question => 0.35,
            Trigger::AskedIfBot => 0.6,
            Trigger::InsistedIfBot => 1.0,
            Trigger::Mocked => 0.5,
            Trigger::SeesRival => 0.3,
            Trigger::FoundEmber => 0.25,
            Trigger::BackFromAfk => 0.4,
            Trigger::Mentioned => 0.55,
        }
    }

    /// The emoticons that may end a line of it.
    fn emoticons(self) -> &'static [&'static str] {
        match self {
            Trigger::Win
            | Trigger::GgReceived
            | Trigger::Greeted
            | Trigger::Join
            | Trigger::Kill
            | Trigger::FoundEmber => &[":)", "^^", ":D", "xD"],
            Trigger::Loss | Trigger::Death | Trigger::StupidDeath | Trigger::Mocked => {
                &[":(", "xD", ":/"]
            }
            _ => &[":)", "xD"],
        }
    }
}

/// The lines of the bank of `archetype` for `trigger` in `lang`.
pub fn lines(lang: Lang, archetype: Archetype, trigger: Trigger) -> &'static [&'static str] {
    match lang {
        Lang::Fr => bank_fr::lines(archetype, trigger),
        Lang::En => bank_en::lines(archetype, trigger),
    }
}

/// The chance `persona` speaks on `trigger`, in its `mood`, with `recent_lines` lines said in
/// the room over the last minute: the trigger's own, times its talkativeness (the quiet ones
/// almost never), its mood, less in a busy room. Always 1 on a serious insistence on its being a
/// bot: it answers that one plainly.
pub fn speak_chance(persona: &Persona, mood: &Mood, trigger: Trigger, recent_lines: u32) -> f32 {
    if trigger == Trigger::InsistedIfBot {
        return 1.0;
    }
    let talk = persona.traits.talkativeness;
    let talker = 0.05 + 1.5 * talk * talk.sqrt();
    let crowd = 1.0 / (1.0 + recent_lines as f32 / 4.0);
    let mut p = trigger.base_chance() * talker * mood.chat_factor() * crowd;
    if trigger == Trigger::GgReceived
        && persona.habits().gg_only_after_win
        && mood.losses_in_row > 0
    {
        p *= 0.2;
    }
    p.clamp(0.0, 0.95)
}

/// Whether `persona` speaks on `trigger`, `roll` drawn in `[0, 1)` ([`speak_chance`]).
pub fn should_speak(
    persona: &Persona,
    mood: &Mood,
    trigger: Trigger,
    recent_lines: u32,
    roll: f32,
) -> bool {
    roll < speak_chance(persona, mood, trigger, recent_lines)
}

/// What a line of the bank may refer to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context<'a> {
    /// The other player of the trigger: who greeted, who won, who killed, the rival.
    pub name: Option<&'a str>,
    /// A count: the embers it still misses.
    pub count: Option<u32>,
}

/// A line to send in the chat, `delay_ms` after the one before (the first: after the trigger).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub delay_ms: u32,
}

/// How a habitant writes `name`: as it is, or half the time its first part in lowercase, as
/// people do ("lou_tchoupi" → "lou", "Zeyrox" → "zeyrox").
fn call(name: &str, rng: &mut Rng) -> String {
    if rng.chance(0.5) {
        let short: String = name
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_lowercase();
        if short.len() >= 3 {
            return short;
        }
    }
    name.to_string()
}

/// The text of `template` with its placeholders filled (`called`: the name as the habitant
/// writes it), or `None` when one has no value.
fn fill(template: &str, called: Option<&str>, context: &Context) -> Option<String> {
    let mut text = template.to_string();
    if text.contains("{name}") {
        text = text.replace("{name}", called?);
    }
    if text.contains("{n}") {
        text = text.replace("{n}", &context.count?.to_string());
    }
    Some(text)
}

/// What `persona` says on `trigger`, in its `mood`: a line of its bank that `context` can fill,
/// split where it has `|`, typed in its style (abbreviations, capitals, punctuation, emoticons),
/// maybe with a typo on an AZERTY keyboard followed one time in three by its correction
/// ("*word"), each line after the time to read (the first) and to type it. Every line passes
/// [`safe`]; when a styled one does not, the plain line is sent, and when that does not either,
/// nothing. A serious insistence on its being a bot is answered plainly, never styled. Call
/// [`should_speak`] first, and tell the mood ([`crate::MoodEvent::Spoke`]) after.
pub fn compose(
    persona: &Persona,
    mood: &Mood,
    trigger: Trigger,
    context: &Context,
    seed: u64,
) -> Vec<Line> {
    let mut rng = Rng::new(seed);
    let called = context.name.map(|name| call(name, &mut rng));
    let candidates: Vec<String> = lines(persona.lang, persona.archetype, trigger)
        .iter()
        .filter_map(|line| fill(line, called.as_deref(), context))
        .collect();
    let Some(chosen) = rng.pick(&candidates).cloned() else {
        return Vec::new();
    };
    let plain: Vec<String> = chosen.split('|').map(|s| s.trim().to_string()).collect();
    if !plain.iter().all(|l| safe(l)) {
        return Vec::new();
    }
    let style = persona.chat;
    let mut texts: Vec<String> = Vec::new();
    if trigger == Trigger::InsistedIfBot {
        texts = plain.clone();
    } else {
        let keep: Vec<&str> = context.name.into_iter().chain(called.as_deref()).collect();
        let typo_rate = style.typos * (1.0 + 0.5 * mood.tilt + 0.5 * mood.fatigue);
        let mut typoed = false;
        for (index, part) in plain.iter().enumerate() {
            let mut line = typing::restyle(part, &style, &mut rng);
            if index + 1 == plain.len() && rng.chance(style.emoji) {
                if let Some(emoticon) = rng.pick(trigger.emoticons()) {
                    line = format!("{line} {emoticon}");
                }
            }
            let mut correction = None;
            if !typoed {
                if let Some((wrong, word)) = typing::typo(&line, typo_rate, &keep, &mut rng) {
                    typoed = true;
                    line = wrong;
                    if rng.chance(1.0 / 3.0) {
                        correction = Some(format!("*{word}"));
                    }
                }
            }
            texts.push(line);
            texts.extend(correction);
        }
        if !texts.iter().all(|l| safe(l)) {
            texts = plain.clone();
        }
    }
    let mut out = Vec::with_capacity(texts.len());
    for (index, text) in texts.into_iter().enumerate() {
        let typing = typing::typing_ms(&text, &style, mood, &mut rng);
        let delay = if index == 0 {
            typing::reading_ms(&style, mood, &mut rng) + typing
        } else if text.starts_with('*') {
            rng.range_u32(600, 1500) + typing
        } else {
            rng.range_u32(150, 500) + typing
        };
        out.push(Line {
            text,
            delay_ms: delay,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persona::{by_name, population};
    use std::collections::HashSet;

    /// Every line of every bank, with its trigger.
    fn every_line() -> Vec<(Lang, Trigger, &'static str)> {
        let mut out = Vec::new();
        for lang in [Lang::Fr, Lang::En] {
            for archetype in Archetype::ALL {
                for trigger in Trigger::ALL {
                    for line in lines(lang, archetype, trigger) {
                        out.push((lang, trigger, *line));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn the_french_bank_is_rich() {
        let french: HashSet<&str> = every_line()
            .into_iter()
            .filter(|(lang, trigger, _)| *lang == Lang::Fr && *trigger != Trigger::InsistedIfBot)
            .map(|(_, _, line)| line)
            .collect();
        assert!(french.len() >= 500, "{} lines", french.len());
        for archetype in Archetype::ALL {
            for trigger in Trigger::ALL {
                assert!(!lines(Lang::Fr, archetype, trigger).is_empty());
                assert!(!lines(Lang::En, archetype, trigger).is_empty());
            }
        }
    }

    #[test]
    fn every_line_of_the_banks_is_safe() {
        for (_, trigger, line) in every_line() {
            for part in line.split('|') {
                let filled = part.replace("{name}", "lou_tchoupi").replace("{n}", "3");
                assert!(safe(&filled), "{trigger:?}: {filled}");
                assert!(filled.chars().count() <= MAX_LINE_CHARS);
            }
        }
    }

    #[test]
    fn no_line_claims_to_be_human() {
        // Beside the claims `safe` refuses, a denial is a claim too.
        let denials = [
            "non",
            "nan",
            "no",
            "nope",
            "pas du tout",
            "jamais",
            "of course not",
        ];
        for (_, trigger, line) in every_line() {
            assert!(!claims_human(line), "{line}");
            if trigger == Trigger::AskedIfBot {
                let normal = safety::normalize(line);
                for denial in denials {
                    assert!(
                        normal != denial && !normal.starts_with(&format!("{denial} ")),
                        "a denial: {line}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_serious_insistence_gets_a_plain_answer_from_everyone() {
        for persona in population() {
            let mood = Mood::new(persona, crate::clock::EPOCH);
            assert!(should_speak(
                persona,
                &mood,
                Trigger::InsistedIfBot,
                50,
                0.999
            ));
            let said = compose(
                persona,
                &mood,
                Trigger::InsistedIfBot,
                &Context::default(),
                7,
            );
            assert_eq!(said.len(), 1, "{}", persona.name);
            let text = said[0].text.to_lowercase();
            assert!(text.contains("ia") || text.contains("ai"), "{text}");
            let honest = match persona.lang {
                Lang::Fr => bank_fr::HONEST,
                Lang::En => bank_en::HONEST,
            };
            assert!(honest.contains(&said[0].text.as_str()));
        }
    }

    #[test]
    fn the_quiet_ones_almost_never_speak() {
        let nyx = by_name("nyx").unwrap();
        let mathou = by_name("Mathou").unwrap();
        let t = crate::clock::EPOCH + 15 * 3600;
        let (quiet, chill) = (Mood::new(nyx, t), Mood::new(mathou, t));
        for trigger in Trigger::ALL {
            if trigger == Trigger::InsistedIfBot {
                continue;
            }
            let q = speak_chance(nyx, &quiet, trigger, 0);
            assert!(q < 0.1, "{trigger:?}: {q}");
            assert!(speak_chance(mathou, &chill, trigger, 0) > q);
        }
        // A busy room makes everyone quieter.
        assert!(
            speak_chance(mathou, &chill, Trigger::Win, 20)
                < speak_chance(mathou, &chill, Trigger::Win, 0) / 3.0
        );
    }

    #[test]
    fn lines_are_typed_with_human_delays() {
        let tonio = by_name("tonio13").unwrap();
        let mood = Mood::new(tonio, crate::clock::EPOCH + 15 * 3600);
        let context = Context {
            name: Some("lou_tchoupi"),
            count: Some(3),
        };
        let mut typos = 0;
        let mut corrections = 0;
        for seed in 0..400 {
            for trigger in Trigger::ALL {
                let said = compose(tonio, &mood, trigger, &context, seed);
                assert!(!said.is_empty() && said.len() <= 3, "{trigger:?}");
                for (index, line) in said.iter().enumerate() {
                    assert!(safe(&line.text), "{}", line.text);
                    assert!(!line.text.contains('{') && !line.text.contains('|'));
                    let floor = if index == 0 { 800 } else { 150 };
                    assert!(line.delay_ms >= floor, "{} {}", line.text, line.delay_ms);
                    assert!(line.delay_ms < 30_000);
                    corrections += usize::from(line.text.starts_with('*'));
                }
                let plain = lines(tonio.lang, tonio.archetype, trigger);
                let first = &said[0].text;
                if !plain.iter().any(|p| p.split('|').any(|p| p == first)) {
                    typos += 1;
                }
            }
        }
        // Styled or typoed lines happen, and corrections follow some typos.
        assert!(typos > 100, "{typos}");
        assert!(corrections > 10, "{corrections}");
    }

    #[test]
    fn a_line_needs_its_placeholders() {
        let lea = by_name("lea_mp4").unwrap();
        let mood = Mood::new(lea, crate::clock::EPOCH);
        // SeesRival lines of the competitor all name the rival: without a name, nothing.
        let said = compose(lea, &mood, Trigger::SeesRival, &Context::default(), 1);
        assert!(said.is_empty());
        let context = Context {
            name: Some("lou_tchoupi"),
            count: None,
        };
        let said = compose(lea, &mood, Trigger::SeesRival, &context, 1);
        assert!(said[0].text.to_lowercase().contains("lou"));
    }

    #[test]
    fn composing_is_deterministic() {
        let p = by_name("pilouface").unwrap();
        let mood = Mood::new(p, crate::clock::EPOCH);
        let a = compose(p, &mood, Trigger::Win, &Context::default(), 42);
        let b = compose(p, &mood, Trigger::Win, &Context::default(), 42);
        assert_eq!(a, b);
    }
}
