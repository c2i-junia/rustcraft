//! The probe mod of the server's tests: `/probe` and its words do what a test needs a mod to do,
//! and its hooks: a right click on `probe_seal` with a stone held takes the stone and removes
//! the seal and the seals joined to it; a random tick turns a torch into `probe_block`; a timer
//! counts every 20 ticks; `/locate probe` answers (123, 64, -45); `/probe spawn` makes a
//! `probe_moth` appear where the caller stands, and its `think` sends each moth to the top of the
//! nearest `probe_block`, counting its calls (`/probe thinks`); `/probe ground` tells the seed
//! and the reserved boxes its `init` read. The hooks of the blocks and of
//! the moth are registered only when the content has them, which a test may leave out. It gets
//! the events of the players and of the blocks, which `/probe events` lists, and `/probe-open`,
//! which every player may run, answers `open`. The words `account`, `tp`, `health`,
//! `set-health`, `hunger`, `clear`, `mode`, `spawn-at`, `team` and `rule` call the imports of the
//! players and of the rules; `net`, `queue`, `lobby`, `phase`, `report`, `profile` and `games`
//! those of the network, whose answers `/probe events` lists too. A right click with a stick
//! held goes to its `use_item`, which `/probe events` lists; `launch`, `effect`, `clear-effects`,
//! `cooldown`, `zones`, `tp-facing`, `set-slot`, `select-slot`, `sound-for`, `world-fill`,
//! `world-copy`, `item-of`, `item-light`, `off-hand`, `tell-lang`, `title-lang` and `actionbar-lang` call the imports of
//! the second batch of the API. `record-start`, `record-stop`, `ghost-info`, `ghost-near`,
//! `ghost-play`, `ghost-stop` and `ghost-forget` call those of the ghosts, `ghost-save` and
//! `ghost-load` those of the network that keep them, whose answers `/probe events` lists.
//! A right click on a sheep goes to its `use_mob`, which `/probe events` lists; `time` sets the
//! time of day, and `night` starts a Game Night.
//! `bossbar` shows a boss bar to the caller, and `map-place` places a saved map of the pack.
//! `spectate` tells the caller it watches, its camera free to follow the players named, and
//! `shot` plays it a shot of the camera.
//! The right click on a sheep also opens a trade with it, a stick for two dirt, and `summon`
//! summons the Ember Mother. `label`, `film`, `mark-block`, `mark-spawn`, `mark-mob` and
//! `remove-mob` call the imports of the scenery.

use rustcraft_modapi::bindings::rustcraft::modapi::content as names;
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::FALLING_LEVEL;

/// How `/probe` is written.
const USAGE: &str = "/probe count | version | set <x> <y> <z> <block> | fill <dx0> <dy0> <dz0> \
                     <dx1> <dy1> <dz1> <block>... | where | show | spawn | thinks | quiet | ticks | \
                     timer | spin <turns> | panic | panic-on-save | alloc <MiB> | register | flood <n> | \
                     ground | events | account | tp <x> <y> <z> | health | set-health <n> | \
                     hunger <n> | clear | mode [<mode>] | spawn-at <x> <y> <z> | spawn-at none | \
                     team [<name> | none] | equip <item> | respawn | rule <name> [<value>] | net | queue <game> | lobby | \
                     phase <phase> | report | profile | games | launch <x> <y> <z> | \
                     effect <kind> <level> <ticks> | clear-effects | cooldown <item> <ticks> | \
                     zones none | zones (<x0> <y0> <z0> <x1> <y1> <z1>)... | \
                     tp-facing <x> <y> <z> <yaw> <pitch> | set-slot <slot> <item> <count> | \
                     select-slot <slot> | sound-for <name> <volume> <pitch> | \
                     world-fill <x0> <y0> <z0> <x1> <y1> <z1> <block> | \
                     world-copy <x0> <y0> <z0> <x1> <y1> <z1> <x> <y> <z> | item-of <block> | \
                     item-light <item> | off-hand | \
                     tell-lang <key> <arg>... | title-lang <key> <arg> | actionbar-lang <key> <arg>... | \
                     record-start | record-stop | ghost-info <id> | ghost-near <id> <x> <y> <z> | \
                     ghost-play <id> <start> <color> <viewer>... | ghost-stop <id> | \
                     ghost-forget <id> | ghost-save <id> <course> <ms> | \
                     ghost-load <course> [me] | time <tick> | night | bossbar <fraction> <colour> | \
                     bossbar - | map-place <name> <x> <y> <z> | summon <x> <y> <z> | \
                     shop - | shop <command> <tabs> <offers> | shop-update <command> <tabs> <offers> | \
                     enchant <item> <level> | \
                     spectate - | spectate <id>... | shot - | shot orbit <seconds> <radius> | \
                     shot path <keys> <seconds> | shot lost | shot players <id>... | \
                     shot ghosts <playback>... | label <id> - | \
                     label <id> <x> <y> <z> <key> [<subtitle key>] | film <id> - | \
                     film <id> <x0> <y0> <z0> <x1> <y1> <z1> <style> | mark-block <x> <y> <z> - | \
                     mark-block <x> <y> <z> <key> | mark-spawn | mark-mob <hi> <lo> - | \
                     remove-mob <hi> <lo>";

/// How far from a moth `think` looks for a `probe_block`, in blocks.
const MOTH_SIGHT: u32 = 16;

/// Where `/locate probe` finds the place `probe`.
const PROBE_PLACE: BlockPos = BlockPos {
    x: 123,
    y: 64,
    z: -45,
};

/// The probe's state. `VERSION`, which `/probe version` answers, tells a build from another,
/// so that a test sees which one a reload put in place.
#[derive(Default, Serialize, Deserialize)]
pub struct Probe<const VERSION: u32> {
    /// How many times `/probe` ran, `/probe version` left out.
    pub count: u32,
    /// Set by `/probe panic-on-save`: its next `save` panics.
    #[serde(skip)]
    panic_on_save: bool,
    /// The calls of `random_ticks`, and the ticks they held, which `/probe ticks` answers.
    #[serde(skip)]
    random_calls: u32,
    #[serde(skip)]
    random_ticks: u32,
    /// The calls of `tick`, which `/probe timer` answers.
    #[serde(skip)]
    timer: u32,
    /// The calls of `think`, which `/probe thinks` answers.
    #[serde(skip)]
    thinks: u32,
    /// Set by `/probe quiet`: `think` tells each moth to keep what it does, looking for nothing,
    /// so that a test measures the call alone.
    #[serde(skip)]
    quiet: bool,
    /// The seed and the reserved boxes `init` read of the ground, `min` then `max` of each,
    /// which `/probe ground` answers.
    #[serde(skip)]
    ground: (u64, Vec<[i32; 6]>),
    /// The events of the players and of the blocks, as `/probe events` lists them.
    #[serde(skip)]
    events: Vec<String>,
    /// The last moth `/probe spawn` made, the halves of its id: `/probe tame` tames it.
    #[serde(skip)]
    moth: Option<(u64, u64)>,
}

