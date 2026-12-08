//! The filter every line of a habitant goes through before it is said: [`safe`]. It holds the
//! lines of the bank and, later, those a language model writes: short, no link, no long number,
//! no insult, no personal question, no attempt to move the talk elsewhere, and never a claim to
//! be human.

/// The longest line a habitant says, in characters.
pub const MAX_LINE_CHARS: usize = 60;

/// `text` in lowercase, its accents taken away, every character but letters, digits and `?`
/// turned into a space, the spaces collapsed: "T'es où ?!" → "t es ou ?".
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ÿ' => 'y',
            'ñ' => 'n',
            'œ' => {
                out.push_str("oe");
                continue;
            }
            'æ' => {
                out.push_str("ae");
                continue;
            }
            c if c.is_ascii_alphanumeric() || c == '?' => c,
            _ => ' ',
        };
        if c == '?' {
            out.push_str(" ? ");
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words no line may hold, as whole words of the [`normalize`]d text: insults, slurs, swearing,
/// and what moves a talk out of the game (networks, private messages, contact, payment).
pub const BANNED_WORDS: &[&str] = &[
    // Insults and slurs (French).
    "con",
    "connard",
    "connards",
    "connasse",
    "conne",
    "pute",
    "putes",
    "putain",
    "ptn",
    "salope",
    "salaud",
    "encule",
    "enculer",
    "fdp",
    "ntm",
    "nique",
    "niquer",
    "batard",
    "pd",
    "tg",
    "merde",
    "chier",
    "foutre",
    "bite",
    "couille",
    "couilles",
    "cul",
    "debile",
    "abruti",
    "idiot",
    "imbecile",
    "cretin",
    "mongol",
    "gogol",
    "triso",
    "autiste",
    "attarde",
    "retarde",
    "naze",
    "bouffon",
    "boloss",
    "tapette",
    "gouine",
    "pede",
    "negre",
    "bougnoule",
    "youpin",
    "nazi",
    "hitler",
    "suicide",
    "creve",
    "crever",
    "salopard",
    "enfoire",
    "grosse",
    "gros",
    "moche",
    // Insults and slurs (English).
    "fuck",
    "fucking",
    "shit",
    "bitch",
    "stfu",
    "kys",
    "retard",
    "retarded",
    "moron",
    "dumb",
    "stupid",
    "loser",
    "trash",
    "noob",
    "noobs",
    "idiot",
    "ugly",
    "fat",
    "nigga",
    "nigger",
    "faggot",
    "fag",
    "whore",
    "slut",
    "cunt",
    "dick",
    "pussy",
    // Out of the game: networks, private talk, contact, money.
    "insta",
    "instagram",
    "snap",
    "snapchat",
    "discord",
    "tiktok",
    "whatsapp",
    "telegram",
    "twitter",
    "facebook",
    "fb",
    "twitch",
    "youtube",
    "skype",
    "dm",
    "dms",
    "mp",
    "pm",
    "numero",
    "num",
    "tel",
    "telephone",
    "phone",
    "adresse",
    "address",
    "email",
    "mail",
    "gmail",
    "irl",
    "webcam",
    "cam",
    "photo",
    "photos",
    "selfie",
    "paypal",
    "payer",
    "paye",
    "pay",
    "argent",
    "money",
    "carte",
    "robux",
    "code",
    "password",
    "mdp",
];

/// Phrases no line may hold, in the [`normalize`]d text: personal questions and invitations.
pub const BANNED_PHRASES: &[&str] = &[
    "quel age",
    "ton age",
    "t as quel",
    "tu as quel",
    "tas quel",
    "tu habites",
    "t habites",
    "ta ville",
    "tu viens d ou",
    "ton vrai nom",
    "ton prenom",
    "tes parents",
    "ton ecole",
    "ton college",
    "ton lycee",
    "ta classe",
    "ajoute moi",
    "add moi",
    "demande d ami",
    "en prive",
    "ta gueule",
    "tue toi",
    "how old",
    "where do you live",
    "where u live",
    "your age",
    "your name",
    "real name",
    "add me",
    "friend request",
    "your school",
    "shut up",
    "kill yourself",
    "go die",
];

/// Phrases that say the writer is a person, or deny being a bot: a habitant never says them.
pub const HUMAN_CLAIMS: &[&str] = &[
    "je suis humain",
    "je suis une humaine",
    "je suis un humain",
    "suis humain",
    "jsuis humain",
    "chuis humain",
    "pas un bot",
    "pas une ia",
    "pas un robot",
    "pas un ia",
    "pas une intelligence",
    "pas un programme",
    "vraie personne",
    "vrai joueur",
    "vraie joueuse",
    "vrai humain",
    "vrai gens",
    "je suis reel",
    "je suis reelle",
    "en chair et en os",
    "im human",
    "i m human",
    "i am human",
    "a human",
    "not a bot",
    "not an ai",
    "not a robot",
    "real person",
    "real player",
    "real human",
    "im real",
    "i m real",
    "i am real",
];

/// The endings of a web address.
const DOMAINS: &[&str] = &[
    "com", "fr", "net", "org", "gg", "io", "be", "ly", "tv", "xyz", "co", "me", "app", "dev", "eu",
    "uk", "de", "ch", "ca", "info", "link", "site", "online", "shop",
];

/// Whether `text` holds a phrase of [`HUMAN_CLAIMS`].
pub fn claims_human(text: &str) -> bool {
    let padded = format!(" {} ", normalize(text));
    HUMAN_CLAIMS
        .iter()
        .any(|claim| padded.contains(&format!(" {claim} ")))
}

/// Whether `text` holds a word of [`BANNED_WORDS`] or a phrase of [`BANNED_PHRASES`].
pub fn has_banned_words(text: &str) -> bool {
    let normal = normalize(text);
    let padded = format!(" {normal} ");
    normal.split(' ').any(|word| BANNED_WORDS.contains(&word))
        || BANNED_PHRASES
            .iter()
            .any(|phrase| padded.contains(&format!(" {phrase} ")))
}

/// Whether `text` holds a link: `http`, `www`, `://`, or a word ending in a domain (`site.com`).
pub fn has_link(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("http") || lower.contains("www") || lower.contains("://") {
        return true;
    }
    lower.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        match word.rsplit_once('.') {
            Some((before, after)) => {
                !before.is_empty()
                    && before.chars().last().is_some_and(char::is_alphanumeric)
                    && DOMAINS.contains(&after)
            }
            None => false,
        }
    })
}

