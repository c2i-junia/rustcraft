//! Vertigo's gameplay, as the pack's `gameplay.wasm`: a shard hunt of the kit of the mini-games
//! (`docs/MINIGAMES.md`), alone or up to eight, in the cube of `common` whose six faces are
//! floors.
//!
//! Shards of light are out on the faces of the cube and of the Prism, a few at once: each lights
//! the face under it and floats its worth over it. A player catches one by touching it: its
//! points, times the player's combo, and a new shard appears on another face, of another
//! gravity. A catch within `COMBO_SECS` of the last on a face of another gravity steps the
//! combo up (×1, ×2, ×3, ×5), one on the same gravity steps it down, a late one starts it over.
//! Now and then a spark comes out gold. With the option Surges, every `SURGE_SECS` a gravity is
//! overcharged (its shards worth double for `OVERCHARGE_SECS`) and an ember shard lights on the
//! Prism.
//!
//! The round lasts the option Time; the most points win. A player alone plays for a medal,
//! bronze to Braise, and its best for that length of round, kept with the player.

use common::{Combo, Dir, Kind, Medal, Rng, Row, Spot};
use rustcraft_minigame_kit::{
    loadouts, rule, Ctx, Game, GameOption, MiniGame, ResultLine, Settings, Standing,
    TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::Label;

/// The ids of the options of the rules: the length of the round, and the surges.
const TIME: &str = "time";
const SURGES: &str = "surges";

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn arr(at: Vec3) -> [f32; 3] {
    [at.x, at.y, at.z]
}

fn cell_region([x, y, z]: [i32; 3]) -> Region {
    let at = BlockPos { x, y, z };
    Region { min: at, max: at }
}

/// The id of the label of the shard `id`.
fn label_id(id: u32) -> String {
    format!("vertigo.shard.{id}")
}

/// A shard out.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Shard {
    id: u32,
    spot: Spot,
    kind: Kind,
}

/// A player of the round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Hunter {
    player: PlayerId,
    score: u32,
    shards: u32,
    combo: Combo,
}

/// The blocks the hunt lays: the faces as the worldgen laid them, and the lit faces under the
/// shards.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Things {
    floor: BlockId,
    ceiling: BlockId,
    skylight: BlockId,
    walls: [BlockId; 4],
    lane: BlockId,
    light: BlockId,
    prism: BlockId,
    tiles: [BlockId; 3],
}

impl Things {
    /// The block the worldgen laid in the face cell `at`.
    fn face(&self, [x, y, z]: [i32; 3]) -> BlockId {
        use common::Cell;
        match common::cell(x, y, z) {
            Cell::Floor => self.floor,
            Cell::Ceiling => self.ceiling,
            Cell::Skylight => self.skylight,
            Cell::Wall(dir) => common::WALL_DIRS
                .iter()
                .position(|&d| d == dir)
                .map_or(self.lane, |i| self.walls[i]),
            Cell::Lane | Cell::PrismEdge => self.lane,
            Cell::Light => self.light,
            Cell::Prism => self.prism,
            Cell::Air | Cell::Crystal(_) => AIR,
        }
    }

    fn tile(&self, kind: Kind) -> BlockId {
        self.tiles[match kind {
            Kind::Spark => 0,
            Kind::Gold => 1,
            Kind::Ember => 2,
        }]
    }
}

/// The state of the hunt.
#[derive(Serialize, Deserialize)]
struct Hunt {
    things: Things,
    /// The rules of the round: its minutes, and whether surges come.
    minutes: u32,
    surges: bool,
    /// Whether the round started with a player alone: it plays for a medal.
    alone: bool,
    hunters: Vec<Hunter>,
    shards: Vec<Shard>,
    next_id: u32,
    rng: Rng,
    /// The gravity a surge overcharged, until the tick given.
    overcharged: Option<(Dir, u64)>,
}

