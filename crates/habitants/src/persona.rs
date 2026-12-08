//! Who a habitant is: its persona. A fixed population of [`POPULATION_SIZE`] personas is drawn
//! from [`POPULATION_SEED`], the same on every machine and every version while the seed and the
//! tables stay: a persona is persisted by its id or its name alone, with no database.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::clock::{self, HOURS_IN_WEEK};
use crate::names;
use crate::rng::{self, Rng};

/// The seed of the population. Changing it renames and redraws every habitant.
pub const POPULATION_SEED: u64 = 0x4252_4153_4945_5231; // "BRASIER1"
/// The number of personas of the population.
pub const POPULATION_SIZE: usize = 240;
/// The number of skins shipped with the game (`shared::players::skin::BUILT_IN_SKINS`); a
/// habitant wears one of them but the first, "Wanderer", the skin of a player who chose none.
pub const BUILT_IN_SKIN_COUNT: u8 = 12;
/// How far a persona's traits are drawn around those of its archetype, either way.
pub const TRAIT_SPREAD: f32 = 0.15;

/// The eight kinds of players a persona starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Archetype {
    /// Sprints everywhere, plays to win, chains games; leaves after two losses in a row.
    Tryhard,
    /// Plays for the mood, greets, comments the scenery, asks for a rematch.
    Chill,
    /// Gets lost, falls, follows others, asks questions; gets better over the weeks.
    Newcomer,
    /// Plays to win but a good sport; remembers who beat them and says so.
    Competitor,
    /// Does silly things on purpose, jokes, plays on whatever happens.
    Joker,
    /// Tours the islands, hunts the embers, stays AFK long, comes late.
    Explorer,
    /// Blames the lag, finds the game unfair, leaves angry, comes back; never insults.
    Grump,
    /// Almost never speaks; steady and efficient. The hardest to tell.
    Quiet,
}

impl Archetype {
    /// Every archetype, in order.
    pub const ALL: [Archetype; 8] = [
        Archetype::Tryhard,
        Archetype::Chill,
        Archetype::Newcomer,
        Archetype::Competitor,
        Archetype::Joker,
        Archetype::Explorer,
        Archetype::Grump,
        Archetype::Quiet,
    ];

