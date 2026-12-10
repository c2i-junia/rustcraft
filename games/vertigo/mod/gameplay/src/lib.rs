//! Vertigo's gameplay, as the pack's `gameplay.wasm`: a shard hunt of the kit of the mini-games
//! (`docs/MINIGAMES.md`), alone or up to eight, in the cube of `common` whose six faces are
//! floors.
//!
//! Shards of light are out on the faces of the cube and of the Prism: one for a player alone,
//! who sees where the next will come, a few with others. Each lights the face under it, lies in
//! a film of light and floats its worth over it. A player catches one by touching it, even
//! flung past it: its points, times the player's combo, and the next comes a few seconds away
//! on a face of another gravity. A catch within `COMBO_SECS` of the last on a face of another
//! gravity steps the combo up (×1, ×2, ×3, ×5), one on the same gravity holds it; past the
//! window, it drops a step, and again each window after. A bar at the top shows the window
//! running out; from ×3 the player runs faster. Now and then a spark comes out gold. With the
//! option Surges, every `SURGE_SECS` a gravity is overcharged (its shards worth double for
//! `OVERCHARGE_SECS`) and an ember shard lights on the Prism.
//!
//! Each player holds a leap feather, its pulser: a right click flings it where it looks, off its
//! face and across the void into another field. It recharges in a couple of seconds, at once on
//! a catch. The mod (`Vertigo`) hands those clicks to the hunt, and the rest to the kit.
//!
//! The round lasts the option Time; the most points win. A player alone plays for a medal,
//! bronze to Braise, and its best for that length of round, kept with the player.

use common::{Combo, Dir, Kind, Medal, Rng, Row, Spot};
use rustcraft_minigame_kit::{
    loadouts, rule, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine, Settings,
    Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{BossBar, BossColour, HudEntry, RoundHud, Verdict};
use rustcraft_modapi::network::{Credit, LoadedGhost, QueueOutcome, SavedGhost};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::{FilmStyle, Label, PortalFilm};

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

/// The ids of the scenery of the shard `id`: its worth, the film of light under it, and the
/// glimpse of the shard that follows it.
fn label_id(id: u32) -> String {
    format!("vertigo.shard.{id}")
}

fn halo_id(id: u32) -> String {
    format!("vertigo.halo.{id}")
}

fn next_id(id: u32) -> String {
    format!("vertigo.next.{id}")
}

/// A shard out, and where the one after it comes, with what it will be.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Shard {
    id: u32,
    spot: Spot,
    kind: Kind,
    next: Option<(Spot, Kind)>,
}

/// A player of the round: its points, its combo, its gravity as the crystals give it, and where
/// its body was at the last tick.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Hunter {
    player: PlayerId,
    score: u32,
    shards: u32,
    combo: Combo,
    gravity: Dir,
    last_at: Option<[f32; 3]>,
}

impl Hunter {
    fn new(player: PlayerId) -> Self {
        Hunter {
            player,
            score: 0,
            shards: 0,
            combo: Combo::default(),
            gravity: Dir::Down,
            last_at: None,
        }
    }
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
    /// The pulser each player holds.
    feather: ItemId,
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

    /// The spots of the shards out and of those that follow them: no new one lands there.
    fn taken(&self) -> Vec<Spot> {
        self.shards
            .iter()
            .flat_map(|shard| std::iter::once(shard.spot).chain(shard.next.map(|(spot, _)| spot)))
            .collect()
    }

    /// Puts a shard of `kind` out at `spot`: its face lit, its film, its worth over it; and,
    /// but for an ember shard, where the next comes.
    fn put(&mut self, ctx: &mut Ctx, spot: Spot, kind: Kind) {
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
        let (min, max) = common::halo(&spot);
        let film = PortalFilm {
            min: vec3(min),
            max: vec3(max),
            color: kind.colour(),
            style: match kind {
                Kind::Spark => FilmStyle::Frost,
                Kind::Gold => FilmStyle::Gold,
                Kind::Ember => FilmStyle::Ember,
            },
        };
        scenery::set_portal_film(&halo_id(id), Some(film));
        self.shards.push(Shard {
            id,
            spot,
            kind,
            next: None,
        });
        if kind != Kind::Ember {
            self.plan_next(self.shards.len() - 1);
        }
    }

