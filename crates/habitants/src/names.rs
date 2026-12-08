//! The names of the habitants: pseudonyms in the style of the French players of 12 to 25 the
//! server has ("Zeyrox", "tonio13", "lea_mp4", "kevlar_92", "Mathou", "sxmuel"), in the format of
//! the hub's accounts, `[A-Za-z0-9_]{3,20}`, and at most [`MAX_NAME_LEN`] long.
//!
//! The tables below are part of what persists the personas: a change to one of them, or to the
//! patterns, renames habitants. `tests::the_population_does_not_change` pins the result.

use crate::rng::Rng;

/// The longest name of a habitant: the server cuts the names of its bots to 16 characters.
pub const MAX_NAME_LEN: usize = 16;
/// The shortest name of an account of the hub.
pub const MIN_NAME_LEN: usize = 3;

/// First names and nicknames of young French players, written as they type them.
const FIRST: &[&str] = &[
    "tonio", "mathou", "lea", "enzo", "maxou", "sacha", "ines", "lilou", "hugo", "nathan", "lucas",
    "theo", "noah", "jules", "louis", "gabin", "timeo", "mael", "nolan", "rayan", "ilyes", "adam",
    "yanis", "sami", "nael", "liam", "ethan", "mathis", "axel", "evan", "tom", "leo", "paul",
    "clement", "romain", "quentin", "bastien", "kevin", "dylan", "alexis", "julien", "camille",
    "chloe", "manon", "jade", "lina", "emma", "louise", "alice", "zoe", "lena", "nina", "sarah",
    "clara", "ambre", "lou", "rose", "anna", "eva", "maya", "jeanne", "juliette", "oceane",
    "lucie", "margaux", "pauline", "elsa", "noemie", "yasmine", "sofia", "louna", "mila", "romane",
    "samuel", "victor", "arthur", "raphael", "maxime", "baptiste", "florian", "loic", "yohan",
    "malik", "anis", "wassim", "ryan", "kenzo", "sohan", "elias", "marius", "basile", "robin",
    "simon", "lisa", "agathe", "celia", "jessica", "melissa", "salome", "elise", "inaya", "maelle",
];

/// Nicknames that stand alone, capitalized: "Mathou", "Maxou".
const NICK: &[&str] = &[
    "mathou",
    "maxou",
    "juju",
    "loulou",
    "nono",
    "titou",
    "pilou",
    "coco",
    "mimi",
    "nini",
    "polo",
    "bibou",
    "choupi",
    "fafa",
    "jojo",
    "lulu",
    "doudou",
    "tintin",
    "ptitlu",
    "momo",
    "pepito",
    "kiwi",
    "cocotte",
    "bichon",
    "nounou",
    "framboise",
    "tonio",
    "lili",
    "chacha",
    "zaza",
];

/// Words gamers make names of.
const WORD: &[&str] = &[
    "kevlar",
    "banane",
    "nomad",
    "moon",
    "grim",
    "shadow",
    "frost",
    "neon",
    "pixel",
    "ghost",
    "wolf",
    "fox",
    "raven",
    "storm",
    "blaze",
    "viper",
    "nova",
    "echo",
    "lynx",
    "onyx",
    "zen",
    "cosmo",
    "rocket",
    "turbo",
    "panda",
    "mango",
    "cookie",
    "croissant",
    "patate",
    "frite",
    "nugget",
    "tacos",
    "raclette",
    "brioche",
    "chaussette",
    "poulpe",
    "cactus",
    "pingouin",
    "loutre",
    "hibou",
    "castor",
    "renard",
    "lapin",
    "chaton",
    "flocon",
    "galet",
    "caillou",
    "orage",
    "brume",
    "braise",
    "comete",
    "glitch",
    "spark",
    "drift",
    "orbit",
    "quartz",
    "obsidian",
    "ember",
    "cyclone",
    "falcon",
    "tigre",
    "requin",
    "kraken",
    "phoenix",
    "yeti",
    "dodo",
];