    /// Its id, for logs and the admin: `tryhard`, `chill`, `newcomer`...
    pub fn id(self) -> &'static str {
        match self {
            Archetype::Tryhard => "tryhard",
            Archetype::Chill => "chill",
            Archetype::Newcomer => "newcomer",
            Archetype::Competitor => "competitor",
            Archetype::Joker => "joker",
            Archetype::Explorer => "explorer",
            Archetype::Grump => "grump",
            Archetype::Quiet => "quiet",
        }
    }

    /// The traits its personas are drawn around.
    pub fn base_traits(self) -> Traits {
        let t = |skill, aggression, talkativeness, patience, curiosity, tilt_proneness| Traits {
            skill,
            aggression,
            talkativeness,
            patience,
            curiosity,
            tilt_proneness,
        };
        match self {
            Archetype::Tryhard => t(0.85, 0.80, 0.15, 0.30, 0.20, 0.70),
            Archetype::Chill => t(0.45, 0.20, 0.70, 0.85, 0.65, 0.15),
            Archetype::Newcomer => t(0.20, 0.35, 0.60, 0.55, 0.80, 0.30),
            Archetype::Competitor => t(0.70, 0.55, 0.55, 0.65, 0.40, 0.35),
            Archetype::Joker => t(0.50, 0.40, 0.75, 0.60, 0.70, 0.20),
            Archetype::Explorer => t(0.55, 0.25, 0.30, 0.80, 0.95, 0.20),
            Archetype::Grump => t(0.60, 0.70, 0.50, 0.25, 0.30, 0.90),
            Archetype::Quiet => t(0.65, 0.50, 0.05, 0.75, 0.45, 0.25),
        }
    }

    /// Its tics, in words: what the layers that move a habitant should make it do.
    pub fn tics(self) -> &'static [&'static str] {
        match self {
            Archetype::Tryhard => &[
                "sprints all the time, jumps while walking",
                "says gg only after a win",
                "queues again at once (/play)",
                "leaves after two losses in a row",
            ],
            Archetype::Chill => &[
                "greets the lobby on arrival",
                "looks at the crystal for a long time",
                "plays again with the players it knows",
            ],
            Archetype::Newcomer => &[
                "follows a random player",
                "falls off the jump pads",
                "misses the sprint jump",
                "asks how things work",
            ],
            Archetype::Competitor => &[
                "congratulates the winner by name",
                "goes after whoever beat them",
                "comes back for a team game",
            ],
            Archetype::Joker => &[
                "crouches again and again before a player",
                "places odd blocks in Replica",
                "jumps into the void on purpose",
            ],
            Archetype::Explorer => &[
                "hunts the 12 embers",
                "goes AFK for 3 to 8 minutes",
                "comes late to the waiting room",
            ],
            Archetype::Grump => &[
                "plays worse while grumbling",
                "leaves in the middle of the results",
                "comes back 10 minutes later",
            ],
            Archetype::Quiet => &[
                "says gg one game in five",
                "always stands at the same spot of the lobby",
                "never answers",
            ],
        }
    }

    /// Its habits, as numbers for the layers that move a habitant.
    pub fn habits(self) -> Habits {
        let base = Habits {
            sprint: 0.5,
            jump_while_walking: 0.05,
            crouch_spam: 0.02,
            afk_chance: 0.25,
            afk_minutes: (2, 5),
            follows_players: 0.1,
            seeks_embers: 0.2,
            stays_in_place: 0.1,
            jumps_into_void: 0.0,
            leaves_after_losses: None,
            replays_at_once: 0.5,
            gg_only_after_win: false,
            late_to_waiting_room: 0.1,
            rage_quit: 0.0,
        };
        match self {
            Archetype::Tryhard => Habits {
                sprint: 0.95,
                jump_while_walking: 0.5,
                afk_chance: 0.05,
                afk_minutes: (1, 2),
                seeks_embers: 0.05,
                leaves_after_losses: Some(2),
                replays_at_once: 0.95,
                gg_only_after_win: true,
                late_to_waiting_room: 0.0,
                rage_quit: 0.15,
                ..base
            },
            Archetype::Chill => Habits {
                sprint: 0.3,
                stays_in_place: 0.25,
                replays_at_once: 0.7,
                ..base
            },
            Archetype::Newcomer => Habits {
                sprint: 0.2,
                follows_players: 0.5,
                seeks_embers: 0.3,
                replays_at_once: 0.6,
                late_to_waiting_room: 0.2,
                ..base
            },
            Archetype::Competitor => Habits {
                sprint: 0.75,
                jump_while_walking: 0.15,
                afk_chance: 0.1,
                replays_at_once: 0.85,
                late_to_waiting_room: 0.03,
                ..base
            },
            Archetype::Joker => Habits {
                crouch_spam: 0.3,
                jump_while_walking: 0.2,
                jumps_into_void: 0.08,
                replays_at_once: 0.8,
                ..base
            },
            Archetype::Explorer => Habits {
                sprint: 0.4,
                afk_chance: 0.6,
                afk_minutes: (3, 8),
                seeks_embers: 0.9,
                replays_at_once: 0.3,
                late_to_waiting_room: 0.4,
                ..base
            },
            Archetype::Grump => Habits {
                sprint: 0.6,
                replays_at_once: 0.4,
                rage_quit: 0.35,
                leaves_after_losses: Some(3),
                ..base
            },
            Archetype::Quiet => Habits {
                sprint: 0.55,
                stays_in_place: 0.7,
                afk_chance: 0.3,
                follows_players: 0.0,
                replays_at_once: 0.6,
                ..base
            },
        }
    }

    /// Its weight of being online at `hour` (0–23) of `day` (0 Monday – 6 Sunday), in Paris.
    fn schedule_weight(self, day: usize, hour: usize) -> u8 {
        let weekend = day >= 5;
        let wednesday = day == 2;
        let evening = (18..24).contains(&hour);
        let late = hour < 2;
        let night = (2..9).contains(&hour);
        let w = match self {
            Archetype::Tryhard => match hour {
                20..=23 | 0 => 100,
                18 | 19 | 1 => 60,
                14..=17 if weekend || wednesday => 70,
                _ if night => 4,
                _ => 10,
            },
            Archetype::Chill => match hour {
                10..=18 if weekend => 90,
                13..=18 if wednesday => 80,
                16..=18 => 60,
                13..=15 => 35,
                19..=21 => 30,
                _ if night || late => 4,
                _ => 12,
            },
            Archetype::Newcomer => match hour {
                13..=18 if wednesday => 100,
                14..=18 if weekend => 80,
                10 | 11 if weekend => 50,
                17 | 18 => 80,
                19 | 20 => 40,
                _ if night || late || hour >= 22 => 3,
                _ => 10,
            },
            Archetype::Competitor => match hour {
                18..=22 if !weekend => 100,
                15..=22 if weekend => 60,
                23 => 30,
                _ if night || late => 4,
                _ => 12,
            },
            Archetype::Joker => match hour {
                21..=23 | 0 | 1 => 100,
                14..=20 if weekend => 40,
                17..=20 => 25,
                _ if night => 6,
                _ => 10,
            },
            Archetype::Explorer => match hour {
                9..=23 => 40,
                0 | 1 => 25,
                _ => 8,
            },
            Archetype::Grump => match hour {
                18..=23 => 90,
                0 => 40,
                14..=17 if weekend => 40,
                _ if night => 4,
                _ => 10,
            },
            Archetype::Quiet => match hour {
                22 | 23 | 0..=3 => 100,
                4..=6 => 45,
                7 | 8 => 15,
                _ if evening => 30,
                _ => 8,
            },
        };
        w.max(2)
    }

    /// Its displayed level in the week of the epoch, as a range, and its gain in hundredths of a
    /// level a week.
    fn level_curve(self) -> ((u32, u32), (u32, u32)) {
        match self {
            Archetype::Tryhard => ((18, 45), (100, 250)),
            Archetype::Chill => ((5, 20), (40, 120)),
            Archetype::Newcomer => ((1, 4), (200, 400)),
            Archetype::Competitor => ((12, 35), (80, 200)),
            Archetype::Joker => ((5, 18), (40, 120)),
            Archetype::Explorer => ((8, 25), (50, 130)),
            Archetype::Grump => ((10, 30), (50, 150)),
            Archetype::Quiet => ((10, 35), (60, 160)),
        }
    }
}

