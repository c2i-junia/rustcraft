//! Overload's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in the arena the worldgen laid (`common::map`). Each player's overload
//! clock drains every tick, faster at each level of the overload; the energy crystals, lanterns
//! on the spots of `common::spots`, give it time back, points, and the moves of the air at once
//! (`Host::recharge_moves`). A clock that runs out, or a fall into the void, puts the player out.
//!
//! Alone, an endless run for the medals and the records (`common::Medal`); together, everyone
//! races for the same crystals, and the last one in the air wins (the best score of those left at
//! `common::ROUND_CAP_SECS`). The kit's options choose the pace (`common::Pace`) and the active
//! accessory (`common::Gear`), and its Match the series.
//!
//! No fight, hunger, fall damage, mob or drop; the moves of the air on, the grapple, the zipline,
//! the climb and the ether runes off. Every player is lent the loadout of `common::loadout`, its
//! accessory slots locked.

use common::{Gear, Kind, Mode, Out, Pace, Row, Runner, Spot, FALL_Y};
use rustcraft_minigame_kit::hud::{GOLD, MAX_ENTRIES};
use rustcraft_minigame_kit::{
    options, rule, Ctx, Game, GameOption, MiniGame, ResultLine, Settings, Standing,
};
use rustcraft_modapi::client::{HudEntry, RoundHud, Verdict};
use rustcraft_modapi::prelude::*;

/// The rules of the world: no fight, hunger, fall damage, mob or drop; the moves of the air and
/// of the loadout on, the others off.
const RULES: [(&str, bool); 23] = [
    ("pvp", false),
    ("hunger", false),
    ("mob_spawning", false),
    ("item_drops", false),
    ("fall_damage", false),
    ("daylight_cycle", false),
    // the rain would put the campfires of the thermals out
    ("weather", false),
    ("gliding", true),
    ("flapping", true),
    ("rocketing", true),
    ("air_jumping", true),
    ("gusting", true),
    ("dashing", true),
    ("wall_kicking", true),
    ("mantling", true),
    ("bouncing", true),
    ("sliding", false),
    ("grappling", false),
    ("ziplining", false),
    ("climbing", false),
    ("blinking", false),
    ("slamming", false),
    ("slow_falling", false),
];

/// How long the line over the hotbar tells a crystal grabbed.
const FLASH_TICKS: u64 = 20;
/// The colour of the level and the chain in the bar at the top.
const FROST: u32 = 0x5FE1FF;

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn lang(key: &str, args: &[&str]) -> LangText {
    client::lang(key, args)
}

/// A player of the round: its run, and the last crystal it grabbed, told over its hotbar.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Seat {
    player: PlayerId,
    runner: Runner,
    /// The points and the seconds of the last crystal grabbed, and the tick it is told until.
    flash: Option<(u64, u64, u64)>,
}

/// The state of the round.
#[derive(Serialize, Deserialize)]
struct Overload {
    mode: Mode,
    pace: Pace,
    gear: Gear,
    rng: common::Rng,
    seats: Vec<Seat>,
    /// The crystals shining, as indices of `spots`.
    active: Vec<usize>,
    /// The level of the overload told last.
    level: u32,
    over: bool,
    #[serde(skip, default = "common::spots")]
    spots: Vec<Spot>,
}

impl Overload {
    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    /// Whether the seat `index` is still in the air.
    fn in_play(&self, ctx: &Ctx, index: usize) -> bool {
        let seat = &self.seats[index];
        !seat.runner.is_out() && ctx.is_alive(seat.player)
    }

    /// The feet of each seat in play, `None` for the others.
    fn feet_in_play(&self, ctx: &Ctx) -> Vec<Option<[f32; 3]>> {
        (0..self.seats.len())
            .map(|index| {
                self.in_play(ctx, index)
                    .then(|| Self::feet(ctx, self.seats[index].player))
                    .flatten()
            })
            .collect()
    }

    fn seat_of(&self, player: PlayerId) -> Option<usize> {
        self.seats.iter().position(|seat| seat.player == player)
    }

    /// Takes every crystal away.
    fn clear_crystals(&mut self) {
        for spot in self.active.drain(..) {
            world::set_block(pos(self.spots[spot].at), AIR);
        }
    }

    /// Lights crystals until each kind has as many as the round wants, none on the spots of
    /// `taken` (just grabbed) nor near a player.
    fn refill(&mut self, ctx: &Ctx, taken: &[usize]) {
        let feet: Vec<[f32; 3]> = self.feet_in_play(ctx).into_iter().flatten().collect();
        let players = feet.len().max(1);
        for kind in Kind::ALL {
            let wanted = common::wanted(kind, players, self.level, &self.spots);
            let mut shining = self
                .active
                .iter()
                .filter(|&&spot| self.spots[spot].kind == kind)
                .count();
            while shining < wanted {
                let roll = self.rng.next_u64();
                let Some(spot) = common::pick(&self.spots, kind, &self.active, taken, &feet, roll)
                else {
                    break;
                };
                world::set_block(pos(self.spots[spot].at), block(kind.block()));
                self.active.push(spot);
                shining += 1;
            }
        }
    }

