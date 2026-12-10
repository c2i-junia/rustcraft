//! The habitants who live in Le Brasier (`docs/reference/architecture/habitants.md`): AI players of
//! the network, bots of the server with a persona of `rustcraft-habitants`, who come and go one at
//! a time as their sessions say (`presence`), stroll, take the pads, try the parkour of The Maze,
//! run La Voie du Vertige after its embers, look at the crystal or the statues of the Hall, go AFK,
//! follow a person, crouch in front of one, jump into the void for a laugh, and walk into a portal
//! to a game, coming back later (`common::habitants` draws their plans, checked against the map);
//! and who talk in the chat as people do, one at a time and late (`heard`).
//!
//! The hub's policy (`network::habitants_policy`) says how many: none while the admins turned
//! them off (those there leave one by one within seconds), the population's target times its
//! factor otherwise, never a persona another server runs or whose name an account took; the
//! lobby tells the hub the personas it runs (`network::report_habitants`) at each change, and
//! at the start.
//!
//! A habitant has no account: it is queued for no game, takes no ember that counts, is lent
//! nothing by the École and is shown no panel; the lobby keeps its embers apart, for what it
//! says. With nobody in the lobby they only stand, and the hub's probe, which counts the people
//! alone, lets the lobby sleep as before.

use std::collections::{BTreeMap, VecDeque};

use common::habitants::{
    self as plans, departure, isle_of, wanted, Activity, Answer, Asks, Listener, Look, Situation,
    Step, NEAR, SECOND,
};
use rustcraft_habitants::rng::{mix, Rng};
use rustcraft_habitants::{
    by_id, by_name, compose, is_afk, next_change, online_now, session_at, should_speak, Change,
    Context, Mood, MoodEvent, Persona, Trigger,
};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::{bots, network};

/// The seed of the lobby's habitants: who is online, and every draw of theirs.
const SEED: u64 = 0x4C4F_4242_5900_0001;
/// The ticks between two looks at who should be online (10 s): `online_now` is not for every
/// tick.
const PRESENCE_TICKS: u64 = 200;
/// The ticks of a minute: the mood moves, and the wish to leave is weighed.
const MINUTE_TICKS: u64 = 1200;
/// The seconds a habitant gone into a game stays there, the least and the most.
const GAME_SECS: (u32, u32) = (5 * 60, 15 * 60);
/// How long one that left before its session ended stays away, at the least, in seconds.
const GONE_SECS: u64 = 30 * 60;
/// The ticks the chat counts its recent lines over (a minute).
const CHAT_TICKS: u64 = 1200;
/// The ticks a walk may take per block of its way, over a start.
const WALK_TICKS: (f32, u64) = (25.0, 100);
/// The ticks a jump may take before it is given up.
const HOP_TICKS: u64 = 60;
/// The ticks a habitant may take to step on a pad and be launched.
const PAD_TICKS: u64 = 400;

/// The unix time of the server's clock.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Where a habitant is in the flight of a pad, as the lobby steers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flight {
    Air,
    Landed,
}

/// A habitant in the lobby.
#[derive(Serialize, Deserialize)]
struct Habitant {
    bot: PlayerId,
    mood: Mood,
    /// The unix time it came.
    since: u64,
    /// What it does, its steps, the step it is at and the tick that step started.
    activity: Activity,
    steps: Vec<Step>,
    step: usize,
    step_tick: u64,
    /// The tick of its next look about, while it stands looking around; or of its next crouch.
    beat: u64,
    sneaking: bool,
    /// Its lines to say, at their ticks.
    outbox: VecDeque<(u64, String)>,
    /// The tick it is taken away at, once it leaves.
    leaving: Option<u64>,
    /// The embers it took, a bit each.
    embers: u16,
    /// Whether it is away from its keyboard, and whether a line named it meanwhile.
    afk: bool,
    missed: bool,
    /// The person it last talked with.
    talked: Option<String>,
    /// The person it follows or crouches in front of.
    target: Option<PlayerId>,
    /// The tick it stood in the portal from.
    entered: Option<u64>,
    /// Whether it is in a pad's flight.
    flying: bool,
    /// The decisions it made: a seed for each.
    draws: u64,
}