/// The traits of a persona, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traits {
    /// How well it plays (adresse): aim, reaction, parkour.
    pub skill: f32,
    /// How much it attacks rather than waits (agressivité).
    pub aggression: f32,
    /// How much it speaks (bavardage).
    pub talkativeness: f32,
    /// How long it bears losing, waiting or being bored (patience).
    pub patience: f32,
    /// How much it wanders and looks around (curiosité).
    pub curiosity: f32,
    /// How fast it tilts after a loss or a mockery (propension au tilt).
    pub tilt_proneness: f32,
}

/// The language a persona writes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    Fr,
    En,
}

/// How a persona types in the chat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatStyle {
    /// The chance it writes a line all in lowercase (else its first letter is a capital).
    pub lowercase: f32,
    /// The chance of a typo in each word of three letters or more.
    pub typos: f32,
    /// The chance it abbreviates what can be ("je sais pas" → "jsp").
    pub abbreviations: f32,
    /// The chance a line ends with an emoticon (":)", "xD").
    pub emoji: f32,
    /// The chance it keeps the apostrophes and the final punctuation of a line.
    pub punctuation: f32,
    /// How fast it types, in characters a second.
    pub typing_cps: f32,
    /// How long it takes to read what it answers, in milliseconds: the least and the most.
    pub read_delay_ms: (u32, u32),
}