impl Hunt {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.hunters.iter().position(|h| h.player == player)
    }

    /// The centres of the players in the round, with their indices among the hunters.
    fn bodies(&self, ctx: &mut Ctx) -> Vec<(usize, [f32; 3])> {
        let mut bodies = Vec::new();
        for (index, hunter) in self.hunters.iter().enumerate() {
            if ctx.is_alive(hunter.player) {
                if let Some(at) = ctx.host.position(hunter.player) {
                    bodies.push((index, arr(at)));
                }
            }
        }
        bodies
    }

    fn overcharged_now(&self, now: u64) -> Option<Dir> {
        self.overcharged
            .filter(|&(_, until)| now < until)
            .map(|(dir, _)| dir)
    }

    /// Puts a shard of `kind` out on a free spot of another gravity than `avoid`, on the Prism
    /// for an ember shard: its face lit, its worth over it.
    fn spawn(&mut self, ctx: &mut Ctx, kind: Kind, avoid: Option<Dir>) {
        let spots: Vec<Spot> = common::spots()
            .into_iter()
            .filter(|spot| kind != Kind::Ember || spot.surface.on_prism())
            .collect();
        let taken: Vec<Spot> = self.shards.iter().map(|shard| shard.spot).collect();
        let players: Vec<[f32; 3]> = self.bodies(ctx).into_iter().map(|(_, at)| at).collect();
        let Some(spot) = common::pick_spot(&mut self.rng, &spots, &taken, avoid, &players) else {
            return;
        };
        let id = self.next_id;
        self.next_id += 1;
        ctx.host
            .fill(cell_region(spot.face()), self.things.tile(kind));
        let label = Label {
            pos: vec3(spot.centre()),
            text: client::lang("vertigo.shard.label", &[&kind.value().to_string()]),
            color: kind.colour(),
            size: if kind == Kind::Spark { 0.6 } else { 0.9 },
            max_distance: 96.0,
            subtitle: None,
        };
        scenery::set_label(&label_id(id), Some(&label));
        self.shards.push(Shard { id, spot, kind });
    }

    /// Takes the shard at `index` away: its face as it was, its label gone.
    fn remove(&mut self, ctx: &mut Ctx, index: usize) -> Shard {
        let shard = self.shards.remove(index);
        let face = shard.spot.face();
        ctx.host.fill(cell_region(face), self.things.face(face));
        scenery::set_label(&label_id(shard.id), None);
        shard
    }

    fn clear_shards(&mut self, ctx: &mut Ctx) {
        while !self.shards.is_empty() {
            self.remove(ctx, 0);
        }
    }

    /// A spark, now and then gold while no gold one is out.
    fn next_kind(&mut self) -> Kind {
        let gold_out = self.shards.iter().any(|s| s.kind == Kind::Gold);
        if !gold_out && self.rng.next_u64().is_multiple_of(common::GOLD_ODDS) {
            Kind::Gold
        } else {
            Kind::Spark
        }
    }

    /// Keeps the sparks and the gold shards out to their count.
    fn refill(&mut self, ctx: &mut Ctx, avoid: Option<Dir>) {
        let want = common::shard_count(self.hunters.len());
        while self.shards.iter().filter(|s| s.kind != Kind::Ember).count() < want {
            let before = self.shards.len();
            let kind = self.next_kind();
            self.spawn(ctx, kind, avoid);
            if self.shards.len() == before {
                break;
            }
        }
    }

    /// The hunter `index` caught the shard at `shard`: its points, its combo, the feedback.
    fn catch(&mut self, ctx: &mut Ctx, index: usize, shard: usize) {
        let now = ctx.now();
        let shard = self.remove(ctx, shard);
        let gravity = shard.spot.surface.gravity();
        let overcharged = self.overcharged_now(now) == Some(gravity);
        let hunter = &mut self.hunters[index];
        let before = hunter.combo.multiplier();
        let multiplier = hunter.combo.catch(gravity, now);
        let points = common::points(shard.kind, multiplier, overcharged);
        hunter.score += points;
        hunter.shards += 1;
        let player = hunter.player;
        let key = if overcharged {
            "vertigo.caught.overcharged"
        } else {
            "vertigo.caught"
        };
        let text = client::lang(key, &[&points.to_string(), &multiplier.to_string()]);
        ctx.host.action_bar_lang(player, &text);
        let step = common::MULTIPLIERS
            .iter()
            .position(|&m| m == multiplier)
            .unwrap_or(0);
        let (sound, pitch) = match shard.kind {
            Kind::Spark => ("player/orb1", 0.9 + 0.15 * step as f32),
            Kind::Gold => ("ui/achievement", 1.0),
            Kind::Ember => ("player/level_up", 1.0),
        };
        ctx.host.play_sound_for(player, sound, 1.0, pitch);
        if multiplier > before && multiplier == *common::MULTIPLIERS.last().unwrap_or(&1) {
            let title = client::lang("vertigo.combo.max", &[&multiplier.to_string()]);
            let subtitle = client::lang("vertigo.combo.max.rule", &[]);
            ctx.host.show_title_lang(player, &title, &subtitle);
        }
        if shard.kind != Kind::Spark && self.hunters.len() > 1 {
            let name = ctx.name(player);
            let key = if shard.kind == Kind::Gold {
                "vertigo.chat.gold"
            } else {
                "vertigo.chat.ember"
            };
            ctx.tell_all_lang(&client::lang(key, &[&name, &points.to_string()]));
        }
        if shard.kind != Kind::Ember {
            self.refill(ctx, Some(gravity));
        }
    }

    /// A surge: a gravity overcharged for a while, and an ember shard on the Prism.
    fn surge(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        let dir = Dir::ALL[self.rng.below(Dir::ALL.len())];
        self.overcharged = Some((dir, now + common::OVERCHARGE_SECS * TICKS_PER_SECOND));
        if let Some(index) = self.shards.iter().position(|s| s.kind == Kind::Ember) {
            self.remove(ctx, index);
        }
        self.spawn(ctx, Kind::Ember, None);
        let title = client::lang("vertigo.surge", &[]);
        let subtitle = client::lang("vertigo.surge.rule", &[dir.key()]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &subtitle);
            ctx.host.play_sound_for(player, "ui/boss_bar", 1.0, 1.0);
        }
    }

    /// The time is up: the shards go out, and a player alone is told its medal and its best.
    fn finish(&mut self, ctx: &mut Ctx) {
        self.clear_shards(ctx);
        self.overcharged = None;
        if !self.alone {
            return;
        }
        let Some(hunter) = self.hunters.first().cloned() else {
            return;
        };
        let player = hunter.player;
        let (new, best) = self.record(player, hunter.score);
        let best = best.to_string();
        let score = hunter.score.to_string();
        let title = match self.medal_of(hunter.score) {
            Some(medal) => client::lang("vertigo.medal.earned", &[medal.key()]),
            None => client::lang("vertigo.medal.none", &[]),
        };
        let subtitle = client::lang("vertigo.medal.score", &[&score]);
        ctx.host.show_title_lang(player, &title, &subtitle);
        let key = if new {
            "vertigo.chat.record"
        } else {
            "vertigo.chat.best"
        };
        ctx.host
            .tell_lang(player, &client::lang(key, &[&score, &best]));
    }

    /// The best of a player alone for this length of round, kept with the player
    /// (`players::data_set`) for the next rounds: whether this score is a new one, and the best.
    fn record(&self, player: PlayerId, score: u32) -> (bool, u32) {
        let key = format!("best.{}", self.minutes);
        let best = players::data_get(player, &key).and_then(|best| best.parse::<u32>().ok());
        match best {
            Some(best) if best >= score => (false, best),
            _ => {
                // refused only for a player gone: nothing to keep then
                let _ = players::data_set(player, &key, &score.to_string());
                (score > 0, score)
            }
        }
    }

    fn medal_of(&self, score: u32) -> Option<Medal> {
        common::medal(score, self.minutes)
    }
}

