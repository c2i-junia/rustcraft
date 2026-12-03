//! Firebrand's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in rounds of its own. A duel with bows on a disk over the void, cut in
//! two by a line of void nobody may cross: each round the players start on their side with a bow
//! and no arrow, two arrows wait on the pad at the centre, and one arrow that hits takes its
//! target out of the round. The border closes in, a ring at a time, so that a round cannot
//! stall. Two players: Braise against Givre, the first to three rounds won takes the game; three,
//! each for themselves on three sides; four, two teams of two.
//!
//! One hit is enough because every player plays a round with a single point of health, and no
//! blow can reach across the line (`common::LINE_KEEP`). The arrows that miss stick in the field
//! and are picked up again where they landed; those lost to the void come back to the pad.

use common::{Mode, Panel, Row, FLOOR_Y, MAX_RADIUS};
use rustcraft_minigame_kit::hud::{GOLD, MAX_ENTRIES};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, COLOURS, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;

/// Where the sounds of the game are played from: over the pad, heard in the gallery too
/// (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: (FLOOR_Y + 3) as f32,
    z: 0.5,
};

/// How often a player held back from the line is told why, in ticks.
const LINE_TOLD_TICKS: u64 = 2 * TICKS_PER_SECOND;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The players stand at their places; the arrows come to the pad at the tick given.
    Ready(u64),
    /// The round runs.
    Running,
    /// A round is over; the next starts at the tick given.
    Between(u64),
    /// The game is decided: the round of the kit is over.
    Over,
}

/// A player of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Archer {
    player: PlayerId,
    side: usize,
    /// Its place among the players of its side, and how many they are.
    index: usize,
    of: usize,
    /// Out of this round: hit, fallen or gone.
    out: bool,
    /// The players it hit in the game.
    hits: u32,
    /// When it was last told it may not cross the line.
    line_told: u64,
}

/// The blocks the game lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    sides: [BlockId; 3],
    pad_loaded: BlockId,
    pad_empty: BlockId,
    warn: BlockId,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Firebrand {
    blocks: Blocks,
    bow: ItemId,
    arrow: ItemId,
    arrow_kind: MobKind,
    mode: Mode,
    step: Step,
    /// The round, 0 for the first, the rounds played, and the tick the arrows came at.
    round: u32,
    played: u32,
    round_start: u64,
    /// The rounds won by each side.
    wins: Vec<u32>,
    archers: Vec<Archer>,
    /// The radius of the field at the start of a round, now, and of the ring coloured red.
    start_radius: i32,
    radius: i32,
    warned: Option<i32>,
    /// The arrows on the pad, those held at the last tick, and since when the arrows in play
    /// are fewer than `common::ARROWS`.
    on_pad: u32,
    held: u32,
    short_since: Option<u64>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { x, y, z }
}

impl Firebrand {
    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    /// Whether the archer `index` is still in the round.
    fn standing(&self, ctx: &Ctx, index: usize) -> bool {
        let archer = &self.archers[index];
        !archer.out && ctx.is_alive(archer.player)
    }

    /// Whether each side still has a player in the round.
    fn sides_standing(&self, ctx: &Ctx) -> Vec<bool> {
        (0..self.mode.sides())
            .map(|side| {
                (0..self.archers.len())
                    .any(|i| self.archers[i].side == side && self.standing(ctx, i))
            })
            .collect()
    }

    /// The sides that still have a player in the game.
    fn sides_present(&self, ctx: &Ctx) -> Vec<bool> {
        (0..self.mode.sides())
            .map(|side| {
                self.archers
                    .iter()
                    .any(|a| a.side == side && ctx.is_alive(a.player))
            })
            .collect()
    }

    /// Lays the field of the game at `radius`, or takes it away (`None`), so that the arrows
    /// stuck in it fall to the void. The arena of the game is this and the pad: laying it again
    /// is all a round needs.
    fn lay_field(&self, radius: Option<i32>) {
        let sides = self.mode.sides();
        for x in -MAX_RADIUS..=MAX_RADIUS {
            for z in -MAX_RADIUS..=MAX_RADIUS {
                let block = match radius.map(|r| common::field(x, z, sides, r)) {
                    Some(common::Cell::Side(side)) => self.blocks.sides[side],
                    Some(common::Cell::Pad) => self.blocks.pad_empty,
                    _ => AIR,
                };
                world::set_block(pos(x, FLOOR_Y, z), block);
            }
        }
    }

    /// Shows whether arrows wait on the pad.
    fn show_pad(&self) {
        let block = if self.on_pad > 0 {
            self.blocks.pad_loaded
        } else {
            self.blocks.pad_empty
        };
        world::set_block(pos(0, FLOOR_Y, 0), block);
    }