/// What a habitant tends to do, as chances and counts, for the layers that move it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habits {
    /// The share of its moves it sprints.
    pub sprint: f32,
    /// The chance a second of walking has a jump.
    pub jump_while_walking: f32,
    /// The chance a pause before a player turns into crouching again and again.
    pub crouch_spam: f32,
    /// The chance a session has an AFK pause.
    pub afk_chance: f32,
    /// The length of an AFK pause, in minutes: the least and the most.
    pub afk_minutes: (u32, u32),
    /// The chance it follows a player around rather than going its way.
    pub follows_players: f32,
    /// The chance, at a loose end in the lobby, it goes after the embers.
    pub seeks_embers: f32,
    /// The chance, at a loose end in the lobby, it goes back to its usual spot.
    pub stays_in_place: f32,
    /// The chance it jumps into the void for a laugh when nothing is at stake.
    pub jumps_into_void: f32,
    /// The losses in a row after which it leaves the server, if any.
    pub leaves_after_losses: Option<u32>,
    /// The chance it plays again at once at the end of a game.
    pub replays_at_once: f32,
    /// Whether it says "gg" only after a win.
    pub gg_only_after_win: bool,
    /// The chance it comes late to a waiting room.
    pub late_to_waiting_room: f32,
    /// The chance it leaves at once after a loss while tilted.
    pub rage_quit: f32,
}

/// A habitant: who it is, how it plays, talks and comes online. Drawn once from the seed of the
/// population, never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Persona {
    /// Its id, its index in the population.
    pub id: u32,
    /// Its name, in the format of the hub's accounts, unique without case.
    pub name: String,
    /// The kind of player it is.
    pub archetype: Archetype,
    /// Its traits, drawn around those of its archetype, in the week of the epoch (its skill then
    /// grows: [`Persona::skill_at`]).
    pub traits: Traits,
    /// Its skin: an index into the game's built-in skins, never 0.
    pub skin: u8,
    /// The language it writes in.
    pub lang: Lang,
    /// How it types.
    pub chat: ChatStyle,
    /// Its weight of being online at each hour of the week in Paris (0 = Monday 00:00), 2–100.
    pub schedule: Vec<u8>,
    /// Its displayed level in the week of the epoch.
    pub base_level: u32,
    /// The levels it gains a week, in hundredths.
    pub level_gain: u32,
}

impl Persona {
    /// Its habits, those of its archetype.
    pub fn habits(&self) -> Habits {
        self.archetype.habits()
    }

    /// The level shown on its name plate at `unix_time`: it grows week after week, faster for a
    /// newcomer, never back.
    pub fn level_at(&self, unix_time: u64) -> u32 {
        let weeks = clock::week_index(unix_time);
        let gained = (u64::from(self.level_gain) * weeks / 100).min(10_000) as u32;
        self.base_level + gained
    }

    /// Its skill at `unix_time`: a newcomer gets better over the first months, the others a little.
    pub fn skill_at(&self, unix_time: u64) -> f32 {
        let weeks = clock::week_index(unix_time).min(52) as f32;
        let gain = match self.archetype {
            Archetype::Newcomer => (0.025 * weeks).min(0.35),
            _ => (0.003 * weeks).min(0.06),
        };
        (self.traits.skill + gain).min(0.95)
    }

    /// Its weight of being online at `unix_time` (2–100).
    pub fn schedule_weight(&self, unix_time: u64) -> u8 {
        self.schedule[clock::paris_hour_of_week(unix_time)]
    }

