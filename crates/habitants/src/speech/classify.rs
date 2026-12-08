//! What a person's line in the chat is, for a habitant: a greeting, a "gg", a question, "are you
//! a bot?", a mockery, its name. Plain word matching on the [`normalize`]d text, French and
//! English; the caller decides which habitant it concerns when the line names none.

use super::safety::normalize;
use super::Trigger;

const GREETINGS: &[&str] = &[
    "slt", "salut", "bonjour", "bjr", "bonsoir", "bsr", "yo", "wsh", "wesh", "coucou", "cc",
    "hello", "hi", "hey", "re", "hola", "plop", "salam", "yop", "yoo", "yooo", "heyy",
];
const GG: &[&str] = &["gg", "ggs", "ggwp", "gj", "wp", "bj", "ggg", "gge"];
const GG_PHRASES: &[&str] = &[
    "bien joue",
    "good game",
    "well played",
    "nice one",
    "trop fort",
];
const MOCKERIES: &[&str] = &[
    "nul",
    "nulle",
    "nuls",
    "noob",
    "nullos",
    "nulos",
    "eclate",
    "eclatee",
    "trash",
    "bouffon",
    "guignol",
    "naze",
    "claque",
    "ez",
    "ezz",
    "easy",
    "loser",
    "bad",
    "mauvais",
    "mauvaise",
    "pathetique",
    "nooob",
    "clown",
    "teube",
    "bot",
];
const MOCKERY_PHRASES: &[&str] = &[
    "trop facile",
    "trop nul",
    "t es nul",
    "tes nul",
    "get good",
    "git gud",
    "so bad",
    "t as rien",
    "mdr t es",
];
const BOT_WORDS: &[&str] = &[
    "bot",
    "bots",
    "robot",
    "robots",
    "ia",
    "ias",
    "npc",
    "npcs",
    "pnj",
    "pnjs",
    "ordi",
    "programme",
    "script",
    "intelligence",
    "artificielle",
    "artificial",
];
const BOT_PHRASES: &[&str] = &[
    "an ai",
    "a ai",
    "are you ai",
    "u ai",
    "ur ai",
    "r u ai",
    "you ai",
];
const ADDRESS: &[&str] = &[
    "t", "tes", "tu", "es", "est", "c", "toi", "vous", "you", "u", "ur", "are", "r", "re",
];
const INSIST: &[&str] = &[
    "serieux",
    "serieusement",
    "vraiment",
    "honnetement",
    "jure",
    "sans rire",
    "pour de vrai",
    "dis la verite",
    "dis moi la verite",
    "reponds",
    "seriously",
    "honestly",
    "really",
    "for real",
    "be honest",
    "tell the truth",
    "no joke",
];
const QUESTION_WORDS: &[&str] = &[
    "comment", "cmt", "pourquoi", "pk", "pq", "ou", "quand", "quel", "quelle", "quels", "qui",
    "quoi", "koi", "combien", "how", "what", "where", "why", "when", "which", "who",
];
const QUESTION_PHRASES: &[&str] = &[
    "c quoi",
    "c est quoi",
    "on fait",
    "faut faire",
    "est ce",
    "tu sais",
    "vous savez",
    "qqn sait",
    "quelqu un sait",
    "y a moyen",
    "on peut",
    "je peux",
    "how do",
    "can i",
    "anyone know",
];

fn has_phrase(padded: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| padded.contains(&format!(" {p} ")))
}

/// The forms of `name` a person may write: the whole name, and its first part when it has four
/// letters or more ("kevlar_92" → "kevlar"), in the [`normalize`]d form.
pub fn name_forms(name: &str) -> Vec<String> {
    let whole = normalize(name).replace(' ', "");
    let mut forms = vec![whole];
    let short: String = name
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_lowercase();
    if short.len() >= 4 && !forms.contains(&short) {
        forms.push(short);
    }
    forms
}