    /// Puts every player of the game at its place for round `round`, a bow in hand and one
    /// point of health.
    fn begin_round(&mut self, ctx: &mut Ctx, round: u32) {
        self.round = round;
        self.radius = self.start_radius;
        self.warned = None;
        self.on_pad = 0;
        self.short_since = None;
        self.lay_field(Some(self.radius));
        let sides = self.mode.sides();
        let title = client::lang("firebrand.round", &[&(round + 1).to_string()]);
        for index in 0..self.archers.len() {
            let archer = &mut self.archers[index];
            let player = archer.player;
            if !ctx.is_alive(player) {
                archer.out = true;
                continue;
            }
            archer.out = false;
            let (feet, yaw) =
                common::start(archer.index, archer.of, archer.side, sides, self.radius);
            let side_key = match self.mode {
                Mode::Melee => "firebrand.you_free".to_string(),
                _ => format!(
                    "firebrand.you_{}",
                    common::SIDE_NAMES[archer.side].to_lowercase()
                ),
            };
            ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.clear_inventory(player);
            ctx.host.set_slot(player, 0, self.bow, 1);
            ctx.host.select_slot(player, 0);
            ctx.host.set_health(player, 1);
            ctx.host.set_hunger(player, 20);
            ctx.host
                .show_title_lang(player, &title, &client::lang(&side_key, &[]));
        }
        client::play_sound("ui/enchant", MIDDLE, 1.0);
        let ready = ctx.elapsed_ticks() + common::READY_SECS * TICKS_PER_SECOND;
        self.step = Step::Ready(ready);
        self.round_start = ready;
    }

    /// The arrows come to the pad: the round runs.
    fn go(&mut self, ctx: &mut Ctx) {
        self.step = Step::Running;
        self.on_pad = common::ARROWS;
        self.show_pad();
        let text = client::lang("firebrand.arrows", &[]);
        for player in ctx.connected() {
            ctx.host.show_title(player, "minigame.go", "");
            ctx.host.action_bar_lang(player, &text);
        }
        client::play_sound("ui/boss_bar", MIDDLE, 1.0);
    }

    /// `player` is out of the round: it watches the rest from the gallery. `title` says why,
    /// over `by`.
    fn knock_out(&mut self, ctx: &mut Ctx, player: PlayerId, title: &str, by: &str) {
        let Some(archer) = self.archers.iter_mut().find(|a| a.player == player) else {
            return;
        };
        if archer.out {
            return;
        }
        archer.out = true;
        ctx.host.clear_inventory(player);
        ctx.host.teleport(player, vec3(common::WAITING_SPAWN));
        ctx.host
            .show_title_lang(player, &client::lang(title, &[]), &client::lang(by, &[]));
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
    }

    /// Keeps each player in the round on its side of the line, and out of the void before the
    /// arrows come.
    fn hold(&mut self, ctx: &mut Ctx) {
        let sides = self.mode.sides();
        let now = ctx.elapsed_ticks();
        for index in 0..self.archers.len() {
            if !self.standing(ctx, index) {
                continue;
            }
            let archer = &self.archers[index];
            let player = archer.player;
            let Some(feet) = Self::feet(ctx, player) else {
                continue;
            };
            if common::fallen(feet) {
                if self.step == Step::Running {
                    self.knock_out(ctx, player, "firebrand.fell", "");
                } else {
                    let radius = self.radius;
                    let (at, yaw) =
                        common::start(archer.index, archer.of, archer.side, sides, radius);
                    ctx.host.teleport_facing(player, vec3(at), yaw, 0.0);
                }
                continue;
            }
            let p = common::rel(feet[0], feet[2]);
            let kept = common::keep_in_side(p, archer.side, sides);
            if (kept[0] - p[0]).abs() + (kept[1] - p[1]).abs() > 1e-3 {
                let to = [kept[0] + 0.5, feet[1], kept[1] + 0.5];
                ctx.host.teleport(player, vec3(to));
                if now >= archer.line_told + LINE_TOLD_TICKS {
                    self.archers[index].line_told = now;
                    ctx.host
                        .action_bar_lang(player, &client::lang("firebrand.line", &[]));
                }
            }
        }
    }