    /// Whether it is named `name`, case aside.
    pub fn is_named(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

/// The first eight personas, one of each archetype, those the proposal named.
const FIGUREHEADS: [(&str, Archetype); 8] = [
    ("Zeyrox", Archetype::Tryhard),
    ("Mathou", Archetype::Chill),
    ("tonio13", Archetype::Newcomer),
    ("lea_mp4", Archetype::Competitor),
    ("pilouface", Archetype::Joker),
    ("sxmuel", Archetype::Explorer),
    ("kevlar_92", Archetype::Grump),
    ("nyx", Archetype::Quiet),
];

/// The share of each archetype in the population, out of 240.
const ARCHETYPE_WEIGHTS: [(Archetype, u32); 8] = [
    (Archetype::Tryhard, 30),
    (Archetype::Chill, 36),
    (Archetype::Newcomer, 36),
    (Archetype::Competitor, 30),
    (Archetype::Joker, 28),
    (Archetype::Explorer, 28),
    (Archetype::Grump, 24),
    (Archetype::Quiet, 28),
];

fn spread(rng: &mut Rng, base: f32) -> f32 {
    (base + rng.range_f32(-TRAIT_SPREAD, TRAIT_SPREAD)).clamp(0.0, 1.0)
}

fn draw_traits(rng: &mut Rng, archetype: Archetype) -> Traits {
    let b = archetype.base_traits();
    Traits {
        skill: spread(rng, b.skill),
        aggression: spread(rng, b.aggression),
        talkativeness: spread(rng, b.talkativeness),
        patience: spread(rng, b.patience),
        curiosity: spread(rng, b.curiosity),
        tilt_proneness: spread(rng, b.tilt_proneness),
    }
}

fn draw_chat(rng: &mut Rng, archetype: Archetype) -> ChatStyle {
    // lowercase, typos, abbreviations, emoji, punctuation, cps.
    let (lowercase, typos, abbreviations, emoji, punctuation, cps) = match archetype {
        Archetype::Tryhard => (0.9, 0.03, 0.8, 0.01, 0.1, 5.5),
        Archetype::Chill => (0.75, 0.04, 0.6, 0.12, 0.35, 4.2),
        Archetype::Newcomer => (0.7, 0.07, 0.6, 0.05, 0.2, 3.2),
        Archetype::Competitor => (0.55, 0.03, 0.4, 0.04, 0.45, 4.8),
        Archetype::Joker => (0.85, 0.05, 0.8, 0.12, 0.15, 4.5),
        Archetype::Explorer => (0.8, 0.04, 0.5, 0.03, 0.3, 4.0),
        Archetype::Grump => (0.85, 0.06, 0.8, 0.01, 0.1, 4.6),
        Archetype::Quiet => (0.95, 0.03, 0.7, 0.0, 0.05, 4.5),
    };
    let read_min = rng.range_u32(800, 1400);
    let read_max = read_min + rng.range_u32(900, 1600);
    ChatStyle {
        lowercase: spread(rng, lowercase),
        typos: (typos + rng.range_f32(-0.01, 0.01)).clamp(0.02, 0.08),
        abbreviations: spread(rng, abbreviations),
        emoji: (emoji + rng.range_f32(-0.02, 0.03)).clamp(0.0, 0.15),
        punctuation: spread(rng, punctuation),
        typing_cps: (cps + rng.range_f32(-0.8, 0.8)).clamp(3.0, 6.0),
        read_delay_ms: (read_min, read_max.min(3000)),
    }
}

fn draw_schedule(rng: &mut Rng, archetype: Archetype) -> Vec<u8> {
    let shift = rng.range_u32(0, 2) as usize; // -1, 0 or +1 hour
    let gain = rng.range_u32(70, 130);
    let noisy = matches!(archetype, Archetype::Explorer);
    (0..HOURS_IN_WEEK)
        .map(|hour| {
            let from = (hour + HOURS_IN_WEEK + 1 - shift) % HOURS_IN_WEEK;
            let base = u32::from(archetype.schedule_weight(from / 24, from % 24));
            let mut w = base * gain / 100;
            if noisy {
                w = w * rng.range_u32(30, 200) / 100;
            } else {
                w = w * rng.range_u32(85, 115) / 100;
            }
            w.clamp(2, 100) as u8
        })
        .collect()
}

/// Draws `size` personas from `seed`. [`population`] is `generate(POPULATION_SEED,
/// POPULATION_SIZE)`; another seed is for tests and tools.
pub fn generate(seed: u64, size: usize) -> Vec<Persona> {
    let mut taken: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(size);
    let mut names = Rng::new(rng::mix(seed, &[0x4E41_4D45]));
    for id in 0..size as u32 {
        let mut rng = Rng::new(rng::mix(seed, &[u64::from(id)]));
        let (name, archetype) = match FIGUREHEADS.get(id as usize) {
            Some((name, archetype)) => (name.to_string(), *archetype),
            None => {
                let archetype = *rng
                    .weighted(&ARCHETYPE_WEIGHTS)
                    .unwrap_or(&Archetype::Chill);
                let name = loop {
                    let name = names::draw(&mut names);
                    let lower = name.to_ascii_lowercase();
                    if names::is_acceptable(&name)
                        && !taken.contains(&lower)
                        && !FIGUREHEADS
                            .iter()
                            .any(|(f, _)| f.eq_ignore_ascii_case(&name))
                    {
                        break name;
                    }
                };
                (name, archetype)
            }
        };
        taken.insert(name.to_ascii_lowercase());
        let traits = draw_traits(&mut rng, archetype);
        let skin = rng.range_u32(1, u32::from(BUILT_IN_SKIN_COUNT) - 1) as u8;
        let lang = if id >= 8 && rng.chance(0.1) {
            Lang::En
        } else {
            Lang::Fr
        };
        let chat = draw_chat(&mut rng, archetype);
        let schedule = draw_schedule(&mut rng, archetype);
        let ((low, high), (gain_low, gain_high)) = archetype.level_curve();
        let base_level = rng.range_u32(low, high);
        let level_gain = rng.range_u32(gain_low, gain_high);
        out.push(Persona {
            id,
            name,
            archetype,
            traits,
            skin,
            lang,
            chat,
            schedule,
            base_level,
            level_gain,
        });
    }
    out
}

/// The population of the habitants, drawn once.
pub fn population() -> &'static [Persona] {
    static POPULATION: OnceLock<Vec<Persona>> = OnceLock::new();
    POPULATION.get_or_init(|| generate(POPULATION_SEED, POPULATION_SIZE))
}

/// The persona of id `id`.
pub fn by_id(id: u32) -> Option<&'static Persona> {
    population().get(id as usize)
}