impl Habitant {
    fn persona(&self, id: u32) -> Option<&'static Persona> {
        by_id(id)
    }

    fn seed(&mut self, id: u32, now: u64) -> u64 {
        self.draws += 1;
        mix(SEED, &[u64::from(id), now, self.draws])
    }

    fn current(&self) -> Option<Step> {
        self.steps.get(self.step).copied()
    }
}

/// The habitants of the lobby: those here, those gone into a game, those who left early.
#[derive(Default, Serialize, Deserialize)]
pub struct Habitants {
    /// By the id of their persona.
    here: BTreeMap<u32, Habitant>,
    /// Gone into a game, until the unix time they come back.
    away: BTreeMap<u32, u64>,
    /// Gone before their session ended, until the unix time they may come again.
    gone: BTreeMap<u32, u64>,
    /// The unix time of the last arrival or departure.
    last_change: u64,
    asks: Asks,
    /// The ticks of the lines of the last minute.
    chat: VecDeque<u64>,
    /// The personas last told to the hub (`network::report_habitants`); none before the first
    /// tick, which tells it the lobby runs none yet.
    #[serde(skip)]
    reported: Option<Vec<u32>>,
}

/// A person of the lobby, and its feet.
pub type Person = (PlayerId, [f32; 3]);

impl Habitants {
    /// Whether `player` is one of the lobby's habitants.
    pub fn owns(&self, player: PlayerId) -> bool {
        self.here.values().any(|h| h.bot == player)
    }

    fn id_of(&self, bot: PlayerId) -> Option<u32> {
        self.here
            .iter()
            .find(|(_, h)| h.bot == bot)
            .map(|(&id, _)| id)
    }

    /// Each tick: who comes and goes (every `PRESENCE_TICKS`), what each habitant does, what it
    /// says. `people` are the people of the lobby and their feet, `flight` tells where a bot is
    /// in a pad's flight. Returns the bots taken away.
    pub fn tick(
        &mut self,
        now: u64,
        people: &[Person],
        flight: impl Fn(PlayerId) -> Option<Flight>,
    ) -> Vec<PlayerId> {
        let mut removed = Vec::new();
        if now.is_multiple_of(PRESENCE_TICKS) {
            self.presence(now, people);
        }
        let minute = now.is_multiple_of(MINUTE_TICKS);
        let unix = unix_now();
        let ids: Vec<u32> = self.here.keys().copied().collect();
        for id in ids {
            let Some(mut h) = self.here.remove(&id) else {
                continue;
            };
            let Some(persona) = h.persona(id) else {
                bots::remove(h.bot);
                removed.push(h.bot);
                continue;
            };
            speak_due(&mut h, now);
            if h.leaving.is_some_and(|at| now >= at) && h.outbox.is_empty() {
                bots::remove(h.bot);
                removed.push(h.bot);
                continue;
            }
            if minute {
                self.minute(id, &mut h, persona, now, unix);
            }
            let flying = flight(h.bot);
            match drive(&mut h, id, persona, now, unix, people, flying) {
                Drive::On => {}
                Drive::ToGame => {
                    bots::remove(h.bot);
                    removed.push(h.bot);
                    let mut rng = Rng::new(h.seed(id, now));
                    let secs = rng.range_u32(GAME_SECS.0, GAME_SECS.1);
                    self.away.insert(id, unix + u64::from(secs));
                    continue;
                }
            }
            self.here.insert(id, h);
        }
        self.report();
        removed
    }

    /// Tells the hub the personas of the habitants in the lobby when they changed: one came,
    /// left, or walked into a portal; once at the start, none.
    fn report(&mut self) {
        let ids: Vec<u32> = self.here.keys().copied().collect();
        if self.reported.as_ref() != Some(&ids) {
            network::report_habitants(&ids);
            self.reported = Some(ids);
        }
    }