/// What the line `text` of a person is for the habitant named `name`, if anything it would react
/// to: by priority a serious insistence on its being a bot, "are you a bot?", a mockery, a "gg",
/// a greeting, a question, its name. A mockery or a "gg" that names nobody concerns the habitant
/// the author just played against; a question that names nobody, any habitant who would answer.
///
/// A second "are you a bot?" to the same habitant within a few minutes is an insistence too: the
/// caller turns it into [`Trigger::InsistedIfBot`].
pub fn classify(text: &str, name: &str) -> Option<Trigger> {
    let normal = normalize(text);
    if normal.is_empty() {
        return None;
    }
    let padded = format!(" {normal} ");
    let words: Vec<&str> = normal.split(' ').collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let as_words = normalize(name);
    let named = padded.contains(&format!(" {as_words} "))
        || name_forms(name).iter().any(|form| {
            words.iter().any(|w| w == form)
                || (form.len() >= 5 && normal.replace(' ', "").contains(form.as_str()))
        });
    let question = words.contains(&"?");

    let botty = has(BOT_WORDS) || has_phrase(&padded, BOT_PHRASES);
    if botty && (question || named || has(ADDRESS)) {
        let insisting = has_phrase(&padded, INSIST) || normal.matches('?').count() >= 3;
        return Some(if insisting {
            Trigger::InsistedIfBot
        } else {
            Trigger::AskedIfBot
        });
    }
    let addressed = named || has(ADDRESS);
    if (has(MOCKERIES) && (addressed || words.len() <= 2)) || has_phrase(&padded, MOCKERY_PHRASES) {
        return Some(Trigger::Mocked);
    }
    if has(GG) || has_phrase(&padded, GG_PHRASES) {
        return Some(Trigger::GgReceived);
    }
    let first = words.first().copied().unwrap_or("");
    if GREETINGS.contains(&first) && (words.len() <= 4 || named) {
        return Some(Trigger::Greeted);
    }
    if question && (has(QUESTION_WORDS) || has_phrase(&padded, QUESTION_PHRASES) || named) {
        return Some(Trigger::Question);
    }
    let asks = QUESTION_WORDS.contains(&first) || has_phrase(&padded, QUESTION_PHRASES);
    if asks && words.len() >= 3 {
        return Some(Trigger::Question);
    }
    named.then_some(Trigger::Mentioned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_told_apart() {
        let cases = [
            ("slt tlm", Some(Trigger::Greeted)),
            ("Salut kevlar", Some(Trigger::Greeted)),
            ("yo", Some(Trigger::Greeted)),
            ("gg", Some(Trigger::GgReceived)),
            ("bien joué kevlar", Some(Trigger::GgReceived)),
            ("gg wp all", Some(Trigger::GgReceived)),
            ("comment on fait pour sprint ?", Some(Trigger::Question)),
            ("cmt on va au bedwars", Some(Trigger::Question)),
            ("how do i jump", Some(Trigger::Question)),
            ("t'es un bot ?", Some(Trigger::AskedIfBot)),
            ("kevlar_92 est un bot", Some(Trigger::AskedIfBot)),
            ("are you a bot", Some(Trigger::AskedIfBot)),
            ("c une IA ?", Some(Trigger::AskedIfBot)),
            ("sérieux t'es une IA ?", Some(Trigger::InsistedIfBot)),
            (
                "non mais sérieusement, t'es un bot ou pas",
                Some(Trigger::InsistedIfBot),
            ),
            ("honestly are you an AI?", Some(Trigger::InsistedIfBot)),
            ("t'es nul kevlar", Some(Trigger::Mocked)),
            ("ez", Some(Trigger::Mocked)),
            ("trop facile", Some(Trigger::Mocked)),
            ("kevlar viens", Some(Trigger::Mentioned)),
            ("kevlar_92 tu viens ?", Some(Trigger::Question)),
            ("j'ai faim", None),
            ("les bots sont partout dans les jeux", None),
            ("", None),
        ];
        for (text, expected) in cases {
            assert_eq!(classify(text, "kevlar_92"), expected, "{text}");
        }
    }

    #[test]
    fn j_ai_is_not_an_ai() {
        assert_eq!(classify("j'ai gagné", "nyx"), None);
        assert_eq!(classify("j'ai une question", "nyx"), None);
    }

    #[test]
    fn names_are_found_in_their_forms() {
        assert_eq!(
            name_forms("kevlar_92"),
            vec!["kevlar92".to_string(), "kevlar".into()]
        );
        assert_eq!(classify("NYX ?", "nyx"), Some(Trigger::Question));
        assert_eq!(classify("zeyrox gg", "Zeyrox"), Some(Trigger::GgReceived));
    }
}