/// The starts of invented gamer tags: "Zey" + "rox".
const TAG_START: &[&str] = &[
    "zey", "kay", "nox", "vex", "ryz", "kor", "zyl", "xan", "ny", "ka", "ze", "dra", "sky", "ven",
    "lux", "ar", "ky", "myr", "tor", "zer", "vel", "syn", "rek", "jin", "kal", "mor", "fen", "ax",
    "nek", "zak", "ori", "sha", "vy", "dex", "kro", "lyn",
];

/// The ends of invented gamer tags.
const TAG_END: &[&str] = &[
    "rox", "zen", "tis", "lix", "rion", "nos", "kai", "vyn", "zor", "ix", "yx", "on", "ka", "ra",
    "rax", "ven", "dor", "thos", "rys", "mo", "zio", "lo", "nyx", "das", "rek", "vio", "zan",
    "rok",
];

/// What follows an underscore: "lea_mp4", "enzo_lol".
const SUFFIX: &[&str] = &[
    "mp4", "mp3", "lol", "off", "xd", "jpg", "png", "exe", "pro", "zip", "wav", "hd", "ok", "fr",
    "yt", "gg", "tv", "ttv", "uwu", "jsp", "pasla", "afk",
];

/// What follows a word with an underscore: "banane_man".
const SECOND: &[&str] = &[
    "man", "girl", "boy", "king", "queen", "gamer", "games", "lover", "fan", "rose", "bleu",
    "noir", "dor", "sauvage", "volant", "mignon", "fou", "nocturne", "furtif", "perdu",
];

/// The French departments players put after their names: "tonio13", "kevlar_92".
const DEPARTMENT: &[&str] = &[
    "13", "33", "59", "69", "75", "92", "93", "94", "31", "44", "67", "06", "34", "35", "38", "76",
    "57", "62", "77", "78", "91", "95", "83", "84", "29", "56", "974", "971", "21", "25", "42",
    "45", "51", "54", "63", "64", "66", "68", "74", "80", "86", "87",
];

/// Whole short names: "nyx", "moon".
const SHORT: &[&str] = &[
    "nyx", "moon", "kaori", "sxmuel", "rito", "dorian", "nomad", "kayzen", "pyxl", "zephyr",
    "lynxie", "astra", "kyo", "miko", "hiro", "suki", "yuna", "ren", "kenji", "akira",
];

/// Substrings no name may contain: words a server would ban, names that give the habitant away,
/// and the names of famous people (players, streamers, artists, politicians).
pub const NAME_BANNED: &[&str] = &[
    // Gives it away.
    "bot",
    "npc",
    "pnj",
    "robot",
    "admin",
    "modo",
    "staff",
    "rustcraft",
    "serveur",
    "server",
    "habitant",
    "ai_",
    "_ai",
    "ia_",
    "_ia",
    "official",
    "officiel",
    "system",
    "systeme",
    // Vulgar.
    "pute",
    "bite",
    "merde",
    "chier",
    "sexe",
    "sex",
    "porn",
    "nazi",
    "hitler",
    "fdp",
    "ntm",
    "nique",
    "encul",
    "salope",
    "batard",
    "fuck",
    "shit",
    "bitch",
    "dick",
    "cock",
    "pussy",
    "nigg",
    "negr",
    "fag",
    "zob",
    "teub",
    "chatte",
    "couille",
    "branl",
    "suce",
    "kys",
    "weed",
    "beuh",
    "coke",
    "drogue",
    "cul_",
    "_cul",
    "connard",
    "conne",
    "pede",
    "gay",
    "lesb",
    "anal",
    "anus",
    "nichon",
    "boob",
    "tits",
    "slut",
    "whore",
    "rape",
    "viol",
    "kkk",
    "isis",
    "jihad",
    "pd_",
    "_pd",
    "69_",
    "_69",
    "420",
    // Famous people.
    "zidane",
    "zizou",
    "mbappe",
    "kylian",
    "griezmann",
    "benzema",
    "neymar",
    "messi",
    "ronaldo",
    "macron",
    "squeezie",
    "inoxtag",
    "michou",
    "gotaga",
    "kameto",
    "cyprien",
    "norman",
    "mastu",
    "joyca",
    "ninja",
    "pewdiepie",
    "mrbeast",
    "drake",
    "aminematue",
    "tiboinshape",
    "booba",
    "nekfeu",
    "orelsan",
    "angele",
    "mylene",
    "kendji",
    "zerator",
    "domingo",
    "locklear",
    "tchoupi",
    "pikachu",
    "mario",
    "sonic",
    "naruto",
    "goku",
];

