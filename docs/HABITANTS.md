# The habitants

A habitant is an AI player of the official network: a bot of the server (`server/src/bots.rs`)
given a persona, a presence, a mood and a voice, so that it fills the games and the lobby when
few people are online and is told apart from a person no more than an average player is. It
plays through the same inputs, physics and rules as a person; what this page covers is the rest:
who it is, when it is online, how it feels, what it says.

The crate `crates/habitants/` (`rustcraft-habitants`) holds the data and the decisions of that
rest. It calls nothing of the game: the kit of the mini-games, the lobby's mod (both built for
`wasm32-wasip2`) and the hub (native) ask it who a habitant is and what it would do or say, and
act on the answer (the kit already does: "In the mini-games" below). It depends on `serde` only, and is a workspace of its own, outside the root
one, as `crates/minigame-kit`.

## The layers

| Layer | What it decides | Where |
|---|---|---|
| Identity | Name, archetype, traits, skin, language, chat style, schedule, level | `persona`, `names` |
| Presence | How many habitants a server wants, who is online, for how long, AFK, arrivals and departures one at a time | `presence` |
| Mood | Confidence, tilt, fatigue, boredom, the wish to talk; how they change the play | `mood` |
| Level | The skill a habitant plays at against the people of its game, corrected between rounds | `mood` |
| Speech | When to speak, what, typed how, in how long; what a person's line is; the output filter | `speech` |
| Intention, tactics | What to do now in a game | the kit and the packs (`bot_ai`, `bots.rs`) |
| Motor | Reaction times, aim, misses, idle gestures | the server (`server/src/bots.rs`) |

Each layer talks only to its neighbour: the tactics of a game ask "strike this player", the motor
layer makes the hand late and a little off, and this crate tells both how good, how careful and
how tired the habitant is.

## Identity: the personas

`population()` is a fixed list of 240 personas (`POPULATION_SIZE`), drawn from `POPULATION_SEED`
by a small generator of our own (SplitMix64, `rng`), with no float function but `+ - * /` in what
is drawn: the same personas on every machine, every target and every version while the seed and
the tables of names stay. A persona is persisted by its `id` or its `name` alone; nothing is
stored. A test pins the fingerprint of the population (`persona::fingerprint`): a change that
renames or redraws habitants, whose names players know, fails it and has to be made on purpose.

A persona has:

- an **id** (its index) and a **name** in the format of the hub's accounts, `[A-Za-z0-9_]{3,20}`,
  at most 16 characters (the server cuts a bot's name there), unique without case, in the style
  of the French players of 12 to 25 ("Zeyrox", "tonio13", "lea_mp4", "kevlar_92", "Mathou",
  "sxmuel"): no "bot", no vulgar word, no famous name (`names::NAME_BANNED`). The first eight are
  those of the proposal, one of each archetype. `by_name` and `is_habitant_name` ignore case;
- an **archetype**, one of eight, each with its base traits, its tics (`Archetype::tics`, in
  words) and its habits (`Archetype::habits`, as numbers: sprinting, jumping while walking,
  crouching before a player, AFK pauses, following players, hunting the embers, staying at its
  spot, jumping into the void, losses before leaving, replaying at once, "gg" only after a win,
  coming late, rage quits);

  | Archetype | Skill | Aggression | Talk | Patience | Curiosity | Tilt | Online |
  |---|---|---|---|---|---|---|---|
  | Tryhard | 0.85 | 0.80 | 0.15 | 0.30 | 0.20 | 0.70 | evenings 20:00–01:00 |
  | Chill | 0.45 | 0.20 | 0.70 | 0.85 | 0.65 | 0.15 | afternoons, weekends |
  | Newcomer | 0.20 | 0.35 | 0.60 | 0.55 | 0.80 | 0.30 | Wednesday afternoons, after school |
  | Competitor | 0.70 | 0.55 | 0.55 | 0.65 | 0.40 | 0.35 | weekday evenings |
  | Joker | 0.50 | 0.40 | 0.75 | 0.60 | 0.70 | 0.20 | late evenings |
  | Explorer | 0.55 | 0.25 | 0.30 | 0.80 | 0.95 | 0.20 | every day, irregular |
  | Grump | 0.60 | 0.70 | 0.50 | 0.25 | 0.30 | 0.90 | evenings |
  | Quiet | 0.65 | 0.50 | 0.05 | 0.75 | 0.45 | 0.25 | nights |

- its **traits** (`Traits`: skill, aggression, talkativeness, patience, curiosity, tilt
  proneness, each 0–1), drawn within 0.15 either way of its archetype's;
- a **skin**, an index into the game's built-in skins (`BUILT_IN_SKIN_COUNT`, as
  `shared::players::skin::BUILT_IN_SKINS`), never 0, the "Wanderer" of a player who chose none;