    /// Who comes and who goes now: the people's count and the hub's policy set how many
    /// habitants the lobby wants (`plans::wanted`), their sessions who, one change at a time.
    /// While the admins turned them off, every habitant leaves, one by one within seconds; one
    /// whose persona the hub excludes (another server runs it, or an account took its name)
    /// leaves so too.
    fn presence(&mut self, now: u64, people: &[Person]) {
        let unix = unix_now();
        // gone with the server's bots (a restart of the mod's state)
        self.here.retain(|_, h| bots::is_bot(h.bot));
        self.away.retain(|_, until| *until > unix);
        self.gone.retain(|_, until| *until > unix);
        let policy = network::habitants_policy();
        let sent_away: Vec<u32> = self
            .here
            .iter()
            .filter(|(id, h)| {
                h.leaving.is_none() && (!policy.enabled || policy.excluded.contains(id))
            })
            .map(|(&id, _)| id)
            .collect();
        if !sent_away.is_empty() {
            let seed = mix(SEED, &[now, 0x5345_4E54]);
            for (rank, id) in sent_away.into_iter().enumerate() {
                self.leave(id, now, now + departure(rank, mix(seed, &[rank as u64])));
            }
        }
        // those in a game come back no more
        self.away
            .retain(|id, _| policy.enabled && !policy.excluded.contains(id));
        if !policy.enabled {
            return;
        }
        let mut excluded: Vec<u32> = people
            .iter()
            .filter_map(|&(player, _)| players::name(player))
            .filter_map(|name| by_name(&name).map(|p| p.id))
            .collect();
        excluded.extend(self.gone.keys());
        excluded.extend(&policy.excluded);
        let wanted = wanted(people.len(), policy.enabled, policy.population_factor);
        let target = online_now(unix, &excluded, wanted, SEED);
        let current: Vec<u32> = self
            .here
            .iter()
            .filter(|(_, h)| h.leaving.is_none())
            .map(|(&id, _)| id)
            .chain(self.away.keys().copied())
            .collect();
        match next_change(&current, &target, self.last_change, unix, SEED) {
            Some(Change::Join(id)) => {
                self.last_change = unix;
                self.join(id, now, unix);
            }
            Some(Change::Leave(id)) => {
                self.last_change = unix;
                if self.away.remove(&id).is_none() {
                    self.leave(id, now, now);
                }
            }
            None => {}
        }
    }

    /// The persona `id` comes: a habitant on the spawn, as a person who joined.
    fn join(&mut self, id: u32, now: u64, unix: u64) {
        let Some(persona) = by_id(id) else {
            return;
        };
        let look = bots::HabitantLook {
            skin: u32::from(persona.skin),
            level: persona.level_at(unix),
            title: None,
        };
        let bot = match bots::spawn_habitant(&persona.name, vec3(common::SPAWN), &look, false) {
            Ok(bot) => bot,
            Err(why) => {
                log::warn(&format!("habitant {} could not come: {why}", persona.name));
                self.gone.insert(id, unix + GONE_SECS);
                return;
            }
        };
        // `player_joined` is not called for a bot: what it does for a person
        players::clear_inventory(bot);
        players::set_game_mode(bot, GameMode::Adventure);
        players::set_spawn(bot, Some(vec3(common::SPAWN)));
        players::teleport_facing(bot, vec3(common::SPAWN), common::SPAWN_YAW, 0.0);
        players::set_health(bot, 20);
        players::set_hunger(bot, 20);
        let mood = Mood::new(persona, unix);
        let mut h = Habitant {
            bot,
            mood,
            since: unix,
            activity: Activity::Idle,
            // the time to look about on arrival
            steps: vec![Step::Stand {
                ticks: 3 * SECOND + (id % 5) * SECOND,
                look: Look::Around,
            }],
            step: 0,
            step_tick: now,
            beat: now,
            sneaking: false,
            outbox: VecDeque::new(),
            leaving: None,
            embers: 0,
            afk: false,
            missed: false,
            talked: None,
            target: None,
            entered: None,
            flying: false,
            draws: 0,
        };
        restyle(&h, persona, unix);
        start(&mut h, now);
        let recent = self.recent(now);
        // the time a client takes to load the world, then maybe a hello
        maybe_say(
            &mut h,
            id,
            persona,
            Trigger::Join,
            None,
            recent,
            now + 3 * 20,
        );
        self.here.insert(id, h);
    }

    /// The habitant `id` leaves from the tick `from`: maybe a goodbye, then the chat says it
    /// left.
    fn leave(&mut self, id: u32, now: u64, from: u64) {
        let recent = self.recent(now);
        let Some(h) = self.here.get_mut(&id) else {
            return;
        };
        if h.leaving.is_some() {
            return;
        }
        let Some(persona) = by_id(id) else {
            return;
        };
        if !h.afk {
            maybe_say(h, id, persona, Trigger::Leave, None, recent, from);
        }
        let mut rng = Rng::new(h.seed(id, now));
        let last = h.outbox.back().map_or(from, |&(at, _)| at.max(from));
        h.leaving = Some(last + u64::from(rng.range_u32(SECOND, 3 * SECOND)));
    }