    /// Gives an arrow from the pad to a player near it with none, and puts back on the pad the
    /// arrows lost to the void once they were missing for `common::REDROP_SECS`.
    fn arrows(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        let mut held = 0;
        for index in 0..self.archers.len() {
            if !self.standing(ctx, index) {
                continue;
            }
            let player = self.archers[index].player;
            let count = players::count_item(player, self.arrow);
            if count == 0
                && self.on_pad > 0
                && Self::feet(ctx, player).is_some_and(common::near_pad)
            {
                self.on_pad -= 1;
                ctx.host.give_item(player, self.arrow, 1);
                ctx.host.play_sound_for(player, "bow/pickup", 1.0, 1.0);
                self.show_pad();
                held += 1;
            }
            held += count;
        }
        self.held = held;
        let around = Vec3 {
            x: 0.5,
            y: (FLOOR_Y + 1) as f32,
            z: 0.5,
        };
        let flying = mobs::count(self.arrow_kind, around, (MAX_RADIUS + 4) as f32);
        let missing = common::missing_arrows(held, flying, self.on_pad);
        if missing == 0 {
            self.short_since = None;
            return;
        }
        let since = *self.short_since.get_or_insert(now);
        if now >= since + common::REDROP_SECS * TICKS_PER_SECOND {
            self.short_since = None;
            self.on_pad += missing;
            self.show_pad();
            let text = client::lang("firebrand.arrow_back", &[]);
            for player in ctx.connected() {
                ctx.host.action_bar_lang(player, &text);
            }
            client::play_sound("bow/pickup", MIDDLE, 1.0);
        }
    }

    /// The border: warns of the ring about to go, colouring it red, then takes it away.
    fn border(&mut self, ctx: &mut Ctx) {
        let elapsed = ctx.elapsed_ticks().saturating_sub(self.round_start);
        if let Some(ring) = common::closing(self.start_radius, elapsed) {
            if self.warned != Some(ring) {
                self.warned = Some(ring);
                for x in -ring..=ring {
                    for z in -ring..=ring {
                        let at = pos(x, FLOOR_Y, z);
                        if common::in_ring(x, z, ring) && world::get_block(at) != AIR {
                            world::set_block(at, self.blocks.warn);
                        }
                    }
                }
                let secs = common::WARN_SECS.to_string();
                let text = client::lang("firebrand.border", &[&secs]);
                for player in ctx.connected() {
                    ctx.host.action_bar_lang(player, &text);
                }
                client::play_sound("weather/thunder_far1", MIDDLE, 1.0);
            }
        }
        let radius = common::radius_at(self.start_radius, elapsed);
        if radius < self.radius {
            for ring in radius + 1..=self.radius {
                for x in -ring..=ring {
                    for z in -ring..=ring {
                        if common::in_ring(x, z, ring) {
                            world::set_block(pos(x, FLOOR_Y, z), AIR);
                        }
                    }
                }
            }
            self.radius = radius;
            client::play_sound("break/stone1", MIDDLE, 1.0);
        }
    }

    /// The round is over: `winner` takes it, if a side does, and the next starts, unless the
    /// game is decided.
    fn end_round(&mut self, ctx: &mut Ctx, winner: Option<usize>) {
        self.played += 1;
        if let Some(side) = winner {
            self.wins[side] += 1;
        }
        // the field goes, and the arrows stuck in it with it, for the next round
        self.lay_field(None);
        let score = match self.mode {
            Mode::Melee => String::new(),
            _ => format!("{} - {}", self.wins[0], self.wins[1]),
        };
        let names: Vec<String> = self
            .archers
            .iter()
            .filter(|a| Some(a.side) == winner)
            .map(|a| ctx.name(a.player))
            .collect();
        let subtitle = match self.mode {
            Mode::Melee => names.join(", "),
            _ => score.clone(),
        };
        for archer in self.archers.clone() {
            let player = archer.player;
            if !ctx.is_alive(player) {
                continue;
            }
            ctx.host.clear_inventory(player);
            ctx.host.teleport(player, vec3(common::WAITING_SPAWN));
            ctx.host.set_health(player, 20);
        }
        for player in ctx.connected() {
            let side = self
                .archers
                .iter()
                .find(|a| a.player == player)
                .map(|a| a.side);
            let (title, sound) = match winner {
                None => ("firebrand.round_draw", "ui/click"),
                Some(won) if side == Some(won) => ("firebrand.round_won", "ui/victory"),
                Some(_) => ("firebrand.round_lost", "ui/refused"),
            };
            let subtitle = client::lang(&subtitle, &[]);
            ctx.host
                .show_title_lang(player, &client::lang(title, &[]), &subtitle);
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        }
        let round = self.round + 1;
        let line = match winner {
            Some(_) if self.mode == Mode::Melee => {
                format!("Round {round}: {} wins it", names.join(", "))
            }
            Some(side) => format!(
                "Round {round}: {} wins it ({score})",
                common::SIDE_NAMES[side % 2]
            ),
            None => format!("Round {round}: nobody wins it"),
        };
        ctx.tell_all(&line);
        let now = ctx.elapsed_ticks();
        self.step = if common::decided(self.played, &self.wins) {
            Step::Over
        } else {
            Step::Between(now + common::BETWEEN_SECS * TICKS_PER_SECOND)
        };
    }
}