/// The persona named `name`, case aside.
pub fn by_name(name: &str) -> Option<&'static Persona> {
    population().iter().find(|p| p.is_named(name))
}

/// Whether `name` is the name of a habitant, case aside: the hub refuses it to a new account,
/// and a server knows a player of this name who has no account is one.
pub fn is_habitant_name(name: &str) -> bool {
    by_name(name).is_some()
}

/// A fingerprint of a population: every name, trait, style, schedule and level, as bits. Two
/// machines or two versions that draw the same population have the same fingerprint.
pub fn fingerprint(personas: &[Persona]) -> u64 {
    let mut parts: Vec<u64> = Vec::new();
    for p in personas {
        parts.push(u64::from(p.id));
        parts.push(rng::hash_str(&p.name));
        parts.push(rng::hash_str(p.archetype.id()));
        let t = p.traits;
        for f in [
            t.skill,
            t.aggression,
            t.talkativeness,
            t.patience,
            t.curiosity,
            t.tilt_proneness,
            p.chat.lowercase,
            p.chat.typos,
            p.chat.abbreviations,
            p.chat.emoji,
            p.chat.punctuation,
            p.chat.typing_cps,
        ] {
            parts.push(u64::from(f.to_bits()));
        }
        parts.push(u64::from(p.chat.read_delay_ms.0) << 32 | u64::from(p.chat.read_delay_ms.1));
        parts.push(u64::from(p.skin));
        parts.push(u64::from(p.lang == Lang::En));
        parts.push(rng::hash_str(&String::from_utf8_lossy(&p.schedule)));
        parts.push(u64::from(p.base_level) << 32 | u64::from(p.level_gain));
    }
    rng::mix(0, &parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fingerprint of the population: a change here renames or redraws habitants, whose
    /// names players know. Change it only on purpose, with a new [`POPULATION_SEED`] or tables.
    const POPULATION_FINGERPRINT: u64 = 0xda8a_8496_eef5_dfd0;

    #[test]
    fn the_population_does_not_change() {
        let fingerprint = fingerprint(population());
        assert_eq!(
            fingerprint, POPULATION_FINGERPRINT,
            "the population changed: {fingerprint:#x}"
        );
    }

    #[test]
    fn the_population_is_drawn_the_same_each_time() {
        assert_eq!(generate(POPULATION_SEED, 40), population()[..40].to_vec());
        assert_ne!(generate(1, 40), population()[..40].to_vec());
    }

    #[test]
    fn names_are_unique_acceptable_and_found_without_case() {
        let mut seen = HashSet::new();
        for p in population() {
            assert!(names::is_acceptable(&p.name), "{}", p.name);
            assert!(
                seen.insert(p.name.to_ascii_lowercase()),
                "twice: {}",
                p.name
            );
            assert_eq!(
                by_name(&p.name.to_ascii_uppercase()).map(|q| q.id),
                Some(p.id)
            );
            assert!(is_habitant_name(&p.name.to_ascii_lowercase()));
            assert_eq!(by_id(p.id).map(|q| q.name.as_str()), Some(p.name.as_str()));
        }
        assert!(!is_habitant_name("Bot Ada"));
        assert!(is_habitant_name("ZEYROX"));
        assert_eq!(population().len(), POPULATION_SIZE);
    }

    #[test]
    fn personas_are_in_their_ranges() {
        let mut english = 0;
        let mut kinds = HashSet::new();
        for p in population() {
            kinds.insert(p.archetype);
            assert!((1..BUILT_IN_SKIN_COUNT).contains(&p.skin), "{}", p.name);
            let b = p.archetype.base_traits();
            let t = p.traits;
            for (v, base) in [
                (t.skill, b.skill),
                (t.aggression, b.aggression),
                (t.talkativeness, b.talkativeness),
                (t.patience, b.patience),
                (t.curiosity, b.curiosity),
                (t.tilt_proneness, b.tilt_proneness),
            ] {
                assert!((0.0..=1.0).contains(&v));
                assert!((v - base).abs() <= TRAIT_SPREAD + 1e-6);
            }
            assert!((0.02..=0.08).contains(&p.chat.typos));
            assert!((3.0..=6.0).contains(&p.chat.typing_cps));
            assert!(p.chat.read_delay_ms.0 >= 800 && p.chat.read_delay_ms.1 <= 3000);
            assert_eq!(p.schedule.len(), HOURS_IN_WEEK);
            assert!(p.schedule.iter().all(|w| (2..=100).contains(w)));
            if p.lang == Lang::En {
                english += 1;
            }
        }
        assert_eq!(kinds.len(), 8);
        // About 10 % write in English.
        assert!((12..=40).contains(&english), "{english}");
    }

    #[test]
    fn levels_grow_and_a_newcomer_gets_better() {
        let week = clock::WEEK;
        for p in population() {
            let mut last = 0;
            for w in 0..60 {
                let level = p.level_at(clock::EPOCH + w * week);
                assert!(level >= last);
                last = level;
            }
            assert_eq!(p.level_at(0), p.base_level);
        }
        let newcomer = by_name("tonio13").unwrap();
        assert_eq!(newcomer.archetype, Archetype::Newcomer);
        let now = newcomer.skill_at(clock::EPOCH);
        let later = newcomer.skill_at(clock::EPOCH + 12 * week);
        assert!(later > now + 0.2, "{now} {later}");
        assert!(newcomer.level_at(clock::EPOCH + 10 * week) >= newcomer.base_level + 20);
    }
}