    /// A minute of `h`'s session went by: its mood, its hand, and maybe it has had enough.
    fn minute(&mut self, id: u32, h: &mut Habitant, persona: &Persona, now: u64, unix: u64) {
        h.mood.on(MoodEvent::MinutePassed);
        if matches!(h.activity, Activity::Idle | Activity::Afk) {
            h.mood.on(MoodEvent::Idle);
        }
        restyle(h, persona, unix);
        let minutes = (unix.saturating_sub(h.since) / 60) as u32;
        let roll = Rng::new(h.seed(id, now)).f32();
        if h.leaving.is_none() && h.mood.wants_to_leave(persona, minutes, roll) {
            let until = session_at(id, unix, SEED).map_or(unix, |s| s.end);
            self.gone.insert(id, until.max(unix + GONE_SECS));
            if !h.afk {
                maybe_say(h, id, persona, Trigger::Leave, None, self.recent(now), now);
            }
            let last = h.outbox.back().map_or(now, |&(at, _)| at);
            h.leaving = Some(last + 2 * u64::from(SECOND));
        }
    }

    /// The lines of the chat of the last minute.
    fn recent(&self, now: u64) -> u32 {
        self.chat
            .iter()
            .filter(|&&at| now < at + CHAT_TICKS)
            .count() as u32
    }

    /// `author` said `text` in the chat: maybe one habitant answers, a while later.
    pub fn heard(&mut self, author: PlayerId, text: &str, now: u64) {
        while self.chat.front().is_some_and(|&at| now >= at + CHAT_TICKS) {
            self.chat.pop_front();
        }
        let recent = self.chat.len() as u32;
        self.chat.push_back(now);
        if self.owns(author) {
            return;
        }
        let Some(name) = players::name(author) else {
            return;
        };
        let ids: Vec<u32> = self
            .here
            .iter()
            .filter(|(_, h)| h.leaving.is_none())
            .map(|(&id, _)| id)
            .collect();
        let personas: Vec<&'static Persona> = ids.iter().filter_map(|&id| by_id(id)).collect();
        if personas.len() != ids.len() {
            return;
        }
        let listeners: Vec<Listener> = ids
            .iter()
            .zip(&personas)
            .map(|(id, persona)| {
                let h = &self.here[id];
                Listener {
                    persona,
                    mood: &h.mood,
                    afk: h.afk,
                    talked: h.talked.as_deref() == Some(name.as_str()),
                }
            })
            .collect();
        let seed = mix(SEED, &[now, rustcraft_habitants::rng::hash_str(text)]);
        let answer = plans::answer(text, &name, &listeners, &mut self.asks, recent, now, seed);
        match answer {
            Answer::Silence => {}
            Answer::Missed(index) => {
                if let Some(h) = self.here.get_mut(&ids[index]) {
                    h.missed = true;
                }
            }
            Answer::Speak(index, trigger) => {
                let (id, persona) = (ids[index], personas[index]);
                let Some(h) = self.here.get_mut(&id) else {
                    return;
                };
                match trigger {
                    Trigger::Greeted => h.mood.on(MoodEvent::Greeted),
                    Trigger::Mocked => h.mood.on(MoodEvent::Mocked),
                    Trigger::GgReceived => h.mood.on(MoodEvent::Praised),
                    _ => {}
                }
                h.talked = Some(name.clone());
                say(h, id, persona, trigger, Some(&name), None, now);
            }
        }
    }

    /// The bot `bot` fell off the islands, and the lobby put it back.
    pub fn fell(&mut self, bot: PlayerId, now: u64) {
        let recent = self.recent(now);
        let Some(id) = self.id_of(bot) else {
            return;
        };
        let (Some(h), Some(persona)) = (self.here.get_mut(&id), by_id(id)) else {
            return;
        };
        if matches!(h.activity, Activity::Maze | Activity::Embers) {
            h.mood.on(MoodEvent::DiedStupidly);
        }
        if !h.afk {
            maybe_say(h, id, persona, Trigger::StupidDeath, None, recent, now);
        }
        h.flying = false;
        h.steps = vec![Step::Stand {
            ticks: 2 * SECOND,
            look: Look::Around,
        }];
        h.step = 0;
        start(h, now);
    }