    /// The line over the hotbar of the seat `index`: its clock in its colour, then the crystal
    /// just grabbed, or its level, chain and points.
    fn bar(&self, ctx: &mut Ctx, index: usize, now: u64) {
        let seat = &self.seats[index];
        let runner = &seat.runner;
        let clock = common::clock_markup(&runner.clock, now);
        let text = match seat.flash {
            Some((points, seconds, until)) if now < until => lang(
                "overload.bar.grab",
                &[
                    &clock,
                    &seconds.to_string(),
                    &points.to_string(),
                    &runner.chain.to_string(),
                ],
            ),
            _ => lang(
                "overload.bar",
                &[
                    &clock,
                    &self.level.to_string(),
                    &runner.chain_at(now).to_string(),
                    &runner.score.to_string(),
                ],
            ),
        };
        ctx.host.action_bar_lang(seat.player, &text);
    }

    /// The seat `index` is out: its overload blew, or it fell. It watches the rest from the box.
    fn knock_out(&mut self, ctx: &mut Ctx, index: usize, cause: Out) {
        let now = ctx.elapsed_ticks();
        let seat = &mut self.seats[index];
        if seat.runner.is_out() {
            return;
        }
        seat.runner.out = Some((now, cause));
        let (player, score) = (seat.player, seat.runner.score);
        if let (Out::Overload, Some(at)) = (cause, ctx.host.position(player)) {
            client::play_sound("tnt/explode", at, 1.0);
        }
        ctx.eliminate(player);
        let score_text = score.to_string();
        let survived = common::minutes(now);
        let subtitle = match self.mode {
            Mode::Solo => match common::medal(score) {
                Some(medal) => lang("overload.out.medal", &[medal.key(), &score_text]),
                None => lang("overload.out.no_medal", &[&score_text]),
            },
            Mode::Versus => lang("overload.out.score", &[&score_text, &survived]),
        };
        ctx.host
            .show_title_lang(player, &lang(cause.key(), &[]), &subtitle);
        if cause != Out::Left {
            let name = ctx.name(player);
            let chat = match cause {
                Out::Overload => "overload.chat.blew",
                _ => "overload.chat.fell",
            };
            ctx.tell_all_lang(&lang(chat, &[&name, &survived, &score_text]));
        }
    }

    /// The crystals the players reach this tick: each grabbed gives its player time, points and
    /// the moves of the air back, and comes back elsewhere.
    fn grab(&mut self, ctx: &mut Ctx, now: u64) {
        let feet = self.feet_in_play(ctx);
        let grabbed = common::captures(&self.spots, &self.active, &feet);
        if grabbed.is_empty() {
            return;
        }
        let mut taken = Vec::new();
        for (spot, index) in grabbed {
            let crystal = self.spots[spot];
            world::set_block(pos(crystal.at), AIR);
            self.active.retain(|&shining| shining != spot);
            taken.push(spot);
            let seat = &mut self.seats[index];
            let points = seat.runner.grab(crystal.kind, self.level, now);
            seat.flash = Some((points, crystal.kind.bonus_ms() / 1000, now + FLASH_TICKS));
            let (player, chain) = (seat.player, seat.runner.chain);
            ctx.host.recharge_moves(player);
            let sound = match crystal.kind {
                Kind::Standard => {
                    ["player/orb1", "player/orb2", "player/orb3"][(chain as usize - 1) % 3]
                }
                Kind::Overcharged => "player/level_up",
            };
            client::play_sound(sound, vec3(crystal.centre()), 1.0);
            self.bar(ctx, index, now);
        }
        self.refill(ctx, &taken);
    }
}