impl<const VERSION: u32> Probe<VERSION> {
    fn block_event(&mut self, what: &str, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        let line = format!("{what} {x} {y} {z} {} {}", event.block, event.player);
        self.events.push(line);
    }
}

impl<const VERSION: u32> Gameplay for Probe<VERSION> {
    fn init(reg: &mut Registry) -> Self {
        reg.command("probe", USAGE);
        reg.command_for_all("probe-open", "/probe-open");
        reg.on_players();
        reg.on_blocks();
        reg.on_network();
        if let Some(seal) = names::block("probe_seal") {
            reg.on_use(seal);
        }
        if names::block("probe_block").is_some() {
            reg.on_random_tick(block("torch"));
        }
        if let Some(moth) = names::mob("probe_moth") {
            reg.think(moth);
        }
        if let Some(stick) = names::item("stick") {
            reg.on_use_item(stick);
        }
        if let Some(sheep) = names::mob("sheep") {
            reg.on_use_mob(sheep);
        }
        reg.every(20);
        reg.locate_place("probe");
        let reserved = terrain::reserved()
            .into_iter()
            .map(|b| [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z])
            .collect();
        Self {
            ground: (terrain::seed(), reserved),
            ..Self::default()
        }
    }

    fn use_block(&mut self, event: UseEvent) {
        let stone = item("stone");
        if event.held == Some(stone) && players::take_item(event.player, stone, 1) == 1 {
            world::flood_remove(event.pos, &[event.block], 4096);
        }
    }

    fn use_mob(&mut self, event: MobUseEvent) {
        let line = format!("use-mob {} {}", event.player, event.kind);
        self.events.push(line);
        let offer = players::TradeOffer {
            cost: item("stick"),
            cost_count: 1,
            goods: item("dirt"),
            goods_count: 2,
        };
        let opened = players::open_trade(event.player, event.mob, &[offer]);
        self.events.push(format!("trade {opened}"));
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let pos = |pos: Option<BlockPos>| {
            pos.map_or("none".to_owned(), |at| {
                format!("{} {} {}", at.x, at.y, at.z)
            })
        };
        let line = format!(
            "use-item {} {} {} {}",
            event.player,
            event.item,
            pos(event.target),
            pos(event.against)
        );
        self.events.push(line);
    }

    fn random_ticks(&mut self, events: &[TickEvent]) {
        self.random_calls += 1;
        self.random_ticks += events.len() as u32;
        let (torch, probe_block) = (block("torch"), block("probe_block"));
        for event in events.iter().filter(|event| event.block == torch) {
            world::set_block(event.pos, probe_block);
        }
    }

    fn tick(&mut self, _now: u64) {
        self.timer += 1;
    }

    fn think(&mut self, _kind: MobKind, mobs: &[MobView]) -> Vec<(MobId, Intent)> {
        self.thinks += 1;
        if self.quiet {
            return mobs.iter().map(|moth| (moth.id, Intent::Keep)).collect();
        }
        let probe_block = [block("probe_block")];
        mobs.iter()
            .map(|moth| {
                let intent = match world::find_nearest(moth.position, MOTH_SIGHT, &probe_block) {
                    // its centre half a block above the top of it
                    Some(at) => Intent::FlyTo(Vec3 {
                        x: at.x as f32 + 0.5,
                        y: at.y as f32 + 1.5,
                        z: at.z as f32 + 0.5,
                    }),
                    None => Intent::Stand,
                };
                (moth.id, intent)
            })
            .collect()
    }

    fn player_joined(&mut self, player: PlayerId) {
        self.events.push(format!("joined {player}"));
    }

    fn player_left(&mut self, player: PlayerId) {
        self.events.push(format!("left {player}"));
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        let killer = killer.map_or("none".to_string(), |killer| killer.to_string());
        self.events.push(format!("died {player} by {killer}"));
    }

    fn player_respawned(&mut self, player: PlayerId) {
        self.events.push(format!("respawned {player}"));
    }

    fn block_broken(&mut self, event: BlockEvent) {
        self.block_event("broken", event);
    }

    fn block_placed(&mut self, event: BlockEvent) {
        self.block_event("placed", event);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: network::QueueOutcome) {
        let outcome = match outcome {
            network::QueueOutcome::Sent => "sent".to_owned(),
            network::QueueOutcome::Starting => "starting".to_owned(),
            network::QueueOutcome::Full => "full".to_owned(),
            network::QueueOutcome::Failed(why) => format!("failed {why}"),
        };
        self.events.push(format!("queue-result {player} {outcome}"));
    }

    fn profile_result(
        &mut self,
        player: PlayerId,
        profile: Result<network::NetworkProfile, String>,
    ) {
        let profile = match profile {
            Ok(profile) => format!("{} coins {} wins", profile.coins, profile.wins),
            Err(why) => format!("failed {why}"),
        };
        self.events
            .push(format!("profile-result {player} {profile}"));
    }