impl Game for Firebrand {
    fn setup(_: &mut Registry) -> Self {
        // the arrows hurt; nothing else does, and nothing heals
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("natural_regen", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        Firebrand {
            blocks: Blocks {
                sides: common::SIDE_BLOCKS.map(block),
                pad_loaded: block(common::PAD_LOADED_BLOCK),
                pad_empty: block(common::PAD_EMPTY_BLOCK),
                warn: block(common::WARN_BLOCK),
            },
            bow: item("bow"),
            arrow: item("arrow"),
            arrow_kind: mob("arrow"),
            mode: Mode::Duel,
            step: Step::Over,
            round: 0,
            played: 0,
            round_start: 0,
            wins: Vec::new(),
            archers: Vec::new(),
            start_radius: MAX_RADIUS,
            radius: MAX_RADIUS,
            warned: None,
            on_pad: 0,
            held: 0,
            short_since: None,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("firebrand.name", 2, 4, vec3(common::WAITING_SPAWN));
        settings.stage = MIDDLE;
        settings.stage_radius = (MAX_RADIUS + 2) as f32;
        settings.replay_secs = 3;
        settings.intro_goal = "firebrand.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::PAD_LOADED_BLOCK, "firebrand.intro.pad"),
            rule(common::SIDE_BLOCKS[0], "firebrand.intro.line"),
            rule(common::WARN_BLOCK, "firebrand.intro.border"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.played = 0;
        self.wins = vec![0; self.mode.sides()];
        self.start_radius = common::start_radius(players.len());
        let sides: Vec<usize> = (0..players.len()).map(|i| self.mode.side_of(i)).collect();
        self.archers = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Archer {
                player,
                side: sides[i],
                index: sides[..i].iter().filter(|&&s| s == sides[i]).count(),
                of: sides.iter().filter(|&&s| s == sides[i]).count(),
                out: false,
                hits: 0,
                line_told: 0,
            })
            .collect();
        for archer in &self.archers {
            ctx.host
                .set_spawn(archer.player, Some(vec3(common::WAITING_SPAWN)));
            if self.mode == Mode::Teams {
                ctx.host
                    .set_team(archer.player, Some(common::SIDE_NAMES[archer.side]));
            }
        }
        ctx.tell_all(match self.mode {
            Mode::Duel => "Braise against Givre: take an arrow from the pad, one hit wins the round. First to 3",
            Mode::Melee => "Each for themselves: take an arrow from the pad, one hit puts out. First to 3 rounds",
            Mode::Teams => "Braise against Givre, two by two: one hit puts out. First team to 3 rounds",
        });
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        match self.step {
            Step::Ready(until) => {
                self.hold(ctx);
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now >= until {
                    self.go(ctx);
                }
            }
            Step::Running => {
                self.hold(ctx);
                self.arrows(ctx);
                self.border(ctx);
                let standing = self.sides_standing(ctx);
                let elapsed = now.saturating_sub(self.round_start);
                if common::round_over(&standing) {
                    self.end_round(ctx, common::round_winner(&standing));
                } else if elapsed >= common::ROUND_CAP_SECS * TICKS_PER_SECOND {
                    self.end_round(ctx, None);
                }
            }
            Step::Between(until) if now >= until => {
                // a side whose players all left ends the game
                if self.sides_present(ctx).iter().filter(|&&p| p).count() >= 2 {
                    self.begin_round(ctx, self.round + 1);
                }
            }
            _ => {}
        }
    }

    /// An arrow took `player` out of the round: its shooter scores a hit. The player comes back
    /// at once, in the gallery, its spawn.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let by = killer.map(|k| ctx.name(k)).unwrap_or_default();
        if let Some(shooter) = killer.and_then(|k| self.archers.iter_mut().find(|a| a.player == k))
        {
            shooter.hits += 1;
            let name = ctx.name(player);
            ctx.host
                .play_sound_for(shooter.player, "bow/hit_player", 1.0, 1.0);
            ctx.host
                .action_bar_lang(shooter.player, &client::lang("firebrand.hit", &[&name]));
        }
        if matches!(self.step, Step::Ready(_) | Step::Running) {
            self.knock_out(ctx, player, "firebrand.shot", &by);
        }
        ctx.host.clear_inventory(player);
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        ctx.host.clear_inventory(player);
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.set_health(player, 20);
        ctx.host.teleport(player, vec3(common::WAITING_SPAWN));
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || self.sides_present(ctx).iter().filter(|&&p| p).count() < 2
    }

    /// An archer out of the round watches it from the gallery, its camera following one still
    /// in it.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        match self.archers.iter().position(|a| a.player == player) {
            Some(index) => self.standing(ctx, index),
            None => ctx.is_alive(player),
        }
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose players all left ranks after those still there
        let present = self.sides_present(ctx);
        let keys: Vec<u32> = self
            .wins
            .iter()
            .zip(&present)
            .map(|(&wins, &here)| wins + if here { common::MAX_ROUNDS + 1 } else { 0 })
            .collect();
        let places = common::placements(&keys);
        self.archers
            .iter()
            .map(|archer| Standing {
                player: archer.player,
                placement: places[archer.side],
                won: common::won(places[archer.side], &places),
                score: i64::from(self.wins[archer.side]),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the field of two is laid whole again, as the worldgen
    /// laid it, and the game forgets its archers; `on_start` sets the rest again.
    fn reset(&mut self, _: &mut Ctx) {
        self.mode = Mode::Duel;
        self.lay_field(Some(MAX_RADIUS));
        self.archers.clear();
        self.step = Step::Over;
    }

    /// The time of the round, red while the border closes in, and the rounds won: of Braise and
    /// Givre, or of each archer for themselves.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let colour = |side: usize| match side {
            0 | 1 => COLOURS[side],
            _ => GOLD,
        };
        let wins = |side: usize| format!("{}/{}", self.wins[side], common::WINS_NEEDED);
        let mine = self
            .archers
            .iter()
            .find(|a| a.player == viewer)
            .map(|a| a.side);
        let entries = match self.mode {
            Mode::Melee => self
                .archers
                .iter()
                .take(MAX_ENTRIES)
                .map(|archer| HudEntry {
                    label: ctx.name(archer.player),
                    value: wins(archer.side),
                    color: colour(archer.side),
                    you: archer.player == viewer,
                    out: archer.out || !ctx.is_alive(archer.player),
                })
                .collect(),
            Mode::Duel | Mode::Teams => (0..2)
                .map(|side| HudEntry {
                    label: common::SIDE_NAMES[side].to_string(),
                    value: wins(side),
                    color: colour(side),
                    you: mine == Some(side),
                    out: !self
                        .archers
                        .iter()
                        .any(|a| a.side == side && !a.out && ctx.is_alive(a.player)),
                })
                .collect(),
        };
        let live = match self.step {
            Step::Running => ctx.elapsed_ticks().saturating_sub(self.round_start),
            _ => 0,
        };
        let objective = match self.mode {
            Mode::Melee => "firebrand.hud.melee",
            Mode::Duel | Mode::Teams => "firebrand.hud.sides",
        };
        Some(RoundHud {
            clock: clock(live),
            urgent: self.step == Step::Running
                && common::closing(self.start_radius, live).is_some(),
            entries,
            objective: objective.to_string(),
        })
    }