- a **language**, French for about nine in ten, English for the others;
- a **chat style** (`ChatStyle`): how often it writes all in lowercase, makes typos (2–8 % of
  the words), abbreviates, ends with an emoticon, keeps the punctuation; how fast it types (3–6
  characters a second) and how long it reads before answering (0.8–3 s);
- a **schedule**: its weight of being online at each of the 168 hours of the week, in Paris time
  (`clock`, summer time included);
- a **level** shown on its name plate (`Persona::level_at`), which grows week after week from
  `clock::EPOCH`, faster for a newcomer, never back; and a **skill** that grows with it
  (`Persona::skill_at`): a newcomer gets clearly better over its first months.

`cargo run --manifest-path crates/habitants/Cargo.toml --example population` prints them all.

## Presence

- `population_target(people)` is how many habitants a server wants with `people` connected: 7 for
  one person, 3 for 15, none from 25, one less at a time in between, and 6 with nobody, so that
  the first to come finds a lobby that lives.
- Each persona has its **sessions** (`presence::sessions_of_day`, `session_at`), drawn day after
  day from its schedule: 20 to 120 minutes, 20 to 90 minutes apart, some with an AFK pause of its
  habit's length (`is_afk`). The days of the sessions start at 04:00 UTC, the quietest hour. They
  are a pure function of the persona, the day and a seed: the same faces come back at the same
  hours, and two calls a minute apart agree.
- `online_now(time, excluded, n, seed)` is who should be online: at most `n` of those whose
  session holds `time`, none of `excluded` (online on another server, or whose name an account
  took), in an order that holds while their sessions last.
- `next_change(current, target, last_change, now, seed)` is the next arrival or departure toward
  that target: one at a time, 45 to 150 s apart, a habitant whose session ended first. The caller
  lets a habitant in a game finish it before it leaves, and lets the mood end a session early
  (`Mood::wants_to_leave`).

## Mood and level

`Mood::new(persona, time)` starts a session: rested, less so late at night, as sure of itself as
it is good. `Mood::on(event)` moves it: a death, a silly death, a kill, a win, a loss, a mockery,
a greeting, a "gg", a round starting, a minute passing (tiredness grows, tilt and the wish to
talk come back to rest), a minute with nothing to do (boredom), having spoken. The tilt grows
with the persona's tilt proneness. It changes how the habitant plays and talks:

- `skill_factor()`, 0.6–1.1: the share of its skill it shows; sure of itself it plays better,
  tilted or tired worse;
- `caution()`, 0–1: how careful it plays (fleeing at low health, keeping off the edges); tilt
  makes it rash;
- `chat_factor()`, 0–2: how much more or less it talks than its traits say;
- `leave_chance()` and `wants_to_leave()`: the chance it leaves in the coming minute, from
  tiredness, boredom, tilt against patience, and its losses in a row (a tryhard leaves after
  two).

The **level** of a habitant is set against the people of its game, between rounds, never during
one: an opponent who suddenly weakens is noticed. `target_skill(median, p90, own, rank)` takes
the median and the 90th percentile of the people's skill (on the 0–1 scale of the personas), the
habitant's own skill and its rank among the habitants of the game. With the duel model
`human_win_chance` (a logistic of the gap over 0.15), the median person wins about 55 % of the
duels against the habitants of the game; the first habitant is better than everyone, the second
clearly worse, the others in between; the persona's own skill pulls a quarter of the way; none is
above the 90th percentile, so that the top of the rankings stays human. `SkillTuner` corrects the
level after each round from the duels the people won and lost, by at most 0.05 a round and 0.2 in
all.

## Speech

Something happens to a habitant, a `Trigger`: it comes or leaves, a round starts, it wins, loses,
dies (a silly death apart), kills, someone says "gg", greets it, asks a question, asks whether it
is a bot or insists on knowing, mocks it, it sees a rival again, finds an ember, comes back from
being AFK, someone writes its name.

1. `should_speak(persona, mood, trigger, recent_lines, roll)` says whether it speaks: the
   trigger's own chance, times its talkativeness (most people speak little, the quiet ones almost
   never), its mood, and less in a busy room (`recent_lines`: the lines of the last minute).
   Ignoring a question is very human.