    /// The bot `bot` stepped into the portal of the islet of slot `slot`.
    pub fn entered(&mut self, bot: PlayerId, slot: usize, now: u64) {
        let Some(id) = self.id_of(bot) else {
            return;
        };
        if let Some(h) = self.here.get_mut(&id) {
            if h.current() == Some(Step::Enter { slot }) && h.entered.is_none() {
                h.entered = Some(now);
            }
        }
    }

    /// The bot `bot` came on the ember `number`, its feet at `feet`.
    pub fn ember(&mut self, bot: PlayerId, number: usize, feet: [f32; 3], now: u64) {
        let recent = self.recent(now);
        let Some(id) = self.id_of(bot) else {
            return;
        };
        let (Some(h), Some(persona)) = (self.here.get_mut(&id), by_id(id)) else {
            return;
        };
        if h.embers & (1 << number) != 0 {
            return;
        }
        h.embers |= 1 << number;
        // as for a person: the others hear it take it
        client::play_sound("player/orb2", vec3(feet), 0.8);
        let left = common::EMBERS as u32 - h.embers.count_ones();
        if left > 0 && !left.is_multiple_of(3) && h.embers.count_ones() != 1 {
            return;
        }
        maybe_say(h, id, persona, Trigger::FoundEmber, Some(left), recent, now);
    }
}

/// Says the lines of `h` that are due.
fn speak_due(h: &mut Habitant, now: u64) {
    while h.outbox.front().is_some_and(|&(at, _)| now >= at) {
        if let Some((_, line)) = h.outbox.pop_front() {
            bots::say(h.bot, &line);
        }
    }
}

/// `h` speaks on `trigger` if its persona and mood say so.
fn maybe_say(
    h: &mut Habitant,
    id: u32,
    persona: &Persona,
    trigger: Trigger,
    count: Option<u32>,
    recent: u32,
    now: u64,
) {
    let roll = Rng::new(h.seed(id, now)).f32();
    if should_speak(persona, &h.mood, trigger, recent, roll) {
        say(h, id, persona, trigger, None, count, now);
    }
}

/// `h` says what it says on `trigger`, its lines queued after the time to read and type them.
fn say(
    h: &mut Habitant,
    id: u32,
    persona: &Persona,
    trigger: Trigger,
    name: Option<&str>,
    count: Option<u32>,
    now: u64,
) {
    let seed = h.seed(id, now);
    let context = Context { name, count };
    let mut at = h.outbox.back().map_or(now, |&(at, _)| at.max(now));
    let lines = compose(persona, &h.mood, trigger, &context, seed);
    if lines.is_empty() {
        return;
    }
    for line in lines {
        at += u64::from(line.delay_ms / 50).max(1);
        h.outbox.push_back((at, line.text));
    }
    h.mood.on(MoodEvent::Spoke);
}

/// The hand of `h`: its persona's skill now, as its mood lets it show; still while AFK.
fn restyle(h: &Habitant, persona: &Persona, unix: u64) {
    let skill = (persona.skill_at(unix) * h.mood.skill_factor()).clamp(0.0, 1.0);
    let mut style = bots::style_of_skill(skill);
    if h.afk {
        style.fidget = 0.0;
    }
    bots::set_style(h.bot, style);
}

/// What `drive` asks of the lobby.
enum Drive {
    On,
    /// The habitant stood its time in a portal: it goes to the game.
    ToGame,
}

/// The orders of a step that has none to send each tick, or none at the start.
fn orders_of(step: Step) -> bots::Orders {
    let standing = bots::standing();
    match step {
        Step::Walk { to, sprint } => bots::Orders {
            goal: Some(vec3(to)),
            sprint,
            ..standing
        },
        Step::Hop { to, sprint } => bots::Orders {
            goal: Some(vec3(to)),
            direct: true,
            sprint,
            ..standing
        },
        Step::Stand {
            look: Look::At(at), ..
        } => bots::Orders {
            look_at: Some(vec3(at)),
            ..standing
        },
        _ => standing,
    }
}