impl Game for Overload {
    fn setup(_: &mut Registry) -> Self {
        for (rule, value) in RULES {
            rules::set(rule, value);
        }
        Overload {
            mode: Mode::Solo,
            pace: Pace::Normal,
            gear: Gear::Bellows,
            rng: common::Rng(0),
            seats: Vec::new(),
            active: Vec::new(),
            level: 1,
            over: false,
            spots: common::spots(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("overload.name", 1, 8, vec3(common::WAITING_SPAWN));
        settings.loadout = Some(loadout(Gear::default()));
        settings.spectator_spawn = vec3(common::WAITING_SPAWN);
        settings.stage = vec3(common::STAGE);
        settings.stage_radius = common::STAGE_RADIUS;
        settings.intro_goal = "overload.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(Kind::Standard.block(), "overload.intro.crystals"),
            rule(Kind::Overcharged.block(), "overload.intro.overcharged"),
            rule("rocket_boots", "overload.intro.void"),
        ];
        settings
    }

    /// The pace of the clocks, and the accessory of the active slot.
    fn options(&self) -> Vec<GameOption> {
        let paces: Vec<(&str, String)> = Pace::ALL
            .iter()
            .map(|pace| (pace.id(), format!("overload.pace.{}", pace.id())))
            .collect();
        let paces: Vec<(&str, &str)> = paces.iter().map(|(id, key)| (*id, key.as_str())).collect();
        let gears: Vec<(&str, String)> = Gear::ALL
            .iter()
            .map(|gear| (gear.id(), format!("overload.gear.{}", gear.id())))
            .collect();
        let gears: Vec<(&str, &str)> = gears.iter().map(|(id, key)| (*id, key.as_str())).collect();
        vec![
            GameOption::new(Pace::OPTION, "overload.option.pace", &paces)
                .with_default(Pace::Normal.id()),
            GameOption::new(Gear::OPTION, "overload.option.gear", &gears),
        ]
    }

    /// The loadout of the gear chosen, lent from the box on.
    fn settings_with(&self, mut settings: Settings, choices: &[(String, String)]) -> Settings {
        let gear = Gear::of(options::choice(choices, Gear::OPTION));
        settings.loadout = Some(loadout(gear));
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.pace = Pace::of(ctx.option(Pace::OPTION));
        self.gear = Gear::of(ctx.option(Gear::OPTION));
        self.rng = common::Rng(terrain::seed() ^ ctx.now());
        self.level = 1;
        self.over = false;
        self.clear_crystals();
        let lent = loadout(self.gear);
        self.seats = players
            .iter()
            .enumerate()
            .map(|(index, &player)| {
                let (feet, yaw) = common::start(index, players.len());
                ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
                ctx.host.set_game_mode(player, GameMode::Adventure);
                ctx.host.lock_accessories(player, &lent);
                ctx.host.recharge_moves(player);
                Seat {
                    player,
                    runner: Runner::default(),
                    flash: None,
                }
            })
            .collect();
        self.refill(ctx, &[]);
        let welcome = match self.mode {
            Mode::Solo => "overload.chat.welcome.solo",
            Mode::Versus => "overload.chat.welcome.versus",
        };
        ctx.tell_all_lang(&lang(welcome, &[]));
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        if self.over {
            return;
        }
        let now = ctx.elapsed_ticks();
        let level = common::level(now);
        if level > self.level {
            self.level = level;
            let title = lang("overload.level_up", &[&level.to_string()]);
            let drain = lang(
                "overload.level_up.drain",
                &[&common::drain_factor(level, self.pace)],
            );
            for player in ctx.connected() {
                ctx.host.show_title_lang(player, &title, &drain);
            }
            client::play_sound("ui/boss_bar", vec3(common::STAGE), 1.0);
        }
        // the clocks, and the falls into the void
        for index in 0..self.seats.len() {
            if !self.in_play(ctx, index) {
                continue;
            }
            let player = self.seats[index].player;
            let Some(feet) = Self::feet(ctx, player) else {
                continue;
            };
            if feet[1] < FALL_Y {
                self.knock_out(ctx, index, Out::Fell);
                continue;
            }
            let clock = &mut self.seats[index].runner.clock;
            let before = clock.left_ms();
            if clock.tick(self.level, self.pace) {
                self.knock_out(ctx, index, Out::Overload);
                continue;
            }
            if let Some(second) = common::beep(before, clock.left_ms()) {
                // higher as it nears the end
                let pitch = 1.0 + (common::WARN_MS / 1000).saturating_sub(second) as f32 * 0.25;
                ctx.host.play_sound_for(player, "ui/click", 1.0, pitch);
            }
        }
        self.grab(ctx, now);
        if now.is_multiple_of(2) {
            for index in 0..self.seats.len() {
                if self.in_play(ctx, index) {
                    self.bar(ctx, index, now);
                }
            }
        }
        let left = (0..self.seats.len())
            .filter(|&index| self.in_play(ctx, index))
            .count();
        if common::decided(self.mode, left, now) {
            self.over = true;
        }
    }

    /// Nothing hurts in the arena; a player who dies anyway is out, as one who fell.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if let Some(index) = self.seat_of(player) {
            self.knock_out(ctx, index, Out::Fell);
        }
    }

    /// A player who left is out of the round, at the tick it left.
    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let now = ctx.elapsed_ticks();
        if let Some(seat) = self.seats.iter_mut().find(|seat| seat.player == player) {
            if !seat.runner.is_out() {
                seat.runner.out = Some((now, Out::Left));
            }
        }
        let left = (0..self.seats.len())
            .filter(|&index| self.in_play(ctx, index))
            .count();
        if common::decided(self.mode, left, now) {
            self.over = true;
        }
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.over
    }

    fn results(&self, _: &Ctx) -> Vec<Standing> {
        let runners: Vec<Runner> = self.seats.iter().map(|seat| seat.runner.clone()).collect();
        let placements = common::placements(&runners);
        let winners = common::winners(self.mode, &runners);
        self.seats
            .iter()
            .zip(placements.into_iter().zip(winners))
            .map(|(seat, (placement, won))| Standing {
                player: seat.player,
                placement,
                won,
                score: i64::try_from(seat.runner.score).unwrap_or(i64::MAX),
                time_ms: None,
            })
            .collect()
    }

    /// Alone, a run has no winner: it ends as the overload blows.
    fn verdict(&self, _: &Ctx, _: PlayerId) -> Option<Verdict> {
        (self.mode == Mode::Solo).then_some(Verdict::Over)
    }

    /// The points, and alone the medal they earn.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let score = u64::try_from(standing.score).unwrap_or(0);
        let stat = match (self.mode, common::medal(score)) {
            (Mode::Solo, Some(medal)) => medal.results_key().to_string(),
            _ => "overload.results.points".to_string(),
        };
        ResultLine {
            score: standing.score.to_string(),
            stat,
        }
    }

    /// The crystals grabbed, the overcharged ones, the best chain and the level reached, for the
    /// trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(seat) = self
            .seats
            .iter()
            .find(|seat| seat.player == standing.player)
        else {
            return Vec::new();
        };
        let runner = &seat.runner;
        let reached = common::level(runner.out.map_or(0, |(tick, _)| tick));
        vec![
            ("crystals".to_string(), i64::from(runner.crystals)),
            ("overcharged".to_string(), i64::from(runner.overcharged)),
            ("best_chain".to_string(), i64::from(runner.best_chain)),
            ("level".to_string(), i64::from(reached)),
        ]
    }

    /// Once the players chose to play again: the crystals go, and so do the title of the end of
    /// the run and the clock over the hotbar, which would otherwise stay their few seconds over
    /// the waiting room and the next intro (an empty title takes the one shown away).
    fn reset(&mut self, ctx: &mut Ctx) {
        for seat in &self.seats {
            ctx.host.action_bar(seat.player, "");
            ctx.host.show_title(seat.player, "", "");
        }
        self.clear_crystals();
        self.seats.clear();
        self.level = 1;
        self.over = false;
    }

    /// The player's own clock (red in its last seconds), or the time of the round for one out;
    /// alone its points, level and chain, together each player's points.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let now = ctx.elapsed_ticks();
        let mine = self
            .seat_of(viewer)
            .filter(|&index| self.in_play(ctx, index))
            .map(|index| &self.seats[index].runner);
        let clock = mine.map_or_else(|| common::minutes(now), |runner| runner.clock.text());
        let urgent = mine.is_some_and(|runner| runner.clock.urgent());
        let entries = match self.mode {
            Mode::Solo => {
                let runner = self.seats.first().map(|seat| &seat.runner);
                let score = runner.map_or(0, |runner| runner.score);
                let chain = runner.map_or(0, |runner| runner.chain_at(now));
                vec![
                    HudEntry {
                        label: "overload.hud.points".to_string(),
                        value: score.to_string(),
                        color: GOLD,
                        you: true,
                        out: false,
                    },
                    HudEntry {
                        label: "overload.hud.level".to_string(),
                        value: self.level.to_string(),
                        color: FROST,
                        you: false,
                        out: false,
                    },
                    HudEntry {
                        label: "overload.hud.chain".to_string(),
                        value: format!("x{chain}"),
                        color: FROST,
                        you: false,
                        out: false,
                    },
                ]
            }
            Mode::Versus => self
                .seats
                .iter()
                .enumerate()
                .take(MAX_ENTRIES)
                .map(|(index, seat)| HudEntry {
                    label: ctx.name(seat.player),
                    value: seat.runner.score.to_string(),
                    color: ctx.colour_of(seat.player),
                    you: seat.player == viewer,
                    out: !self.in_play(ctx, index),
                })
                .collect(),
        };
        Some(RoundHud {
            clock,
            urgent,
            entries,
            objective: "overload.hud.objective".to_string(),
        })
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .seats
            .iter()
            .map(|seat| Row {
                name: ctx.name(seat.player),
                runner: seat.runner.clone(),
            })
            .collect();
        common::sidebar(
            self.mode,
            self.level,
            self.pace,
            ctx.elapsed_ticks(),
            &rows,
            self.seat_of(viewer),
        )
    }
}

/// The loadout of `gear`, as items.
fn loadout(gear: Gear) -> Vec<ItemId> {
    common::loadout(gear).into_iter().map(item).collect()
}

rustcraft_modapi::gameplay!(MiniGame<Overload>);