2. `compose(persona, mood, trigger, context, seed)` gives what it says, as `Line { text,
   delay_ms }`, each line `delay_ms` after the one before (the first after the trigger): a line
   of its archetype's bank in its language (`speech::lines`, over 500 in French), `{name}` and
   `{n}` filled from the `Context` (a name half the time shortened as people do, "lou_tchoupi" →
   "lou"), cut into two short lines where the bank has `|`, typed in its style (abbreviations,
   capitals, apostrophes, accents, emoticons), maybe with a typo of a neighbouring key of an
   AZERTY keyboard, corrected one time in three by a line "*word", each after the time to read
   (the first) and to type it.
3. `classify(text, name)` tells what a person's line is to the habitant named `name`: a greeting,
   a "gg", a question, "are you a bot?", a serious insistence, a mockery, its name. A line that
   names nobody concerns the habitant the author just played against, or any who would answer.
   A second "are you a bot?" to the same habitant within a few minutes is an insistence too: the
   caller turns it into `InsistedIfBot`.

`cargo run --manifest-path crates/habitants/Cargo.toml --example chat [seed]` prints what the eight
first habitants would say on each trigger.

## In the lobby

Le Brasier, the lobby of the network (`data/network/lobby/mod`), is where the habitants live
between games; `docs/MINIGAMES.md` (The hub: Le Brasier) tells how. Its map crate draws their
plans (`common::habitants`: `choose` weighs the activities, `plan` lays their steps over the map,
`answer` picks who answers a line), its gameplay carries them out with the server's bots
(`gameplay/src/habitants.rs`):

| Crate item | How the lobby uses it |
|---|---|
| `population_target`, `online_now`, `next_change` | every 10 s, with the people connected and the hub's policy (`common::habitants::wanted`: none while off, the target times the factor), the names of those present and the personas the hub excludes left out, at most 8 habitants |
| `Persona::skin`, `level_at`, `skill_at`; `Mood::skill_factor` | the look given to `bots::spawn_habitant`; the skill of `bots::style_of_skill`, set again each minute |
| `Habits`, `Traits`, `Mood` | the weights of the activities: `seeks_embers` (La Voie du Vertige), `crouch_spam`, `follows_players`, `jumps_into_void`, `afk_chance` and `afk_minutes`, `stays_in_place` (strolling), curiosity (pads, crystal), skill (the parkour), boredom (pads, a portal), fatigue (standing) |
| `is_afk` | the habitant stands still, no gesture, and reads nothing |
| `Mood::on`, `wants_to_leave` | a minute, idle or not, a greeting, a mockery, a "gg", a silly fall; leaving before its session ends, not back for 30 minutes at least |
| `classify`, `should_speak`, `compose` | the answers, one habitant a line at most; `Join`, `Leave`, `FoundEmber`, `StupidDeath`, `BackFromAfk`; a second `AskedIfBot` to the same habitant within 5 minutes becomes `InsistedIfBot` |

## The guardrails