    /// Chooses where the shard after the one at `index` comes, and what it is: a few seconds
    /// away on a face of another gravity. A player alone sees it, dim.
    fn plan_next(&mut self, index: usize) {
        let from = self.shards[index].spot;
        let taken = self.taken();
        let spots = common::spots();
        let next = common::pick_next(
            &mut self.rng,
            &spots,
            from.centre(),
            Some(from.surface.gravity()),
            &taken,
        );
        let kind = self.next_kind();
        let shard = &mut self.shards[index];
        shard.next = next.map(|spot| (spot, kind));
        if let (Some(spot), true) = (next, self.alone) {
            let label = Label {
                pos: vec3(spot.centre()),
                text: client::lang("vertigo.shard.next", &[&kind.value().to_string()]),
                color: common::NEXT_COLOUR,
                size: 0.45,
                max_distance: 64.0,
                subtitle: None,
            };
            scenery::set_label(&next_id(shard.id), Some(&label));
        }
    }

    /// Puts a shard of `kind` out on a free spot of another gravity than `avoid`, away from the
    /// players, on the Prism for an ember shard.
    fn spawn(&mut self, ctx: &mut Ctx, kind: Kind, avoid: Option<Dir>) {
        let spots: Vec<Spot> = common::spots()
            .into_iter()
            .filter(|spot| kind != Kind::Ember || spot.surface.on_prism())
            .collect();
        let taken = self.taken();
        let players: Vec<[f32; 3]> = self.bodies(ctx).into_iter().map(|(_, at)| at).collect();
        if let Some(spot) = common::pick_spot(&mut self.rng, &spots, &taken, avoid, &players) {
            self.put(ctx, spot, kind);
        }
    }

    /// Takes the shard at `index` away: its face as it was, its worth, film and glimpse gone.
    fn remove(&mut self, ctx: &mut Ctx, index: usize) -> Shard {
        let shard = self.shards.remove(index);
        let face = shard.spot.face();
        ctx.host.fill(cell_region(face), self.things.face(face));
        scenery::set_label(&label_id(shard.id), None);
        scenery::set_portal_film(&halo_id(shard.id), None);
        scenery::set_label(&next_id(shard.id), None);
        shard
    }

    fn clear_shards(&mut self, ctx: &mut Ctx) {
        while !self.shards.is_empty() {
            self.remove(ctx, 0);
        }
    }

    /// A spark, now and then gold while no gold one is out or to come.
    fn next_kind(&mut self) -> Kind {
        let gold_out = self
            .shards
            .iter()
            .any(|s| s.kind == Kind::Gold || s.next.is_some_and(|(_, kind)| kind == Kind::Gold));
        if !gold_out && self.rng.next_u64().is_multiple_of(common::GOLD_ODDS) {
            Kind::Gold
        } else {
            Kind::Spark
        }
    }

    /// Keeps the sparks and the gold shards out to their count: for a player alone, a few
    /// seconds from it on a face of another gravity than its own; with others, anywhere away
    /// from them.
    fn refill(&mut self, ctx: &mut Ctx) {
        let want = common::shard_count(self.hunters.len());
        while self.shards.iter().filter(|s| s.kind != Kind::Ember).count() < want {
            let before = self.shards.len();
            let kind = self.next_kind();
            let alone = self
                .bodies(ctx)
                .first()
                .filter(|_| self.alone)
                .map(|&(index, at)| (at, self.hunters[index].gravity));
            match alone {
                Some((at, gravity)) => {
                    let spots = common::spots();
                    let taken = self.taken();
                    let next = common::pick_next(&mut self.rng, &spots, at, Some(gravity), &taken);
                    if let Some(spot) = next {
                        self.put(ctx, spot, kind);
                    }
                }
                None => self.spawn(ctx, kind, None),
            }
            if self.shards.len() == before {
                break;
            }
        }
    }