/// Starts the step `h` is at.
fn start(h: &mut Habitant, now: u64) {
    h.step_tick = now;
    h.entered = None;
    h.beat = now;
    h.sneaking = false;
    let Some(step) = h.current() else {
        return;
    };
    h.afk = matches!(step, Step::Afk { .. });
    bots::order(h.bot, orders_of(step));
}

/// The next step of `h`, or a new plan when it ran out.
fn next(h: &mut Habitant, now: u64) {
    h.step += 1;
    start(h, now);
}

/// Gives up the plan of `h`: it chooses again at once.
fn abandon(h: &mut Habitant) {
    h.steps.clear();
    h.step = 0;
    h.target = None;
}

/// The person nearest `feet` on its island, within `NEAR`.
fn nearest(people: &[Person], feet: [f32; 3]) -> Option<Person> {
    let isle = isle_of(feet);
    people
        .iter()
        .filter(|&&(_, at)| isle_of(at) == isle && flat(at, feet) < NEAR)
        .min_by(|a, b| flat(a.1, feet).total_cmp(&flat(b.1, feet)))
        .copied()
}

/// One tick of `h`: carries its step out, chooses what to do next when its plan is done.
fn drive(
    h: &mut Habitant,
    id: u32,
    persona: &Persona,
    now: u64,
    unix: u64,
    people: &[Person],
    flight: Option<Flight>,
) -> Drive {
    let Some(at) = players::position(h.bot) else {
        return Drive::On;
    };
    let feet = [at.x, at.y - 0.9, at.z];
    // in a pad's flight: hands off until it lands
    match flight {
        Some(Flight::Air) => {
            if !h.flying {
                h.flying = true;
                bots::order(h.bot, bots::standing());
                if !matches!(h.current(), Some(Step::Pad { .. })) {
                    abandon(h);
                }
            }
            return Drive::On;
        }
        Some(Flight::Landed) | None if h.flying => {
            h.flying = false;
            if matches!(h.current(), Some(Step::Pad { .. })) {
                next(h, now);
            }
        }
        _ => {}
    }
    // away from the keyboard as its session says
    let away = is_afk(id, unix, SEED);
    if away && !matches!(h.current(), Some(Step::Afk { .. })) {
        h.steps = vec![Step::Afk { ticks: 60 * SECOND }];
        h.step = 0;
        start(h, now);
        restyle(h, persona, unix);
    }
    let Some(step) = h.current() else {
        choose(h, id, persona, now, unix, people, feet);
        return Drive::On;
    };
    let elapsed = now.saturating_sub(h.step_tick);
    match step {
        Step::Walk { to, .. } => {
            let distance = flat(feet, to);
            let status = bots::status(h.bot);
            let near = distance < 0.8 && (feet[1] - to[1]).abs() < 1.6;
            let there = status.is_some_and(|s| s.arrived) && distance < 2.5;
            if near || there {
                next(h, now);
            } else if elapsed > WALK_TICKS.1 + (WALK_TICKS.0 * distance) as u64 + 200 {
                abandon(h);
            }
        }
        Step::Hop { to, .. } => {
            if flat(feet, to) < 0.5 && (feet[1] - to[1]).abs() < 0.6 {
                next(h, now);
            } else if feet[1] < to[1] - 2.5 || elapsed > HOP_TICKS {
                // missed it: it fell, or stands short
                if matches!(h.activity, Activity::Maze | Activity::Embers) && !h.afk {
                    h.mood.on(MoodEvent::DiedStupidly);
                }
                abandon(h);
            }
        }
        Step::Stand { ticks, look } => {
            if elapsed >= u64::from(ticks) {
                next(h, now);
            } else if look == Look::Around && now >= h.beat {
                let mut rng = Rng::new(h.seed(id, now));
                h.beat = now + u64::from(rng.range_u32(2 * SECOND, 7 * SECOND));
                let yaw = rng.range_f32(0.0, 360.0);
                let pitch = rng.range_f32(-15.0, 20.0);
                bots::order(
                    h.bot,
                    bots::Orders {
                        facing: Some((yaw, pitch)),
                        ..bots::standing()
                    },
                );
            }
        }
        Step::Afk { ticks } => {
            if elapsed >= u64::from(ticks) && !away {
                h.afk = false;
                restyle(h, persona, unix);
                if std::mem::take(&mut h.missed) {
                    maybe_say(h, id, persona, Trigger::BackFromAfk, None, 0, now);
                }
                next(h, now);
            }
        }
        Step::Pad { pad } => {
            let Some(found) = common::pads().get(pad) else {
                abandon(h);
                return Drive::On;
            };
            if elapsed > PAD_TICKS {
                abandon(h);
            } else if elapsed.is_multiple_of(20) {
                // walking onto it: the lobby launches it as a person
                bots::order(
                    h.bot,
                    bots::Orders {
                        goal: Some(vec3(found.start_feet())),
                        ..bots::standing()
                    },
                );
            }
        }
        Step::Enter { slot } => match h.entered {
            Some(since) => {
                // the time the hub takes to find a place
                let wait = u64::from(SECOND) * (1 + mix(SEED, &[since, u64::from(id)]) % 6);
                if now >= since + wait {
                    return Drive::ToGame;
                }
            }
            None if elapsed > 10 * u64::from(SECOND) => abandon(h),
            None => {
                if elapsed.is_multiple_of(20) {
                    let to = common::ISLETS[slot].sill();
                    let goal = [to[0] as f32 + 0.5, (to[1] + 1) as f32, to[2] as f32 + 0.5];
                    bots::order(
                        h.bot,
                        bots::Orders {
                            goal: Some(vec3(goal)),
                            direct: true,
                            ..bots::standing()
                        },
                    );
                }
            }
        },
        Step::Follow { ticks } | Step::Crouch { ticks } => {
            let crouch = matches!(step, Step::Crouch { .. });
            let target = h
                .target
                .and_then(|t| people.iter().find(|p| p.0 == t).copied())
                .filter(|&(_, at)| isle_of(at) == isle_of(feet) && flat(at, feet) < NEAR * 1.5);
            let Some((_, there)) = target else {
                abandon(h);
                return Drive::On;
            };
            if elapsed >= u64::from(ticks) {
                bots::order(h.bot, bots::standing());
                next(h, now);
                return Drive::On;
            }
            if now < h.beat {
                return Drive::On;
            }
            let eyes = [there[0], there[1] + 1.6, there[2]];
            let distance = flat(feet, there);
            let mut rng = Rng::new(h.seed(id, now));
            let orders = if crouch && distance < 2.6 {
                h.sneaking = !h.sneaking;
                h.beat = now + u64::from(rng.range_u32(3, 6));
                bots::Orders {
                    look_at: Some(vec3(eyes)),
                    sneak: h.sneaking,
                    ..bots::standing()
                }
            } else {
                h.beat = now + 10;
                let keep = if crouch { 1.8 } else { 3.0 };
                let goal = if distance > keep {
                    let t = (distance - keep) / distance;
                    Some(vec3([
                        feet[0] + (there[0] - feet[0]) * t,
                        there[1],
                        feet[2] + (there[2] - feet[2]) * t,
                    ]))
                } else {
                    None
                };
                bots::Orders {
                    goal,
                    sprint: distance > 8.0,
                    look_at: goal.is_none().then_some(vec3(eyes)),
                    ..bots::standing()
                }
            };
            bots::order(h.bot, orders);
        }
    }
    Drive::On
}

/// `h` chooses what it does next, from where it stands, and starts its plan.
fn choose(
    h: &mut Habitant,
    id: u32,
    persona: &Persona,
    now: u64,
    unix: u64,
    people: &[Person],
    feet: [f32; 3],
) {
    let near = nearest(people, feet);
    let at = Situation {
        isle: isle_of(feet),
        humans: people.len(),
        human_near: near.is_some(),
        embers_done: h.embers.count_ones() as usize == common::EMBERS,
    };
    let seed = h.seed(id, now);
    let activity = plans::choose(persona, &h.mood, &at, seed);
    let mut steps = plans::plan(activity, persona, feet, seed ^ 0x5EED);
    if steps.is_empty() {
        steps.push(Step::Stand {
            ticks: 2 * SECOND + (seed % 80) as u32,
            look: Look::Around,
        });
    }
    h.activity = activity;
    h.steps = steps;
    h.step = 0;
    h.target = near.map(|(person, _)| person);
    start(h, now);
    if h.afk {
        restyle(h, persona, unix);
    }
}
