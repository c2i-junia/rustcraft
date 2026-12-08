//! How a habitant types a line: its abbreviations, capitals, punctuation and accents, its typos
//! on an AZERTY keyboard, and the time it takes.

use crate::mood::Mood;
use crate::persona::ChatStyle;
use crate::rng::Rng;

/// The abbreviations of the server's chat, long form first.
const ABBREVIATIONS: &[(&str, &str)] = &[
    ("je sais pas", "jsp"),
    ("j'sais pas", "jsp"),
    ("je suis", "jsuis"),
    ("tout le monde", "tlm"),
    ("pourquoi", "pk"),
    ("comment", "cmt"),
    ("c'est", "c"),
    ("s'il te plaît", "stp"),
    ("t'inquiète", "tkt"),
    ("bien joué", "bj"),
    ("quelqu'un", "qqn"),
    ("quelque chose", "qqch"),
    ("merci", "mrc"),
    ("d'accord", "dac"),
    ("je vais", "jvais"),
    ("je me", "jme"),
    ("salut", "slt"),
    ("vraiment", "vrmt"),
    ("beaucoup", "bcp"),
    ("toujours", "tjrs"),
    ("maintenant", "mtn"),
    ("parce que", "pcq"),
    ("i don't know", "idk"),
    ("be right back", "brb"),
    ("good game", "gg"),
    ("you", "u"),
    ("are you", "r u"),
    ("thanks", "thx"),
    ("please", "pls"),
];

/// The rows of an AZERTY keyboard, for the keys next to one another.
const AZERTY: [&str; 3] = ["azertyuiop", "qsdfghjklm", "wxcvbn"];

/// The keys next to `c` on an AZERTY keyboard.
fn neighbours(c: char) -> Vec<char> {
    let rows: Vec<Vec<char>> = AZERTY.iter().map(|r| r.chars().collect()).collect();
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let Some(col) = row.iter().position(|&k| k == c) else {
            continue;
        };
        let col = col as isize;
        let mut add = |r: usize, cols: &[isize]| {
            for &k in cols {
                if k >= 0 {
                    if let Some(&key) = rows[r].get(k as usize) {
                        out.push(key);
                    }
                }
            }
        };
        add(r, &[col - 1, col + 1]);
        match r {
            0 => add(1, &[col - 1, col]),
            1 => {
                add(0, &[col, col + 1]);
                add(2, &[col - 1, col]);
            }
            _ => add(1, &[col, col + 1]),
        }
    }
    out
}

/// `text` with the phrase `from` written `to` where it stands as whole words.
fn replace_words(text: &str, from: &str, to: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::new();
    let mut rest = 0;
    let bytes = lower.as_bytes();
    let mut i = 0;
    while let Some(found) = lower[i..].find(from) {
        let at = i + found;
        let end = at + from.len();
        let before_ok = at == 0 || !(bytes[at - 1] as char).is_alphanumeric();
        let after_ok = end >= bytes.len() || !(bytes[end] as char).is_alphanumeric();
        if before_ok && after_ok && text.is_char_boundary(at) && text.is_char_boundary(end) {
            out.push_str(&text[rest..at]);
            out.push_str(to);
            rest = end;
        }
        i = end;
    }
    out.push_str(&text[rest..]);
    out
}