- **Honesty.** On "are you a bot?" a habitant dodges or jokes ("mdr", "?", "c toi le bot", "bip
  boup"); it never says it is human, and never denies being a bot. On a serious insistence
  ("sérieux t'es une IA ?") it always answers, plainly: "oui, je suis un joueur IA du serveur".
  The tests check every line of the banks against a list of claims (`speech::safety::
  HUMAN_CLAIMS`) and of denials.
- **The output filter**, `safe(text)`, holds every line, those of the banks as those a language
  model will write: one line of at most 60 characters, no control character or markup, no link,
  no number of more than 4 digits (nor more than 8 digits in all), no insult, slur or swearing,
  no personal question (age, town, school, real name), nothing that moves the talk out of the
  game (networks, private messages, friend requests, money), no claim to be human. `compose`
  sends only what passes it.
- **No relation.** A habitant never writes in private, never asks or accepts a friend, never asks
  anything personal. Grumbling, yes; insulting or targeting someone, no.
- **No reward.** A habitant has no account: no shards, statistics, records or place in the Hall
  of Records. People's rewards do not change.
- **Names.** The hub refuses a habitant's name to a new account (`is_habitant_name`), and a server
  knows a player of such a name without an account is a habitant. An account made before keeps
  its name: the hub excludes that persona from every server.

## Disclosure

The network says once, in general words, that AI players may fill its games, and never which
players are: no prefix, no mark on a name plate, no banner in a game. The words, "when few people
are online, players controlled by AI may fill the games; they earn no reward and appear in no
ranking", stand:

- in the game, in the Codex's guide Multiplayer, section The official server (`data/codex/
  guides/multiplayer.en.md` and `.fr.md`, the paragraph "AI players" / "Les joueurs IA");
- on the website, in the footer of the home page (`web/site/src/routes/+page.svelte`), seen
  whether the status of the official server loads or not.

A change of these words is made in all three places. A habitant asked seriously says what it is
(The guardrails, Honesty).

## The hub

The hub (`hub/src/habitants.rs`, `hub/README.md`, "Habitants") keeps the habitants apart from the
accounts and from its figures, and coordinates the servers:

- **Names.** A sign-up with a habitant's name is refused as one with a name taken.
- **Friends.** A friend request to a habitant is answered and kept as one to a player that never
  answers: shown among those sent (with an account id drawn for the habitant), cancelled as any,
  never accepted. No friendship ever comes of it, and the habitant never learns of it.
- **Policy.** A server tells the hub the personas it runs (`network::report_habitants(ids)` of the
  mods, at each change; the host repeats it every 30 s) and reads its policy
  (`network::habitants_policy()`, at once, never waiting):

  ```rust
  let policy = network::habitants_policy(); // HabitantPolicy { enabled, population_factor, excluded }
  let wanted = if policy.enabled {
      (population_target(humans) as f32 * policy.population_factor).round() as usize
  } else {
      0
  };
  let target = online_now(now, &policy.excluded, wanted, POPULATION_SEED);
  // bring them in or out one at a time with next_change, then:
  network::report_habitants(&running_ids);
  ```

  `excluded` holds the personas another server runs (a habitant is in one place at a time) and
  those whose name an account has. Off the network, the default: enabled, 1, none excluded. On
  it, until the hub first answered (and while it cannot be reached before), the default of the
  server: on for the `server` binary and the bench (`ServerOptions::habitants`), off for a
  server of the tests (`NetworkHandle::set_habitants_default`), which so runs none unless it asks
  for them or its hub's answer allows them; once it answered, its last answer holds.

  The lobby and the kit both report at their start (none) and at each change: an arrival, a
  departure, a walk into a portal. Turned off, the lobby's habitants leave one by one, 1 to 4 s
  apart, within 10 s of the hub's answer, and those gone into a game come back no more; the kit's
  leave a waiting room the same way, and those of a round play it out (and the series) and leave
  on its results. A persona the hub excludes leaves likewise, and is drawn no more. Turned off,
  a waiting room takes no bot at all, not even the kit's own, which would show: a person waits
  for people. The population factor is the lobby's only: a round wants as many bots as the option
  Bots says.
- **Counters.** The players the lobby shows for each game (`network::games()`) and the game's
  menu count the habitants reported; the public status, the live feed and the web admin's
  figures count the humans only, and the web admin shows the habitants apart.
- **Admin.** The Habitants page of the web admin: the switch, the population factor (0 to 3) and
  who runs where.

## In the mini-games

The kit of the mini-games (`crates/minigame-kit`, `kit/habitants.rs` and `kit/speech.rs`) makes
habitants of the bots that fill a round wherever `Host::habitants` says so: on the official
network (`network::instance` is some), its bench aside. Elsewhere, on a server of one's own or
off the network, the bots stay the kit's `Bot Ada`. The option Bots shows everywhere
(`docs/MINIGAMES.md`, Bots).

- **Who.** Each habitant is a persona drawn among the first 24 of `online_now` at the hour of the
  server (its clock, `Host::unix_time_ms`), with a seed of the instance so that two games do not
  draw the same ones; never one already on the server, on its way to it, gone from it in its last
  twelve departures, or named as a player connected. It joins through
  `bots.spawn-habitant` with its skin and `level_at(now)`; a name the server finds taken gives
  way to another persona (eight tries), and any other refusal to the kit's own bot.
- **Arrivals and departures.** In a waiting room they all come at once, the tick after the
  person: a player who joins finds the round full (`habits.late_to_waiting_room` is not used by
  the kit). Each says it is ready (`/start`, told to the room as a person's) after 1 to 22 s,
  the patient later, and within 1 to 4 s once every person is ready. A person who comes to a full
  room takes the place of the last habitant come, who leaves as a player (the chat says so). Their
  readiness never starts a round: the room waits `people_wait_secs` after the last person came,
  unless every person is ready (`docs/MINIGAMES.md`). On
  the results each habitant feels its win or its loss, then chooses to play again, after 1 to 5 s
  one time in `habits.replays_at_once`, else after 5 to 11 s; or it leaves, 2 to 10 s into the
  results, after its last line: once `habits.leaves_after_losses` losses in a row, or on the
  chance of `Mood::leave_chance` (tired, bored, tilted, a rage quit). The results wait for a
  habitant about to choose. Habitants never play again among themselves: with no person staying,
  they all go. The next waiting room fills the places left, as before.
- **Level.** At the start of each round, never during one, each habitant's level is
  `SkillTuner::skill(0.5, 0.8, persona.skill_at(now), rank)`, its rank among the habitants of the
  round: the kit does not know the people's level, 0.5 and 0.8 are its guesses of their median and
  90th percentile, and the tuner corrects them after each round from the duels (a person placed
  before the habitant won one). The hand plays at that level times `Mood::skill_factor`
  (`bots.set-style(style-of-skill(..))`).
- **Mood.** A death (a silly one when no player killed it), a kill, a win, a loss, the start of a
  round, each minute (and each minute waiting, as boredom), a mockery, a greeting and a "gg" move
  it. The games read it as `Ctx::temper(bot)` (`bot_ai::Temper`: skill, caution, confidence,
  tilt, fatigue; the kit's own bots have an average player's) and `Ctx::is_habitant`, and
  `bot_ai` turns it into the imperfections of a person's choices: `hesitation` (a pause before a
  jump or a fight), `blunders` (a wrong choice), `pick_target` (not always the nearest) and
  `backs_off` (careful at low health), drawn with `bot_ai::roll` at the ticks the tactics think;
  `bot_ai::leaning(bot, salt)` is a bot's style, the same through the round (a favourite kit, a
  habit of rushing).
- **Tactics.** Each game's AI (`mod/gameplay/src/bots.rs` of its pack, `docs/MINIGAMES.md`, Bots)
  reads the temper and a style of the bot's own, stable through the round (`bot_ai::leaning`),
  so that two habitants of one level still play apart: the kit a bot of The Cage takes, its
  grudge against who put it out; the panic and the fear of the edge in Collapse; the late read
  of a wall and the decoy fallen for in The Wall; the expert line dared in The Maze; the
  defender and the crooked bridge in The Pass; the order and the overlooked mistakes in
  Replica; the pad wished for in The Descent; the rusher, the steady and the hunter in Bed Wars.
  None makes a round impossible to end: a wrong first choice is put right in time for most, a
  line left after two falls, a mistake seen again before the copy ends.
- **Speech.** The kit relays the hook `chat` (`MiniGame::chat`). Each person's line is classified
  for each habitant; one at most answers: the one it names, else one drawn among those it
  concerns. A second "are you a bot?" to the same habitant within five minutes becomes
  `InsistedIfBot`. The lines of `compose` wait in the habitant's queue and go through `bots.say`
  after their delays, in ticks. A habitant also reacts to its round: its arrival, the start, a
  win, a loss (naming the winner), a death (naming the killer), a silly death, a kill (naming the
  victim) and its leaving; two habitants at most speak on the start or the end of a round. They
  speak less as the chat of the last minute is busy, never answer their own lines, and answer
  another habitant's one time in twelve at most.
- **The option.** The waiting room shows the option Bots where the bots are habitants too: the
  round fills with them by default (`max`), and a player can always choose `off` (`/option bots
  off`, or the operators' `/seats off|min|max`), told to the room as any option: the habitants
  then leave at once, and the round starts with the people alone once `min_players` are there.

What the kit keeps of each habitant (`Habitant`: persona, mood, tuner, level, its arrival, its
coming votes and departure, its queued lines) is in `KitState::habitants`, saved with the round.

## Using the crate

```toml
# Cargo.toml of a mod or of the hub
rustcraft-habitants = { path = "../../crates/habitants" }
```

```rust
use rustcraft_habitants::{by_name, classify, compose, should_speak, Context, Mood, MoodEvent};

let persona = by_name("kevlar_92").unwrap();
let mut mood = Mood::new(persona, now);
if let Some(trigger) = classify(&message, &persona.name) {
    if should_speak(persona, &mood, trigger, recent_lines, roll) {
        for line in compose(persona, &mood, trigger, &Context { name: Some(&author), count: None }, seed) {
            // send line.text as the habitant, line.delay_ms after the previous one
        }
        mood.on(MoodEvent::Spoke);
    }
}
```

The tests (`just check` runs them, as `tools/dev/check.sh`):
`cargo test --manifest-path crates/habitants/Cargo.toml`.