/// Exact names no habitant takes (a name that is a famous one, or a word of the server).
const EXACT_BANNED: &[&str] = &[
    "jul", "sch", "ninho", "gims", "aya", "pnl", "lomepal", "admin",
];

/// Whether `name` is in the format of an account of the hub, `[A-Za-z0-9_]{3,20}`.
pub fn is_account_format(name: &str) -> bool {
    (3..=20).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether a habitant may be named `name`: the account format, at most [`MAX_NAME_LEN`], no
/// banned substring, not only digits and underscores.
pub fn is_acceptable(name: &str) -> bool {
    if !is_account_format(name) || name.len() > MAX_NAME_LEN {
        return false;
    }
    if !name.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if EXACT_BANNED.contains(&lower.as_str()) {
        return false;
    }
    // The banned words are checked on the name as it is and with its underscores and digits
    // taken away ("b_o_t", "s3x"): leet digits read as letters.
    let letters: String = lower
        .chars()
        .filter_map(|c| match c {
            '0' => Some('o'),
            '1' => Some('i'),
            '3' => Some('e'),
            '4' => Some('a'),
            '5' => Some('s'),
            '7' => Some('t'),
            '_' => None,
            c if c.is_ascii_digit() => None,
            c => Some(c),
        })
        .collect();
    let edged = format!("_{lower}_");
    !NAME_BANNED.iter().any(|word| {
        let core = word.trim_matches('_');
        if word.contains('_') {
            edged.contains(word)
        } else {
            lower.contains(core) || letters.contains(core)
        }
    })
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// `word` with one of its vowels typed as an `x` or a digit: "samuel" → "sxmuel", "theo" → "th3o".
fn mangle(word: &str, rng: &mut Rng) -> String {
    if word.len() < 4 {
        return format!("{word}_");
    }
    let vowels: Vec<usize> = word
        .char_indices()
        .filter(|(i, c)| *i > 0 && "aeiou".contains(*c))
        .map(|(i, _)| i)
        .collect();
    let Some(&at) = rng.pick(&vowels) else {
        return word.to_string();
    };
    let c = word.as_bytes()[at] as char;
    let by = match (c, rng.index(3)) {
        (_, 0) => 'x',
        ('e', _) => '3',
        ('a', _) => '4',
        ('o', _) => '0',
        ('i', _) => '1',
        _ => 'x',
    };
    let mut out = word.to_string();
    out.replace_range(at..at + 1, &by.to_string());
    out
}

/// A birth year of a player of 12 to 25, as written in a name: "2011", "08".
fn year(rng: &mut Rng) -> String {
    let y = rng.range_u32(2001, 2013);
    if rng.chance(0.5) {
        y.to_string()
    } else {
        format!("{:02}", y % 100)
    }
}

/// One name drawn from the patterns, maybe not acceptable nor unique: the caller checks.
pub fn draw(rng: &mut Rng) -> String {
    let pattern = *rng
        .weighted(&[
            (0u8, 14), // Zeyrox
            (1, 12),   // tonio13
            (2, 6),    // lilou_
            (3, 9),    // lea_mp4
            (4, 9),    // Mathou
            (5, 6),    // sxmuel
            (6, 8),    // pixel77, loutre_29
            (7, 7),    // banane_man
            (8, 6),    // mathis_frost
            (9, 3),    // nyx
            (10, 7),   // lucas2011
            (11, 3),   // itsmathis
            (12, 4),   // xNoctis
            (13, 3),   // MrCactus
            (14, 3),   // Hugo_R
        ])
        .unwrap_or(&0);
    let first = *rng.pick(FIRST).unwrap_or(&"lou");
    let word = *rng.pick(WORD).unwrap_or(&"moon");
    match pattern {
        0 => {
            let tag = format!(
                "{}{}",
                rng.pick(TAG_START).unwrap_or(&"zey"),
                rng.pick(TAG_END).unwrap_or(&"rox")
            );
            if rng.chance(0.75) {
                capitalize(&tag)
            } else {
                tag
            }
        }
        1 => {
            let dep = rng.pick(DEPARTMENT).unwrap_or(&"13");
            let base = if rng.chance(0.7) { first } else { word };
            if rng.chance(0.35) {
                format!("{base}_{dep}")
            } else {
                format!("{base}{dep}")
            }
        }
        2 => {
            let base = if rng.chance(0.6) {
                first
            } else {
                rng.pick(NICK).unwrap_or(&"lili")
            };
            if rng.chance(0.8) {
                format!("{base}_")
            } else {
                format!("{base}__")
            }
        }
        3 => format!("{first}_{}", rng.pick(SUFFIX).unwrap_or(&"mp4")),
        4 => {
            let nick = rng.pick(NICK).unwrap_or(&"mathou");
            if rng.chance(0.7) {
                capitalize(nick)
            } else {
                nick.to_string()
            }
        }
        5 => mangle(first, rng),
        6 => {
            let n = rng.range_u32(1, 99);
            if rng.chance(0.5) {
                format!("{word}{n}")
            } else {
                format!("{word}_{n:02}")
            }
        }
        7 => format!("{word}_{}", rng.pick(SECOND).unwrap_or(&"man")),
        8 => {
            if rng.chance(0.5) {
                format!("{first}_{word}")
            } else {
                format!("{}{}", capitalize(first), capitalize(word))
            }
        }
        9 => {
            let short = rng.pick(SHORT).unwrap_or(&"nyx");
            if rng.chance(0.4) {
                capitalize(short)
            } else {
                short.to_string()
            }
        }
        10 => {
            let base = if rng.chance(0.5) {
                capitalize(first)
            } else {
                first.to_string()
            };
            format!("{base}{}", year(rng))
        }
        11 => {
            let pre = rng
                .pick(&["its", "jsuis", "cmoi", "ptit", "the"])
                .unwrap_or(&"its");
            format!("{pre}{first}")
        }
        12 => {
            let tag = format!(
                "{}{}",
                rng.pick(TAG_START).unwrap_or(&"nox"),
                rng.pick(TAG_END).unwrap_or(&"tis")
            );
            if rng.chance(0.5) {
                format!("x{}", capitalize(&tag))
            } else {
                format!("x{}x", capitalize(first))
            }
        }
        13 => {
            let title = rng
                .pick(&["Mr", "Mme", "Sir", "Dr", "Capitaine"])
                .unwrap_or(&"Mr");
            format!("{title}{}", capitalize(word))
        }
        _ => {
            let initial = (b'A' + rng.index(26) as u8) as char;
            format!("{}_{initial}", capitalize(first))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_of_the_accounts_is_checked() {
        assert!(is_account_format("lea_mp4"));
        assert!(!is_account_format("lea.mp4"));
        assert!(!is_account_format("Bot Ada"));
        assert!(!is_account_format("ab"));
        assert!(is_acceptable("Zeyrox"));
        assert!(!is_acceptable("xBotx"));
        assert!(!is_acceptable("b_o_t_99"));
        assert!(!is_acceptable("s3xy"));
        assert!(!is_acceptable("Zidane10"));
        assert!(!is_acceptable("jul"));
        assert!(!is_acceptable("12345"));
        assert!(!is_acceptable("averyveryverylongname"));
    }

    #[test]
    fn the_tables_hold_no_banned_word() {
        let refused: Vec<&str> = [FIRST, NICK, WORD, SHORT, SECOND, TAG_START, TAG_END, SUFFIX]
            .iter()
            .flat_map(|table| table.iter().copied())
            .filter(|word| !is_acceptable(&format!("{word}12")))
            .collect();
        assert!(refused.is_empty(), "{refused:?}");
    }
}