/// `text` without its accents.
fn strip_accents(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// `text` written in the style of `style`: abbreviated, without apostrophes, final punctuation
/// or accents for those who skip them, with a capital first letter for those who put one.
pub fn restyle(text: &str, style: &ChatStyle, rng: &mut Rng) -> String {
    let mut line = text.to_string();
    for (long, short) in ABBREVIATIONS {
        if rng.chance(style.abbreviations) {
            line = replace_words(&line, long, short);
        }
    }
    if !rng.chance(style.punctuation) {
        line = line.replace(['\'', '’'], "");
        while line.ends_with(['.', '!']) && line.chars().count() > 1 && !line.ends_with("...") {
            line.pop();
        }
        if line.ends_with('?') && line.len() > 1 && rng.chance(0.5) {
            line.pop();
            line = line.trim_end().to_string();
        }
        if rng.chance(0.5) {
            line = strip_accents(&line);
        }
    }
    let shouting = line.chars().any(char::is_alphabetic) && !line.chars().any(|c| c.is_lowercase());
    let first_word = line.split(' ').next().unwrap_or("").to_lowercase();
    let lowercase_word = [
        "gg", "mdr", "jsp", "tkt", "xd", "lol", "wsh", "slt", "re", "ok",
    ];
    if !shouting && !lowercase_word.contains(&first_word.as_str()) && !rng.chance(style.lowercase) {
        let mut chars = line.chars();
        if let Some(first) = chars.next() {
            line = first.to_uppercase().collect::<String>() + chars.as_str();
        }
    }
    line
}

/// A typo in `text`, maybe: each word of three letters or more but those of `keep` may get one,
/// with the chance `rate`; at most one a line. Gives the line and the word as it should have
/// been, for a correction ("*word").
pub fn typo(text: &str, rate: f32, keep: &[&str], rng: &mut Rng) -> Option<(String, String)> {
    let words: Vec<&str> = text.split(' ').collect();
    for (index, word) in words.iter().enumerate() {
        let letters: Vec<char> = word.chars().collect();
        let plain = letters.iter().all(|c| c.is_ascii_lowercase());
        if letters.len() < 3 || !plain || keep.iter().any(|k| k.eq_ignore_ascii_case(word)) {
            continue;
        }
        if !rng.chance(rate) {
            continue;
        }
        let at = 1 + rng.index(letters.len() - 1);
        let mut wrong = letters.clone();
        match rng.weighted(&[(0u8, 60), (1, 20), (2, 10), (3, 10)]) {
            Some(0) => {
                let near = neighbours(letters[at]);
                match rng.pick(&near) {
                    Some(&key) => wrong[at] = key,
                    None => continue,
                }
            }
            Some(1) => wrong.swap(at - 1, at),
            Some(2) => {
                wrong.remove(at);
            }
            _ => wrong.insert(at, letters[at]),
        }
        let wrong: String = wrong.into_iter().collect();
        if wrong == *word {
            continue;
        }
        let mut out = words.clone();
        out[index] = &wrong;
        return Some((out.join(" "), word.to_string()));
    }
    None
}

/// How long typing `text` takes, in milliseconds: its characters at the style's speed, slower
/// when tired, give or take a fifth.
pub fn typing_ms(text: &str, style: &ChatStyle, mood: &Mood, rng: &mut Rng) -> u32 {
    let chars = text.chars().count() as f32;
    let ms = chars / style.typing_cps * 1000.0 * (1.0 + 0.3 * mood.fatigue);
    (ms * rng.range_f32(0.8, 1.2)) as u32
}

/// How long reading before answering takes, in milliseconds: the style's range, longer when
/// tired.
pub fn reading_ms(style: &ChatStyle, mood: &Mood, rng: &mut Rng) -> u32 {
    let (low, high) = style.read_delay_ms;
    let ms = rng.range_u32(low, high) as f32 * (1.0 + 0.5 * mood.fatigue);
    ms as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_are_on_an_azerty_keyboard() {
        let n = neighbours('s');
        assert!(n.contains(&'q') && n.contains(&'d') && n.contains(&'z') && n.contains(&'x'));
        assert!(!n.contains(&'a') || n.contains(&'e'));
        assert!(neighbours('a').contains(&'z'));
        assert!(neighbours('?').is_empty());
    }

    #[test]
    fn abbreviations_take_whole_words() {
        assert_eq!(
            replace_words("je sais pas mdr", "je sais pas", "jsp"),
            "jsp mdr"
        );
        assert_eq!(replace_words("c'est parti", "c'est", "c"), "c parti");
        assert_eq!(replace_words("youpi", "you", "u"), "youpi");
        assert_eq!(replace_words("Salut toi", "salut", "slt"), "slt toi");
    }

    #[test]
    fn a_typo_changes_one_word_and_gives_it_back() {
        let mut rng = Rng::new(3);
        let (line, word) = typo("jai rien compris", 1.0, &[], &mut rng).unwrap();
        assert_ne!(line, "jai rien compris");
        assert_eq!(line.split(' ').count(), 3);
        assert!(["jai", "rien", "compris"].contains(&word.as_str()));
        assert!(typo("gg wp", 1.0, &[], &mut rng).is_none());
        assert!(typo("salut zeyrox", 1.0, &["salut", "zeyrox"], &mut rng).is_none());
    }
}