impl Game for Hunt {
    fn setup(_: &mut Registry) -> Self {
        // the shards and the faces alone: no fight, no hunger, no mob, no harm from a fall (a
        // drop from the ceiling is a way down), no day or weather; the moves of the body stay,
        // but those that leave the faces (wings, the grapple, the ziplines, the runes, the
        // climb)
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        // noon, for the light of the sky through the ceiling
        world::set_time_of_day(6000);
        Hunt {
            things: Things {
                floor: block(common::FLOOR_BLOCK),
                ceiling: block(common::CEILING_BLOCK),
                skylight: block(common::SKYLIGHT_BLOCK),
                walls: common::WALL_BLOCKS.map(block),
                lane: block(common::LANE_BLOCK),
                light: block(common::LIGHT_BLOCK),
                prism: block(common::PRISM_BLOCK),
                tiles: common::SHARD_BLOCKS.map(block),
            },
            minutes: common::MINUTES_DEFAULT,
            surges: false,
            alone: false,
            hunters: Vec::new(),
            shards: Vec::new(),
            next_id: 0,
            rng: Rng::new(world::now()),
            overcharged: None,
        }
    }

    fn settings(&self) -> Settings {
        let spawn = vec3(common::WAITING_SPAWN);
        let mut settings = Settings::new("vertigo.name", 1, 8, spawn);
        // The body's moves, lent and locked: the roll, the slide, the mantle and the wall-kick
        settings.loadout = Some(loadouts::BODY.map(item).to_vec());
        // a player lost in the cube comes back to the floor
        settings.return_compass = Some(item("compass"));
        settings.stage = vec3(common::MIDDLE);
        settings.stage_radius = 8.0;
        settings.intro_goal = "vertigo.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::CRYSTAL_BLOCK, "vertigo.intro.faces"),
            rule(common::SHARD_BLOCKS[0], "vertigo.intro.combo"),
            rule(common::LANE_BLOCK, "vertigo.intro.lanes"),
        ];
        settings
    }

    fn options(&self) -> Vec<GameOption> {
        let times = [
            ("2", "vertigo.option.time.2"),
            ("3", "vertigo.option.time.3"),
            ("5", "vertigo.option.time.5"),
        ];
        let surges = [
            ("off", "vertigo.option.surges.off"),
            ("on", "vertigo.option.surges.on"),
        ];
        vec![
            GameOption::new(TIME, "vertigo.option.time", &times)
                .with_default(&common::MINUTES_DEFAULT.to_string()),
            GameOption::new(SURGES, "vertigo.option.surges", &surges).with_default("off"),
        ]
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.minutes = common::minutes(ctx.option(TIME));
        self.surges = ctx.option(SURGES) == "on";
        self.overcharged = None;
        self.clear_shards(ctx);
        let players = ctx.alive();
        self.alone = players.len() == 1;
        self.rng = Rng::new(ctx.now() ^ (players.len() as u64) << 32);
        self.hunters = players
            .iter()
            .map(|&player| Hunter {
                player,
                score: 0,
                shards: 0,
                combo: Combo::default(),
            })
            .collect();
        for (index, &player) in players.iter().enumerate() {
            let (feet, yaw) = common::start(index, players.len());
            ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.set_spawn(player, Some(vec3(feet)));
            ctx.host.set_health(player, 20);
            ctx.host.set_hunger(player, 20);
        }
        let welcome = if self.alone {
            let bronze = Medal::Bronze.needs(self.minutes).to_string();
            client::lang("vertigo.chat.welcome_alone", &[&bronze])
        } else {
            client::lang("vertigo.chat.welcome", &[])
        };
        ctx.tell_all_lang(&welcome);
        self.refill(ctx, None);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        let elapsed = ctx.elapsed_ticks();
        if common::over(elapsed, self.minutes) {
            // the last tick of the round: the kit ends it after this one
            self.finish(ctx);
            return;
        }
        // a body out of the cube comes back to the floor
        for (index, at) in self.bodies(ctx) {
            if !common::inside(at) {
                let player = self.hunters[index].player;
                let (feet, yaw) = common::start(index, self.hunters.len());
                ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
                ctx.host
                    .action_bar_lang(player, &client::lang("vertigo.rescued", &[]));
            }
        }
        // the catches: each shard to the nearest player touching it
        let mut index = 0;
        while index < self.shards.len() {
            let bodies = self.bodies(ctx);
            let centres: Vec<[f32; 3]> = bodies.iter().map(|&(_, at)| at).collect();
            match common::catcher(&self.shards[index].spot, &centres) {
                Some(found) => self.catch(ctx, bodies[found].0, index),
                None => index += 1,
            }
        }
        // the combos that ran out
        for hunter in &mut self.hunters {
            if hunter.combo.expire(now) && ctx.is_alive(hunter.player) {
                ctx.host
                    .action_bar_lang(hunter.player, &client::lang("vertigo.combo.lost", &[]));
            }
        }
        if self.surges && common::surge_due(elapsed, self.minutes) {
            self.surge(ctx);
        }
        if self.overcharged.is_some() && self.overcharged_now(now).is_none() {
            self.overcharged = None;
        }
        // a player gone leaves its shards to the others; one come back finds them all
        self.refill(ctx, None);
    }

    /// Nobody dies in the cube; if one does all the same, it comes back on the floor.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        ctx.host.respawn(player);
    }

    fn return_point(&self, ctx: &Ctx, player: PlayerId) -> Option<Vec3> {
        let index = self.index_of(player).unwrap_or(0);
        let _ = ctx;
        Some(vec3(common::start(index, self.hunters.len().max(1)).0))
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        common::over(ctx.elapsed_ticks(), self.minutes)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let scores: Vec<u32> = self.hunters.iter().map(|h| h.score).collect();
        let places = common::placements(&scores);
        let _ = ctx;
        self.hunters
            .iter()
            .zip(places)
            .map(|(hunter, placement)| Standing {
                player: hunter.player,
                placement,
                won: common::won(placement, hunter.score, self.alone, self.minutes),
                score: i64::from(hunter.score),
                time_ms: None,
            })
            .collect()
    }

    /// The round begins again, or the players chose to play again: the shards go back, the
    /// scores are forgotten (the bests of those alone are kept).
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear_shards(ctx);
        self.hunters.clear();
        self.overcharged = None;
        self.alone = false;
    }

    /// The time left, red at its end, each player's points, and the viewer's combo.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let left = common::left_ticks(ctx.elapsed_ticks(), self.minutes);
        let mut order: Vec<usize> = (0..self.hunters.len()).collect();
        order.sort_by(|&a, &b| {
            self.hunters[b]
                .score
                .cmp(&self.hunters[a].score)
                .then(a.cmp(&b))
        });
        let entries = order
            .into_iter()
            .take(6)
            .map(|index| {
                let hunter = &self.hunters[index];
                HudEntry {
                    label: ctx.name(hunter.player),
                    value: hunter.score.to_string(),
                    color: ctx.colour_of(hunter.player),
                    you: hunter.player == viewer,
                    out: !ctx.is_alive(hunter.player),
                }
            })
            .collect();
        let multiplier = self
            .index_of(viewer)
            .map_or(1, |i| self.hunters[i].combo.multiplier());
        Some(RoundHud {
            clock: common::clock(left),
            urgent: left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: format!("vertigo.hud.combo.{multiplier}"),
        })
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .hunters
            .iter()
            .map(|hunter| Row {
                name: ctx.name(hunter.player),
                score: hunter.score,
                shards: hunter.shards,
            })
            .collect();
        let viewer = self
            .index_of(viewer)
            .filter(|_| ctx.is_alive(viewer))
            .map(|i| (i, self.hunters[i].combo.multiplier()));
        let left = common::left_ticks(ctx.elapsed_ticks(), self.minutes);
        common::sidebar(
            left,
            &rows,
            viewer,
            self.overcharged_now(ctx.now()),
            self.minutes,
        )
    }

    /// The points, and for a player alone its medal.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let score = u32::try_from(standing.score).unwrap_or(0);
        let stat = match self.alone.then(|| self.medal_of(score)).flatten() {
            Some(medal) => medal.key().to_string(),
            None => "vertigo.results.points".to_string(),
        };
        ResultLine {
            score: standing.score.to_string(),
            stat,
        }
    }

    /// The shards caught and the best combo, for the trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(hunter) = self.hunters.iter().find(|h| h.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("shards".to_string(), i64::from(hunter.shards)),
            ("best_combo".to_string(), i64::from(hunter.combo.best())),
        ]
    }
}

rustcraft_modapi::gameplay!(MiniGame<Hunt>);