    fn games_result(&mut self, games: Result<Vec<network::GameInfo>, String>) {
        let games = match games {
            Ok(games) => games
                .iter()
                .map(|game| game.id.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            Err(why) => format!("failed {why}"),
        };
        self.events.push(format!("games-result {games}"));
    }

    fn ghost_saved(
        &mut self,
        course: &str,
        account: &str,
        saved: Result<network::SavedGhost, String>,
    ) {
        let saved = match saved {
            Ok(saved) => format!("best {} record {}", saved.best, saved.course_record),
            Err(why) => format!("failed {why}"),
        };
        self.events
            .push(format!("ghost-saved {course} {account} {saved}"));
    }

    fn ghost_loaded(&mut self, request: u64, ghost: Result<Option<network::LoadedGhost>, String>) {
        let ghost = match ghost {
            Ok(Some(ghost)) => format!(
                "{} {} {} {}",
                ghost.ghost, ghost.account, ghost.name, ghost.time_ms
            ),
            Ok(None) => "none".to_owned(),
            Err(why) => format!("failed {why}"),
        };
        self.events.push(format!("ghost-loaded {request} {ghost}"));
    }

    fn report_result(&mut self, credited: Result<Vec<network::Credit>, String>) {
        let credited = match credited {
            Ok(credited) => credited
                .iter()
                .map(|credit| format!("{}:{}", credit.account, credit.coins))
                .collect::<Vec<_>>()
                .join(" "),
            Err(why) => format!("failed {why}"),
        };
        self.events.push(format!("report-result {credited}"));
    }

    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        (place == "probe").then_some(PROBE_PLACE)
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        if name == "probe-open" {
            return Ok("open".to_owned());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if args[..] == ["version"] {
            return Ok(VERSION.to_string());
        }
        // The seed, the number of reserved boxes and their corners, as `init` read them
        if args[..] == ["ground"] {
            let (seed, boxes) = &self.ground;
            let mut words = vec![seed.to_string(), boxes.len().to_string()];
            words.extend(boxes.iter().flatten().map(i32::to_string));
            return Ok(words.join(" "));
        }
        self.count += 1;
        match args[..] {
            ["count"] => Ok(self.count.to_string()),
            ["set", x, y, z, name] => {
                let pos = BlockPos {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                if world::set_block(pos, block_named(name)) {
                    Ok("ok".to_owned())
                } else {
                    Err("not loaded".to_owned())
                }
            }
            // Boxes of blocks, 7 words each, from `dx0 dy0 dz0` to `dx1 dy1 dz1` from the block of
            // the caller, included
            ["fill", ref boxes @ ..] if !boxes.is_empty() && boxes.len() % 7 == 0 => {
                let at = block_of(player)?;
                for words in boxes.chunks(7) {
                    let offset = |i: usize| number::<i32>(words[i]);
                    let id = block_named(words[6]);
                    for x in offset(0)?..=offset(3)? {
                        for y in offset(1)?..=offset(4)? {
                            for z in offset(2)?..=offset(5)? {
                                let pos = BlockPos {
                                    x: at.x + x,
                                    y: at.y + y,
                                    z: at.z + z,
                                };
                                world::set_block(pos, id);
                            }
                        }
                    }
                }
                Ok("ok".to_owned())
            }
            // The title `Probe` over `sub`, and the sound of a depth tier where the caller is
            ["show"] => {
                let at = players::position(player).ok_or("no such player")?;
                client::show_title(player, "Probe", "sub");
                client::play_sound("ui/depth", at, 1.0);
                Ok("ok".to_owned())
            }
            // The side panel of the caller: the title `title` over `lines` lines `line <i>`, the
            // last one `long` of 60 characters; `sidebar - 0` takes it away. 20 lines are cut to 15
            ["sidebar", title, lines] => {
                let count = number::<usize>(lines)?;
                let mut lines: Vec<String> = (1..=count).map(|i| format!("line {i}")).collect();
                if let Some(last) = lines.last_mut() {
                    *last = "y".repeat(60);
                }
                client::set_sidebar(player, title, &lines);
                Ok("ok".to_owned())
            }
            // `text` over the hotbar of the caller; `actionbar` alone takes it away
            ["actionbar", ref words @ ..] => {
                client::action_bar(player, &words.join(" "));
                Ok("ok".to_owned())
            }
            // The waiting room of the caller: `Probe` and `count` players `p<i>`, the even ones
            // ready, the last named of 60 characters, 5 s left; `waitingroom -` takes it away.
            // 40 players are cut to 32
            ["waitingroom", count] => {
                let room = match count {
                    "-" => None,
                    count => {
                        let count = number::<usize>(count)?;
                        let mut players: Vec<client::WaitingPlayer> = (1..=count)
                            .map(|i| client::WaitingPlayer {
                                name: format!("p{i}"),
                                ready: i % 2 == 0,
                            })
                            .collect();
                        if let Some(last) = players.last_mut() {
                            last.name = "z".repeat(60);
                        }
                        Some(client::WaitingRoom {
                            title: "Probe".to_owned(),
                            players,
                            ready: true,
                            countdown: Some(5),
                        })
                    }
                };
                client::set_waiting_room(player, room.as_ref());
                Ok("ok".to_owned())
            }
            // a waiting room of two with `count` options `o<i>`, their labels of 60 characters;
            // 10 options are cut to 8
            ["waitingoptions", count] => {
                let count = number::<usize>(count)?;
                let room = client::WaitingRoom {
                    title: "Probe".to_owned(),
                    players: vec![client::WaitingPlayer {
                        name: "p1".to_owned(),
                        ready: false,
                    }],
                    ready: false,
                    countdown: None,
                };
                let options: Vec<client::WaitingOption> = (0..count)
                    .map(|i| client::WaitingOption {
                        id: format!("o{i}"),
                        label: "l".repeat(60),
                        value: format!("v{i}"),
                    })
                    .collect();
                client::set_waiting_room_options(player, Some(&room), &options);
                Ok("ok".to_owned())
            }
            // a series of 8 sides, their labels of 60 characters, cut to 6 of 40; `series -`
            // takes it away
            ["series", what] => {
                let series = (what != "-").then(|| client::RoundSeries {
                    best_of: 3,
                    round: 2,
                    sides: (0..8)
                        .map(|i| client::SeriesSide {
                            label: "s".repeat(60),
                            wins: i,
                            color: 0xFF00_FF6A,
                            you: i == 1,
                            won: i == 2,
                        })
                        .collect(),
                    over: false,
                });
                client::set_round_series(player, series.as_ref());
                Ok("ok".to_owned())
            }
            // the intro card, the bar and the results of a round, each too long in all it holds
            // (cut by the host); `ceremony -` takes them away
            ["ceremony", what] => {
                let long = |c: char| c.to_string().repeat(100);
                if what == "-" {
                    client::set_round_intro(player, None);
                    client::set_round_hud(player, None);
                    client::set_round_results(player, None);
                    return Ok("ok".to_owned());
                }
                let intro = client::RoundIntro {
                    title: long('t'),
                    goal: "probe.goal".to_owned(),
                    rules: (0..6)
                        .map(|i| client::IntroRule {
                            icon: "iron_sword".to_owned(),
                            text: format!("{i}{}", long('r')),
                        })
                        .collect(),
                    countdown: Some(3),
                };
                let hud = client::RoundHud {
                    clock: "1:23".to_owned(),
                    urgent: true,
                    entries: (0..8)
                        .map(|i| client::HudEntry {
                            label: long('l'),
                            value: i.to_string(),
                            color: 0xFF00_FF6A,
                            you: i == 1,
                            out: false,
                        })
                        .collect(),
                    objective: long('o'),
                };
                let results = client::RoundResults {
                    title: "Probe".to_owned(),
                    verdict: client::Verdict::Victory,
                    rows: (1..=10)
                        .map(|i| client::ResultRow {
                            placement: i,
                            name: long('n'),
                            score: long('s'),
                            stat: "course.results.checkpoints".to_owned(),
                            color: 0x5FE1FF,
                            you: i == 1,
                        })
                        .collect(),
                    shards: Some(12),
                    again: 1,
                    players: 2,
                    chosen: true,
                    seconds: 9,
                };
                client::set_round_intro(player, Some(&intro));
                client::set_round_hud(player, Some(&hud));
                client::set_round_results(player, Some(&results));
                Ok("ok".to_owned())
            }
            ["spawn"] => {
                let at = players::position(player).ok_or("no such player")?;
                let feet = Vec3 {
                    y: at.y.floor(),
                    ..at
                };
                let moth = mobs::spawn(mob("probe_moth"), feet).ok_or("not spawned")?;
                self.moth = Some((moth.hi, moth.lo));
                Ok("ok".to_owned())
            }
            // The taming of the last moth spawned, a flying mount (`mount: true`)
            ["tame"] | ["untame"] | ["owner"] | ["ride"] => {
                let (hi, lo) = self.moth.ok_or("no moth")?;
                let moth = MobId { hi, lo };
                Ok(match args[..] {
                    ["tame"] => mobs::tame(moth, Some(player)).to_string(),
                    ["untame"] => mobs::tame(moth, None).to_string(),
                    ["ride"] => mobs::ride(moth, player).to_string(),
                    _ => mobs::owner(moth).unwrap_or_else(|| "none".to_owned()),
                })
            }
            ["held"] => {
                Ok(players::held(player).map_or("none".to_owned(), |item| item.to_string()))
            }
            ["off-hand"] => {
                Ok(players::off_hand(player).map_or("none".to_owned(), |item| item.to_string()))
            }
            // The calls of `think`, and the server's tick
            ["thinks"] => Ok(format!("{} {}", self.thinks, world::now())),
            ["quiet"] => {
                self.quiet = true;
                Ok("ok".to_owned())
            }
            ["ticks"] => Ok(format!("{} {}", self.random_calls, self.random_ticks)),
            ["timer"] => Ok(self.timer.to_string()),
            ["where"] => {
                let at = block_of(player)?;
                Ok(format!("{} {} {}", at.x, at.y, at.z))
            }
            ["spin", turns] => {
                // a long call, which returns
                let turns: u64 = number(turns)?;
                let mut turn: u64 = 0;
                while std::hint::black_box(turn) < turns {
                    turn += 1;
                }
                Ok("ok".to_owned())
            }
            ["panic"] => panic!("probe panicked"),
            ["panic-on-save"] => {
                self.panic_on_save = true;
                Ok("ok".to_owned())
            }
            ["alloc", mib] => {
                let bytes = vec![1u8; number::<usize>(mib)? << 20];
                std::hint::black_box(&bytes);
                Ok("ok".to_owned())
            }
            // Out of `init`, where the host refuses it: through the bindings, since the SDK lends
            // its `Registry` to `init` alone
            ["register"] => {
                rustcraft_modapi::bindings::rustcraft::modapi::registry::command("late", "/late");
                Ok("registered".to_owned())
            }
            // What leaves the sandbox, `n` times each, past the host's quotas and caps: a line
            // of 1000 bytes in the caller's chat, a title of as many, a sound of a NaN volume, a
            // spawn and a drop at a NaN, a line of the log, and an answer of 2000 bytes
            ["flood", n] => {
                let at = players::position(player).ok_or("no such player")?;
                let nan = Vec3 { x: f32::NAN, ..at };
                let long = "x".repeat(1000);
                for _ in 0..number::<u32>(n)? {
                    players::tell(player, &long);
                    client::show_title(player, &long, &long);
                    client::play_sound("ui/depth", at, f32::NAN);
                    if let Some(moth) = names::mob("probe_moth") {
                        mobs::spawn(moth, nan);
                    }
                    world::drop_item(item("stone"), 1, nan);
                    rustcraft_modapi::log::info("flood");
                }
                Ok("y".repeat(2000))
            }
            ["events"] => Ok(self.events.join(", ")),
            ["account"] => Ok(players::account(player).unwrap_or_else(|| "none".to_owned())),
            // The feet of the caller to `x y z`
            ["tp", x, y, z] => {
                let to = Vec3 {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                if players::teleport(player, to) {
                    Ok("ok".to_owned())
                } else {
                    Err("not teleported".to_owned())
                }
            }
            ["health"] => Ok(players::health(player).ok_or("no such player")?.to_string()),
            ["set-health", n] => {
                players::set_health(player, number(n)?);
                Ok("ok".to_owned())
            }
            ["hunger", n] => {
                players::set_hunger(player, number(n)?);
                Ok("ok".to_owned())
            }
            ["clear"] => {
                players::clear_inventory(player);
                Ok("ok".to_owned())
            }
            ["mode"] => Ok(mode_name(players::mode(player).ok_or("no such player")?).to_owned()),
            ["mode", mode] => {
                let mode = [GameMode::Survival, GameMode::Creative, GameMode::Adventure]
                    .into_iter()
                    .find(|known| mode_name(*known) == mode)
                    .ok_or("no such mode")?;
                players::set_game_mode(player, mode);
                Ok("ok".to_owned())
            }
            ["spawn-at", "none"] => {
                players::set_spawn(player, None);
                Ok("ok".to_owned())
            }
            ["spawn-at", x, y, z] => {
                let at = Vec3 {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                players::set_spawn(player, Some(at));
                Ok("ok".to_owned())
            }
            ["team"] => Ok(players::team(player).unwrap_or_else(|| "none".to_owned())),
            ["team", "none"] => {
                players::set_team(player, None);
                Ok("ok".to_owned())
            }
            ["team", team] => {
                players::set_team(player, Some(team));
                Ok("ok".to_owned())
            }
            // a piece of armour on the caller, by its content name
            ["equip", name] => {
                let item = names::item(name).ok_or("no such item")?;
                Ok(players::equip(player, item).to_string())
            }
            // the accessory slots of the caller, by item number: `back active passives open
            // locked`, `-` for an empty slot
            ["accessories"] => {
                let worn = players::accessories(player).ok_or("no such player")?;
                let show = |item: Option<ItemId>| item.map_or("-".to_owned(), |i| i.to_string());
                let passives: Vec<String> = worn.passives.into_iter().map(show).collect();
                Ok(format!(
                    "{} {} {} {} {}",
                    show(worn.back),
                    show(worn.active),
                    passives.join(","),
                    worn.open_passives,
                    worn.locked
                ))
            }
            ["set-accessory", slot, "none"] => {
                Ok(players::set_accessory(player, number(slot)?, None).to_string())
            }
            ["set-accessory", slot, name] => {
                let item = names::item(name).ok_or("no such item")?;
                Ok(players::set_accessory(player, number(slot)?, Some(item)).to_string())
            }
            // lends the caller the accessories named, locked
            ["lock", ref loadout @ ..] => {
                let loadout = loadout
                    .iter()
                    .map(|name| names::item(name).ok_or("no such item"))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(players::lock_accessories(player, &loadout).to_string())
            }
            ["unlock"] => Ok(players::unlock_accessories(player).to_string()),
            ["count-item", name] => {
                let item = names::item(name).ok_or("no such item")?;
                Ok(players::count_item(player, item).to_string())
            }
            ["take-item", name, count] => {
                let item = names::item(name).ok_or("no such item")?;
                Ok(players::take_item(player, item, number(count)?).to_string())
            }
            ["respawn"] => Ok(players::respawn(player).to_string()),
            ["rule", name] => {
                Ok(rules::get(name).map_or("none".to_owned(), |value| value.to_string()))
            }
            ["rule", name, value] => Ok(rules::set(name, number(value)?).to_string()),
            ["net"] => Ok(match network::instance() {
                None => "none".to_owned(),
                Some(network::InstanceKind::Lobby) => "lobby".to_owned(),
                Some(network::InstanceKind::Game(game)) => format!("game {game}"),
            }),
            ["queue", game] => network::queue(player, game).map(|()| "ok".to_owned()),
            ["lobby"] => network::to_lobby(player).map(|()| "ok".to_owned()),
            ["phase", phase] => {
                let phase = match phase {
                    "waiting" => network::Phase::Waiting,
                    "playing" => network::Phase::Playing,
                    "ending" => network::Phase::Ending,
                    _ => return Err(format!("no phase is named {phase}")),
                };
                network::set_phase(phase).map(|()| "ok".to_owned())
            }
            // the caller won, first, with a score of 7 in 1.234 s, and 3 kills
            ["report"] => {
                let account = players::account(player).ok_or("no account")?;
                let result = network::GameResult {
                    account: account.clone(),
                    placement: 1,
                    won: true,
                    score: 7,
                    time_ms: Some(1234),
                };
                let kills = network::RoundStat {
                    account,
                    name: "kills".to_owned(),
                    value: 3,
                };
                network::report_stats(&[result], &[kills]).map(|()| "ok".to_owned())
            }
            ["profile"] => network::profile(player).map(|()| "ok".to_owned()),
            ["games"] => network::games().map(|()| "ok".to_owned()),
            ["night"] => network::start_night(player).map(|()| "ok".to_owned()),
            ["screen", screen] => network::open_screen(player, screen).map(|()| "ok".to_owned()),
            // a Hall of the record of The Maze, of Collapse and of the last crowned, or of none
            ["hall"] => {
                let plinth = |x: f32, yaw: f32, slot: network::HallSlot| network::Plinth {
                    at: Vec3 { x, y: 65.0, z: 0.5 },
                    yaw,
                    slot,
                };
                let plinths = [
                    plinth(
                        0.5,
                        90.0,
                        network::HallSlot::GameRecord("course".to_owned()),
                    ),
                    plinth(2.5, 0.0, network::HallSlot::GameRecord("floor".to_owned())),
                    plinth(4.5, 0.0, network::HallSlot::Crown(0)),
                ];
                network::set_hall(&plinths).map(|()| "ok".to_owned())
            }
            ["hall", "none"] => network::set_hall(&[]).map(|()| "ok".to_owned()),
            // the week of the season, and its featured mode
            ["season"] => Ok(match network::season() {
                Some(season) => format!(
                    "season {} week {}: {}",
                    season.number, season.week, season.featured
                ),
                None => "no season".to_owned(),
            }),
            ["time", tick] => {
                world::set_time_of_day(number(tick)?);
                Ok("ok".to_owned())
            }
            ["launch", x, y, z] => {
                players::launch(player, vec(x, y, z)?);
                Ok("ok".to_owned())
            }
            ["effect", kind, level, ticks] => {
                players::add_effect(player, effect_named(kind)?, number(level)?, number(ticks)?);
                Ok("ok".to_owned())
            }
            ["clear-effects"] => {
                players::clear_effects(player);
                Ok("ok".to_owned())
            }
            ["cooldown", name, ticks] => {
                players::set_cooldown(player, item(name), number(ticks)?);
                Ok("ok".to_owned())
            }
            ["zones", "none"] => {
                players::set_build_zones(player, None);
                Ok("ok".to_owned())
            }
            ["zones", ref words @ ..] if words.len() % 6 == 0 => {
                let zones = words
                    .chunks(6)
                    .map(|w| {
                        Ok(Region {
                            min: pos(w[0], w[1], w[2])?,
                            max: pos(w[3], w[4], w[5])?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                players::set_build_zones(player, Some(&zones));
                Ok("ok".to_owned())
            }
            ["tp-facing", x, y, z, yaw, pitch] => {
                let moved =
                    players::teleport_facing(player, vec(x, y, z)?, number(yaw)?, number(pitch)?);
                Ok(moved.to_string())
            }
            ["set-slot", slot, name, count] => {
                Ok(
                    players::set_slot(player, number(slot)?, item(name), number(count)?)
                        .to_string(),
                )
            }
            ["select-slot", slot] => {
                players::select_slot(player, number(slot)?);
                Ok("ok".to_owned())
            }
            ["sound-for", name, volume, pitch] => {
                client::play_sound_for(player, name, number(volume)?, number(pitch)?);
                Ok("ok".to_owned())
            }
            ["world-fill", x0, y0, z0, x1, y1, z1, name] => {
                let area = Region {
                    min: pos(x0, y0, z0)?,
                    max: pos(x1, y1, z1)?,
                };
                Ok(world::fill(area, block_named(name)).to_string())
            }
            ["world-copy", x0, y0, z0, x1, y1, z1, x, y, z] => {
                let area = Region {
                    min: pos(x0, y0, z0)?,
                    max: pos(x1, y1, z1)?,
                };
                Ok(world::copy(area, pos(x, y, z)?).to_string())
            }
            ["item-of", name] => Ok(rustcraft_modapi::content::item_of(block(name))
                .map_or("none".to_owned(), |item| item.to_string())),
            ["item-light", name] => {
                Ok(rustcraft_modapi::content::item_light(item(name)).to_string())
            }
            ["tell-lang", key, ref args @ ..] => {
                players::tell_lang(player, &client::lang(key, args));
                Ok("ok".to_owned())
            }
            ["title-lang", key, arg] => {
                let title = client::lang(key, &[arg]);
                client::show_title_lang(player, &title, &client::lang("", &[]));
                Ok("ok".to_owned())
            }
            ["actionbar-lang", key, ref args @ ..] => {
                client::action_bar_lang(player, &client::lang(key, args));
                Ok("ok".to_owned())
            }
            // The scenery: a label of the key `key`, the line under it of another, gold, 3 blocks
            // tall, seen from 96 blocks; `-` takes it away
            ["label", id, "-"] => {
                scenery::set_label(id, None);
                Ok("ok".to_owned())
            }
            ["label", id, x, y, z, key, ref sub @ ..] => {
                let label = scenery::Label {
                    pos: Vec3 {
                        x: number(x)?,
                        y: number(y)?,
                        z: number(z)?,
                    },
                    text: client::lang(key, &[]),
                    color: 0xFFC14D,
                    size: 3.0,
                    max_distance: 96.0,
                    subtitle: sub.first().map(|sub| client::lang(sub, &["2", "8"])),
                };
                scenery::set_label(id, Some(&label));
                Ok("ok".to_owned())
            }
            // A film of `style` filling the box from the first corner to the second, violet
            ["film", id, "-"] => {
                scenery::set_portal_film(id, None);
                Ok("ok".to_owned())
            }
            ["film", id, x0, y0, z0, x1, y1, z1, style] => {
                let style = match style {
                    "ember" => scenery::FilmStyle::Ember,
                    "frost" => scenery::FilmStyle::Frost,
                    "aurora" => scenery::FilmStyle::Aurora,
                    "verdant" => scenery::FilmStyle::Verdant,
                    "prism" => scenery::FilmStyle::Prism,
                    "abyss" => scenery::FilmStyle::Abyss,
                    "storm" => scenery::FilmStyle::Storm,
                    "gold" => scenery::FilmStyle::Gold,
                    other => return Err(format!("no style {other}")),
                };
                let corner = |x: &str, y: &str, z: &str| -> Result<Vec3, String> {
                    Ok(Vec3 {
                        x: number(x)?,
                        y: number(y)?,
                        z: number(z)?,
                    })
                };
                let film = scenery::PortalFilm {
                    min: corner(x0, y0, z0)?,
                    max: corner(x1, y1, z1)?,
                    color: 0x9B5CFF,
                    style,
                };
                scenery::set_portal_film(id, Some(film));
                Ok("ok".to_owned())
            }
            // The block at a cell marked as used with a right click, its hint of the key `key`,
            // in the Braise's orange; `-` unmarks it
            ["mark-block", x, y, z, key] => {
                let pos = BlockPos {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                let prompt = (key != "-").then(|| client::lang(key, &[]));
                scenery::set_block_interactable(pos, prompt.as_ref(), 0xFF6A1A);
                Ok("ok".to_owned())
            }
            // A moth where the caller stands, marked, its hint `probe.talk`, in the Givre's cyan:
            // answers its id, its two halves
            ["mark-spawn"] => {
                let at = players::position(player).ok_or("no such player")?;
                let mob = mobs::spawn(mob("probe_moth"), at).ok_or("not spawned")?;
                scenery::set_mob_interactable(
                    mob,
                    Some(&client::lang("probe.talk", &[])),
                    0x5FE1FF,
                );
                Ok(format!("{} {}", mob.hi, mob.lo))
            }
            ["mark-mob", hi, lo, "-"] => {
                let mob = MobId {
                    hi: number(hi)?,
                    lo: number(lo)?,
                };
                scenery::set_mob_interactable(mob, None, 0);
                Ok("ok".to_owned())
            }
            ["remove-mob", hi, lo] => {
                mobs::remove(MobId {
                    hi: number(hi)?,
                    lo: number(lo)?,
                });
                Ok("ok".to_owned())
            }
            // The boss bar of the caller, titled `probe.boss` with its fraction as parameter, of
            // `braise`, `givre` or `neutral`, its music asked; `bossbar -` takes it away
            ["bossbar", "-"] => {
                client::set_boss_bar(player, None);
                Ok("ok".to_owned())
            }
            ["bossbar", fraction, colour] => {
                let colour = match colour {
                    "braise" => client::BossColour::Braise,
                    "givre" => client::BossColour::Givre,
                    "neutral" => client::BossColour::Neutral,
                    other => return Err(format!("no colour {other}")),
                };
                let bar = client::BossBar {
                    title: client::lang("probe.boss", &[fraction]),
                    fraction: number(fraction)?,
                    colour,
                    music: true,
                };
                client::set_boss_bar(player, Some(&bar));
                Ok("ok".to_owned())
            }
            // The caller watches: its camera may follow the players of these ids, each named
            // with a long name and coloured past `0xRRGGBB`; `spectate -` gives it its eyes back
            ["spectate", "-"] => {
                client::set_spectating(player, None);
                Ok("ok".to_owned())
            }
            ["spectate", ref ids @ ..] => {
                let players = ids
                    .iter()
                    .map(|id| {
                        Ok(client::WatchedPlayer {
                            id: number(id)?,
                            name: format!("Player {id} {}", "x".repeat(60)),
                            color: 0xAB5F_E1FF,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                client::set_spectating(player, Some(&players));
                Ok("ok".to_owned())
            }
            // The caller's shop: `tabs` tabs of `offers` offers of dirt for sticks, run by
            // `command`, opened (`shop`) or updating the one open (`shop-update`); `shop -`
            // closes it
            ["shop", "-"] => {
                client::set_shop(player, None);
                Ok("ok".to_owned())
            }
            [kind @ ("shop" | "shop-update"), command, tabs, offers] => {
                let offer = |id: u32| client::ShopOffer {
                    id,
                    goods: item("dirt"),
                    goods_count: 2,
                    name: client::lang("probe.offer", &[]),
                    cost: item("stick"),
                    cost_count: 1,
                    note: client::lang("", &[]),
                    enabled: id.is_multiple_of(2),
                    enchanted: false,
                };
                let offers: u32 = number(offers)?;
                let tabs = (0..number::<u32>(tabs)?)
                    .map(|_| client::ShopTab {
                        name: client::lang("probe.tab", &[]),
                        icon: item("dirt"),
                        offers: (0..offers).map(offer).collect(),
                    })
                    .collect();
                let shop = client::Shop {
                    title: client::lang("probe.shop", &[]),
                    command: command.to_owned(),
                    tabs,
                    open: kind == "shop",
                };
                client::set_shop(player, Some(&shop));
                Ok("ok".to_owned())
            }
            // Sharpness at `level` on the caller's stacks of `item`: how many changed
            ["enchant", name, level] => {
                let changed = players::enchant(
                    player,
                    item(name),
                    players::Enchantment::Sharpness,
                    number(level)?,
                );
                Ok(format!("enchanted {changed}"))
            }
            ["shot", "-"] => {
                client::set_camera_shot(player, None);
                Ok("ok".to_owned())
            }
            ["shot", kind, ref rest @ ..] => {
                let at = |x: f32| Vec3 { x, y: 70.0, z: 0.5 };
                let (subject, seconds) = match (kind, rest) {
                    ("orbit", [seconds, radius]) => (
                        client::CameraSubject::Orbit(client::CameraOrbit {
                            centre: at(0.5),
                            radius: number(radius)?,
                            height: 4.0,
                        }),
                        number(seconds)?,
                    ),
                    ("path", [keys, seconds]) => (
                        client::CameraSubject::Path(
                            (0..number::<u32>(keys)?)
                                .map(|i| client::CameraKey {
                                    at: at(i as f32),
                                    look_at: at(i as f32 + 5.0),
                                })
                                .collect(),
                        ),
                        number(seconds)?,
                    ),
                    // a point out of the world: no shot
                    ("lost", []) => (
                        client::CameraSubject::Path(vec![client::CameraKey {
                            at: at(f32::NAN),
                            look_at: at(0.0),
                        }]),
                        3.0,
                    ),
                    ("players", ids) => (
                        client::CameraSubject::Players(
                            ids.iter().map(|id| number(id)).collect::<Result<_, _>>()?,
                        ),
                        3.0,
                    ),
                    ("ghosts", ids) => (
                        client::CameraSubject::Ghosts(
                            ids.iter().map(|id| number(id)).collect::<Result<_, _>>()?,
                        ),
                        3.0,
                    ),
                    _ => return Err(USAGE.to_owned()),
                };
                let shot = client::CameraShot {
                    subject,
                    seconds,
                    caption: client::lang("probe.caption", &["a"]),
                };
                client::set_camera_shot(player, Some(&shot));
                Ok("ok".to_owned())
            }
            // The saved map `name` of the pack placed at a corner: its placement, or why not
            ["map-place", name, x, y, z] => {
                let at = BlockPos {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                maps::place(name, at, 0).map(|placement| format!("placed {placement}"))
            }
            // The Ember Mother summoned standing there: her id, or none
            ["summon", x, y, z] => {
                let at = Vec3 {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                Ok(mobs::summon_boss(at).map_or("none".to_owned(), |_| "summoned".to_owned()))
            }
            ["record-start"] => Ok(ghosts::record_start(player).to_string()),
            ["record-last", ticks] => Ok(ghosts::record_last(player, number(ticks)?).to_string()),
            ["record-stop"] => Ok(ghosts::record_stop(player)
                .map_or("none".to_owned(), |ghost| format!("ghost {ghost}"))),
            ["ghost-info", ghost] => Ok(ghosts::info(number(ghost)?)
                .map_or("none".to_owned(), |info| {
                    format!("{} {} {}", info.name, info.ticks, info.bytes)
                })),
            ["ghost-near", ghost, x, y, z] => Ok(ghosts::time_near(number(ghost)?, vec(x, y, z)?)
                .map_or("none".to_owned(), |ms| ms.to_string())),
            ["ghost-play", ghost, start, color, ref viewers @ ..] => {
                let viewers = viewers
                    .iter()
                    .map(|viewer| number(viewer))
                    .collect::<Result<Vec<PlayerId>, String>>()?;
                let options = ghosts::PlayOptions {
                    color: number(color)?,
                };
                Ok(
                    ghosts::play(&viewers, number(ghost)?, number(start)?, options)
                        .map_or("none".to_owned(), |playback| format!("playback {playback}")),
                )
            }
            ["ghost-play-at", ghost, start, speed, color, ref viewers @ ..] => {
                let viewers = viewers
                    .iter()
                    .map(|viewer| number(viewer))
                    .collect::<Result<Vec<PlayerId>, String>>()?;
                let options = ghosts::PlayOptions {
                    color: number(color)?,
                };
                let speed: f32 = speed.parse().map_err(|_| format!("{speed} is no speed"))?;
                Ok(
                    ghosts::play_at_speed(&viewers, number(ghost)?, number(start)?, options, speed)
                        .map_or("none".to_owned(), |playback| format!("playback {playback}")),
                )
            }
            ["ghost-replay", ghost, start, speed, color, ref viewers @ ..] => {
                let viewers = viewers
                    .iter()
                    .map(|viewer| number(viewer))
                    .collect::<Result<Vec<PlayerId>, String>>()?;
                let options = ghosts::PlayOptions {
                    color: number(color)?,
                };
                let speed: f32 = speed.parse().map_err(|_| format!("{speed} is no speed"))?;
                Ok(
                    ghosts::play_replay(&viewers, number(ghost)?, number(start)?, options, speed)
                        .map_or("none".to_owned(), |playback| format!("playback {playback}")),
                )
            }
            ["ghost-stop", playback] => {
                ghosts::stop(number(playback)?);
                Ok("ok".to_owned())
            }
            ["ghost-forget", ghost] => {
                ghosts::forget(number(ghost)?);
                Ok("ok".to_owned())
            }
            // the caller's run of `ms` on `course`
            ["ghost-save", ghost, course, ms] => {
                let account = players::account(player).ok_or("no account")?;
                network::save_ghost(number(ghost)?, course, &account, number(ms)?)
                    .map(|()| "ok".to_owned())
            }
            ["ghost-load", course] => {
                network::load_ghost(course, None).map(|request| format!("request {request}"))
            }
            ["ghost-load", course, "me"] => {
                let account = players::account(player).ok_or("no account")?;
                network::load_ghost(course, Some(&account))
                    .map(|request| format!("request {request}"))
            }
            _ => Err(USAGE.to_owned()),
        }
    }

    fn save(&self) -> Vec<u8> {
        assert!(!self.panic_on_save, "probe panicked in save");
        state::to_bytes(self)
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes(bytes) {
            *self = saved;
        }
    }
}

/// The name of `mode`, as `/gamemode` writes it.
fn mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Adventure => "adventure",
    }
}

/// The block named `name`, `air` included.
fn block_named(name: &str) -> BlockId {
    if name == "air" {
        AIR
    } else {
        block(name)
    }
}

/// The block `player` is in.
fn block_of(player: PlayerId) -> Result<BlockPos, String> {
    let at = players::position(player).ok_or("no such player")?;
    Ok(BlockPos {
        x: at.x.floor() as i32,
        y: at.y.floor() as i32,
        z: at.z.floor() as i32,
    })
}

/// The point `x y z` writes.
fn vec(x: &str, y: &str, z: &str) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: number(x)?,
        y: number(y)?,
        z: number(z)?,
    })
}

/// The block `x y z` writes.
fn pos(x: &str, y: &str, z: &str) -> Result<BlockPos, String> {
    Ok(BlockPos {
        x: number(x)?,
        y: number(y)?,
        z: number(z)?,
    })
}

/// The effect named `name`, as the WIT writes it.
fn effect_named(name: &str) -> Result<players::Effect, String> {
    use players::Effect;
    Ok(match name {
        "swiftness" => Effect::Swiftness,
        "slowness" => Effect::Slowness,
        "jump-boost" => Effect::JumpBoost,
        "poison" => Effect::Poison,
        "regeneration" => Effect::Regeneration,
        _ => return Err(format!("no effect is named {name}")),
    })
}

/// The number `word` writes.
fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{word} is not a number"))
}

/// The chunk whose cells the probe's worldgen changes, alone.
pub const WORLDGEN_CHUNK: BlockPos = BlockPos { x: 4, y: 4, z: 4 };

/// The height the probe's worldgen says the surface of the columns of `WELL` lies at.
pub const WELL_SURFACE: i32 = -100;

/// The columns whose surface the probe's worldgen says it lowered: `x` and `z` in `0..16`, from
/// `y` -100 up, the second of its regions.
pub const WELL: Region = Region {
    min: BlockPos {
        x: 0,
        y: WELL_SURFACE,
        z: 0,
    },
    max: BlockPos {
        x: 15,
        y: 79,
        z: 15,
    },
};

/// The probe's worldgen: in the chunk `WORLDGEN_CHUNK`, the cells where `x == z` hold
/// `probe_block`, or `probe_seal` in its second build (`VERSION` 2), so that a test sees which
/// one made a chunk; the cells `(1..=n, 0, 0)` of the chunk hold it too, `n` the number of boxes
/// `terrain::reserved` gave its `init`, and the cells `(1..=3, 15, 0)` water: a source, falling
/// water and water at level 3. It declares `WELL` too, whose chunks it leaves, and says
/// their surface is at `WELL_SURFACE` (`surface`), and lays `VEIL` over it. It declares the
/// vault `VAULT` (`VAULT_V2` in its second build) and one body of stone far over the ground
/// (`BODY_CENTRE`), whose blocks it does not make. A content without its block gets air.
pub struct Diagonal<const VERSION: u32> {
    block: BlockId,
    water: BlockId,
    reserved: usize,
}

impl<const VERSION: u32> Worldgen for Diagonal<VERSION> {
    fn init() -> (Self, Vec<Region>) {
        let name = if VERSION == 2 {
            "probe_seal"
        } else {
            "probe_block"
        };
        let block = names::block(name).unwrap_or(AIR);
        let water = names::block("water").unwrap_or(AIR);
        let reserved = terrain::reserved().len();
        let diagonal = Self {
            block,
            water,
            reserved,
        };
        (diagonal, vec![worldgen_region(), WELL])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let at = WORLDGEN_CHUNK;
        if (chunk.x, chunk.y, chunk.z) != (at.x, at.y, at.z) {
            return false;
        }
        for x in 0..16 {
            for y in 0..16 {
                cells[cell_index(x, y, x)] = self.block;
            }
        }
        for x in 1..=self.reserved.min(15) {
            cells[cell_index(x, 0, 0)] = self.block;
        }
        // water on the top row by z 0: a source at x 1, falling at x 2, flowing at level 3 at x 3
        for x in 1..=3 {
            cells[cell_index(x, 15, 0)] = self.water;
        }
        cells.set_level(cell_index(2, 15, 0), FALLING_LEVEL);
        cells.set_level(cell_index(3, 15, 0), 3);
        true
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        ((0..16).contains(&x) && (0..16).contains(&z)).then_some(WELL_SURFACE)
    }

    fn veil(&self) -> Option<Veil> {
        Some(VEIL)
    }

    fn vault(&self) -> Option<Vault> {
        Some(if VERSION == 2 { VAULT_V2 } else { VAULT })
    }

    fn bodies(&self) -> Vec<Body> {
        vec![Body {
            centre: BODY_CENTRE,
            half: BODY_HALF,
            strength: BODY_STRENGTH,
            look: names::block("stone").unwrap_or(AIR),
        }]
    }

    fn solar(&self) -> Option<Solar> {
        let stone = names::block("stone").unwrap_or(AIR);
        Some(Solar {
            earth: 1600.0,
            sky: 400,
            ceiling: 1600,
            centre: Vec3 {
                x: 0.0,
                y: 10_000.0,
                z: 0.0,
            },
            edge: 8000.0,
            space_floor: 4500,
            planets: vec![Planet {
                id: "probe".into(),
                home: SOLAR_HOME,
                radius: 64.0,
                strength: 0.5,
                orbit: Orbit {
                    radius: 5000.0,
                    axis: Vec3 {
                        x: 0.0,
                        y: 2.0,
                        z: 0.0,
                    },
                    period: 24_000,
                    phase: 0.25,
                },
                air: 0.5,
                ground: stone,
                patches: stone,
                poles: stone,
                terrain: TerrainLook::Craters,
            }],
            belt: None,
        })
    }
}

/// The home of the planet of the probe's solar system.
pub const SOLAR_HOME: BlockPos = BlockPos {
    x: 900,
    y: 3000,
    z: 40,
};

/// The vault the probe's worldgen declares, and its second build.
pub const VAULT: Vault = Vault {
    fade_bottom: 400,
    void_bottom: 1500,
};
pub const VAULT_V2: Vault = Vault {
    fade_bottom: 600,
    void_bottom: 2000,
};

/// The body the probe's worldgen declares, of stone to look at, far over the ground: its
/// centre, half size and strength.
pub const BODY_CENTRE: BlockPos = BlockPos {
    x: 8,
    y: 2000,
    z: 8,
};
pub const BODY_HALF: f32 = 24.0;
pub const BODY_STRENGTH: f32 = 0.4;

/// The veil the probe's worldgen lays in its well, over `WELL_SURFACE`.
pub const VEIL: Veil = Veil {
    top: -60,
    bottom: -90,
    flock: 3,
};

/// The cells of the chunk `WORLDGEN_CHUNK`, in blocks.
pub fn worldgen_region() -> Region {
    let at = |offset: i32| BlockPos {
        x: WORLDGEN_CHUNK.x * 16 + offset,
        y: WORLDGEN_CHUNK.y * 16 + offset,
        z: WORLDGEN_CHUNK.z * 16 + offset,
    };
    Region {
        min: at(0),
        max: at(15),
    }
}