    /// The hunter `index` caught the shard at `shard`: its points, its combo, its pulser
    /// recharged, the feedback, and the shard that follows.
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
        ctx.host.set_cooldown(player, self.feather, 0);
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
        // the combo in the legs: faster from the third step, faster still at the top
        if step >= 2 {
            let level = if step + 1 == common::MULTIPLIERS.len() {
                2
            } else {
                1
            };
            let ticks = (common::COMBO_SECS * TICKS_PER_SECOND) as u32;
            ctx.host.add_effect(player, Effect::Swiftness, level, ticks);
        }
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
        if shard.kind == Kind::Ember {
            return;
        }
        // the one it showed, unless another shard took its place meanwhile
        let free = |spot: &Spot| self.shards.iter().all(|s| s.spot.cell != spot.cell);
        let next = shard.next.filter(|(spot, _)| free(spot)).or_else(|| {
            let spots = common::spots();
            let taken = self.taken();
            let from = shard.spot.centre();
            common::pick_next(&mut self.rng, &spots, from, Some(gravity), &taken)
                .map(|spot| (spot, Kind::Spark))
        });
        if let Some((spot, kind)) = next {
            self.put(ctx, spot, kind);
        }
    }

    /// The compass took `player` back to its start (`Game::return_point`): there it faces the
    /// cube as at the start of the round, not where it looked on the face it left (which, kept
    /// as the floor's gravity comes back, is mostly the floor or the ceiling), under the
    /// floor's gravity.
    fn returned(&mut self, host: &mut dyn Host, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let (feet, yaw) = common::start(index, self.hunters.len());
        host.teleport_facing(player, vec3(feet), yaw, 0.0);
        let hunter = &mut self.hunters[index];
        hunter.gravity = Dir::Down;
        hunter.last_at = None;
    }

    /// The pulser of `player`: flung off its face toward where it looks, aimed to get there, and
    /// its feather recharging.
    fn pulse(&mut self, host: &mut dyn Host, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let (Some(look), Some(centre)) = (host.look(player), host.position(player)) else {
            return;
        };
        let gravity = self.hunters[index].gravity;
        let velocity = common::aimed_pulse(arr(centre), arr(look), gravity);
        host.launch(player, vec3(velocity));
        host.set_cooldown(player, self.feather, common::PULSE_COOLDOWN_TICKS);
        host.play_sound_for(player, "signal/ejector", 1.0, 1.3);
    }

    /// The bar of the combo of each hunter: its multiplier over the window running out, none
    /// once it ran out.
    fn combo_bars(&self, ctx: &mut Ctx) {
        let now = ctx.now();
        let window = (common::COMBO_SECS * TICKS_PER_SECOND) as f32;
        for hunter in &self.hunters {
            let bar = hunter.combo.window_left(now).map(|left| {
                let step = hunter.combo.step();
                BossBar {
                    title: client::lang(
                        "vertigo.combo.bar",
                        &[&hunter.combo.multiplier().to_string()],
                    ),
                    // in twentieths: sent when it changes, a few times a second
                    fraction: (left as f32 / window * 20.0).ceil() / 20.0,
                    colour: match step {
                        0 | 1 => BossColour::Neutral,
                        2 => BossColour::Givre,
                        _ => BossColour::Braise,
                    },
                    music: false,
                }
            });
            ctx.host.set_boss_bar(hunter.player, bar.as_ref());
        }
    }

    fn clear_bars(&self, ctx: &mut Ctx) {
        for hunter in &self.hunters {
            ctx.host.set_boss_bar(hunter.player, None);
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
        self.clear_bars(ctx);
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
            feather: item(common::PULSE_ITEM),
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
            rule(common::PULSE_ITEM, "vertigo.intro.pulse"),
            rule(common::SHARD_BLOCKS[0], "vertigo.intro.combo"),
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
        self.hunters = players.iter().map(|&player| Hunter::new(player)).collect();
        for (index, &player) in players.iter().enumerate() {
            let (feet, yaw) = common::start(index, players.len());
            ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.set_spawn(player, Some(vec3(feet)));
            ctx.host.set_health(player, 20);
            ctx.host.set_hunger(player, 20);
            ctx.host.set_slot(player, 0, self.feather, 1);
            ctx.host.select_slot(player, 0);
        }
        let welcome = if self.alone {
            let bronze = Medal::Bronze.needs(self.minutes).to_string();
            client::lang("vertigo.chat.welcome_alone", &[&bronze])
        } else {
            client::lang("vertigo.chat.welcome", &[])
        };
        ctx.tell_all_lang(&welcome);
        self.refill(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        let elapsed = ctx.elapsed_ticks();
        if common::over(elapsed, self.minutes) {
            // the last tick of the round: the kit ends it after this one
            self.finish(ctx);
            return;
        }
        // a body out of the cube comes back to the floor; the others take the gravity the
        // crystals give where they are, as the engine does
        for (index, at) in self.bodies(ctx) {
            let hunter = &mut self.hunters[index];
            if common::inside(at) {
                hunter.gravity = common::gravity_of(at, hunter.gravity);
                continue;
            }
            let player = hunter.player;
            hunter.gravity = Dir::Down;
            hunter.last_at = None;
            let (feet, yaw) = common::start(index, self.hunters.len());
            ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            ctx.host
                .action_bar_lang(player, &client::lang("vertigo.rescued", &[]));
        }
        // the catches: each shard to the nearest player whose way this tick passed by it
        let bodies = self.bodies(ctx);
        let paths: Vec<([f32; 3], [f32; 3])> = bodies
            .iter()
            .map(|&(index, at)| common::path(self.hunters[index].last_at, at))
            .collect();
        let mut index = 0;
        while index < self.shards.len() {
            match common::catcher(&self.shards[index].spot, &paths) {
                Some(found) => self.catch(ctx, bodies[found].0, index),
                None => index += 1,
            }
        }
        for &(index, at) in &bodies {
            self.hunters[index].last_at = Some(at);
        }
        // the combos that dropped a step
        for hunter in &mut self.hunters {
            if hunter.combo.expire(now) && ctx.is_alive(hunter.player) {
                let multiplier = hunter.combo.multiplier().to_string();
                ctx.host.action_bar_lang(
                    hunter.player,
                    &client::lang("vertigo.combo.down", &[&multiplier]),
                );
                ctx.host.play_sound_for(hunter.player, "ui/click", 1.0, 0.6);
            }
        }
        self.combo_bars(ctx);
        if self.surges && common::surge_due(elapsed, self.minutes) {
            self.surge(ctx);
        }
        if self.overcharged.is_some() && self.overcharged_now(now).is_none() {
            self.overcharged = None;
        }
        // a player gone leaves its shards to the others; one come back finds them all
        self.refill(ctx);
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
        self.clear_bars(ctx);
        self.hunters.clear();
        self.overcharged = None;
        self.alone = false;
    }

    /// The time left, red at its end, each player's points, and the face of the shard nearest
    /// the viewer.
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
        let at = ctx.host.position(viewer).map(arr);
        let nearest = self.shards.iter().min_by(|a, b| {
            let d = |s: &Shard| at.map_or(0.0, |at| common::distance(s.spot.centre(), at));
            d(a).total_cmp(&d(b))
        });
        let objective = nearest.map_or("vertigo.hud.hunt", |s| s.spot.surface.hud_key());
        Some(RoundHud {
            clock: common::clock(left),
            urgent: left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: objective.to_string(),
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

    /// Alone, a medal is a victory and none a defeat, not the kit's draw of a round nobody won;
    /// a hunt of several keeps the kit's verdict.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        if !self.alone {
            return None;
        }
        let standing = self.results(ctx).into_iter().find(|s| s.player == viewer)?;
        Some(if standing.won {
            Verdict::Victory
        } else {
            Verdict::Defeat
        })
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

/// The mod: the kit's round of `Hunt`, with the clicks of the leap feather handed to it.
struct Vertigo {
    kit: MiniGame<Hunt>,
    feather: ItemId,
}

impl Gameplay for Vertigo {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Hunt> as Gameplay>::init(reg);
        let feather = item(common::PULSE_ITEM);
        reg.on_use_item(feather);
        Vertigo { kit, feather }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        if event.item != self.feather {
            // the kit's compass of return: a player it moved is turned to the cube
            let before = ModHost.position(event.player);
            Gameplay::use_item(&mut self.kit, event);
            if self.kit.phase() == Phase::Playing && ModHost.position(event.player) != before {
                self.kit.game_mut().returned(&mut ModHost, event.player);
            }
            return;
        }
        let playing = self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing {
            self.kit.game_mut().pulse(&mut ModHost, event.player);
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        Gameplay::command(&mut self.kit, name, args, player)
    }

    fn chat(&mut self, player: PlayerId, message: &str) {
        Gameplay::chat(&mut self.kit, player, message);
    }

    fn tick(&mut self, now: u64) {
        Gameplay::tick(&mut self.kit, now);
    }

    fn player_joined(&mut self, player: PlayerId) {
        Gameplay::player_joined(&mut self.kit, player);
    }

    fn player_left(&mut self, player: PlayerId) {
        Gameplay::player_left(&mut self.kit, player);
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        Gameplay::player_died(&mut self.kit, player, killer);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        Gameplay::player_respawned(&mut self.kit, player);
    }

    fn block_broken(&mut self, event: BlockEvent) {
        Gameplay::block_broken(&mut self.kit, event);
    }

    fn block_placed(&mut self, event: BlockEvent) {
        Gameplay::block_placed(&mut self.kit, event);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        Gameplay::queue_result(&mut self.kit, player, outcome);
    }

    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn ghost_saved(&mut self, course: &str, account: &str, saved: Result<SavedGhost, String>) {
        Gameplay::ghost_saved(&mut self.kit, course, account, saved);
    }

    fn ghost_loaded(&mut self, request: u64, ghost: Result<Option<LoadedGhost>, String>) {
        Gameplay::ghost_loaded(&mut self.kit, request, ghost);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(Vertigo);