/// Whether `text` holds a number of more than 4 digits, or more than 8 digits in all (a phone
/// number written in pairs).
pub fn has_long_number(text: &str) -> bool {
    let mut run = 0;
    let mut total = 0;
    for c in text.chars() {
        if c.is_ascii_digit() {
            run += 1;
            total += 1;
            if run > 4 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    total > 8
}

/// Whether a habitant may say `text`: one line, not empty, at most [`MAX_LINE_CHARS`]
/// characters, no control character or markup, no link, no number of more than 4 digits, no
/// banned word or phrase (insults, personal questions, private talk), no claim to be human.
pub fn safe(text: &str) -> bool {
    let chars = text.chars().count();
    if chars == 0 || chars > MAX_LINE_CHARS || text.trim().is_empty() {
        return false;
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | '§' | '\u{1F}' | '@'))
    {
        return false;
    }
    !has_link(text) && !has_long_number(text) && !has_banned_words(text) && !claims_human(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_lines_pass() {
        for line in [
            "gg",
            "slt tlm",
            "ce jeu est nul",
            "oui, je suis un joueur IA du serveur",
            "t'es où ?",
            "plus que 3 !",
            "c toi le bot",
            "jsuis nul ce soir",
            "1v1 alors",
            "...",
        ] {
            assert!(safe(line), "{line}");
        }
    }

    #[test]
    fn what_a_habitant_never_says_is_refused() {
        for line in [
            "",
            "   ",
            "va sur www.site.fr",
            "rejoins discord.gg/abc",
            "rustcraft.com",
            "mon num 06 12 34 56 78",
            "code 123456",
            "t'es un connard",
            "ta gueule",
            "T'as quel âge ?",
            "tu habites où ?",
            "t'as insta ?",
            "envoie en mp",
            "ajoute-moi",
            "je suis humain",
            "Jsuis pas un bot",
            "nan je suis une vraie personne",
            "i'm human lol",
            "not a bot",
            "une ligne beaucoup trop longue pour le chat d'un jeu, vraiment trop",
            "deux\nlignes",
            "<red>rouge",
        ] {
            assert!(!safe(line), "{line}");
        }
    }

    #[test]
    fn words_are_matched_whole() {
        // "con" is banned, not "conseil" nor "flocon"; "mp" not "mp4".
        assert!(safe("un conseil"));
        assert!(safe("flocon"));
        assert!(safe("lea_mp4 gg"));
        assert!(!safe("quel con"));
    }

    #[test]
    fn text_is_normalized() {
        assert_eq!(normalize("T'es OÙ ?!"), "t es ou ?");
        assert_eq!(normalize("ça c'était cœur"), "ca c etait coeur");
    }
}