    /// A game won without a round lost (`flawless`), for the trophies of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let side = self
            .archers
            .iter()
            .find(|archer| archer.player == standing.player)
            .map(|archer| archer.side);
        let flawless = standing.won
            && self
                .wins
                .iter()
                .enumerate()
                .all(|(other, &wins)| Some(other) == side || wins == 0);
        vec![("flawless".to_string(), i64::from(flawless))]
    }

    /// The rounds won by the archer's side.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "firebrand.results.rounds".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let elapsed = ctx.elapsed_ticks().saturating_sub(self.round_start);
        let panel = Panel {
            round: self.round,
            wins: self.wins.clone(),
            on_pad: self.on_pad,
            held: self.held,
            radius: self.radius,
            closing: self.step == Step::Running
                && common::closing(self.start_radius, elapsed).is_some(),
        };
        let rows: Vec<Row> = self
            .archers
            .iter()
            .map(|archer| Row {
                name: ctx.name(archer.player),
                side: archer.side,
                out: archer.out || !ctx.is_alive(archer.player),
                hits: archer.hits,
            })
            .collect();
        let viewer = self
            .archers
            .iter()
            .position(|a| a.player == viewer)
            .filter(|_| ctx.is_alive(viewer));
        common::sidebar(self.mode, &panel, &rows, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Firebrand>);
