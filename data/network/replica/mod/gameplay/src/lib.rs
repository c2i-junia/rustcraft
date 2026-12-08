//! Replica's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in five rounds of its own. At each, the same model of coloured wool
//! stands before every plot: the players look at it for `LOOK_SECS`, then copy it on the grey pad
//! of their plot with the wool they are given (what the model takes, and one more of each
//! colour), in survival, until their time runs out. A copy is scored cell by cell (`common::compare`):
//! its accuracy, and for a perfect one, which ends its player's round at once, a bonus for the
//! time left; the others then have `HURRY_SECS` at most. The plots are cleared and the next, harder model shows; after the fifth, the best
//! total wins.
//!
//! The kit has no protection of blocks: a block put anywhere but on its player's own pad, while
//! it builds, is taken away and given back, and a block broken elsewhere is put back
//! (`on_block_placed`, `on_block_broken`). With the rule `item_drops` off, a block broken on the
//! pad drops nothing: the game gives it back.
//!
//! Everyone walks where it likes, onto the models and the others' plots too, and nobody is ever
//! stuck (`unstick`): a player who fell off the plots, or who stays walled in, whatever walls it,
//! is taken back onto its plot.

mod bots;

use common::{Colour, Plot, Row, Stage, Tally, MODELS, ROUNDS};
use rustcraft_minigame_kit::hud::MAX_ENTRIES;
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;

/// The seconds left to build from which the clock of the bar shows red.
const URGENT_SECS: u64 = 10;
/// The ticks the feedback of a block stays in the action bar before the clock comes back.
const FEEDBACK_TICKS: u64 = 30;
/// How often a player is looked at for walls all around it, in ticks.
const WALLED_CHECK_TICKS: u64 = 10;
/// Where the sounds of the round are played from: over the plots, heard by every player
/// (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: (common::FLOOR_Y + 3) as f32,
    z: common::BUILD_Z as f32,
};

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The model shows; nobody builds yet.
    Look,
    /// The players build.
    Build,
    /// The scores of the round show.
    Scores,
    /// The fifth round is scored: the round of the kit is over.
    Over,
}

/// A player of the round and its plot.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Builder {
    player: PlayerId,
    plot: usize,
    /// Its copy of this round against the model: correct, wrong, missing, extra.
    tally: [u32; 4],
    /// Its points of the rounds scored, and of this one once its copy is perfect.
    total: u32,
    /// The seconds that were left when its copy became perfect, this round.
    finished: Option<u64>,
    /// Its perfect copies of the game.
    #[serde(default)]
    perfect: u32,
    /// The tick of the round until which its action bar shows the feedback of a block.
    feedback_until: u64,
    /// The tick of the round since which it is walled in (`common::walled_in`), if it is.
    #[serde(default)]
    walled_since: Option<u64>,
}

impl Builder {
    fn tally(&self) -> Tally {
        let [correct, wrong, missing, extra] = self.tally;
        Tally {
            correct,
            wrong,
            missing,
            extra,
        }
    }

    fn set_tally(&mut self, tally: Tally) {
        self.tally = [tally.correct, tally.wrong, tally.missing, tally.extra];
    }

    fn plot(&self) -> Plot {
        Plot(self.plot)
    }
}

/// The state of the round.
#[derive(Serialize, Deserialize)]
struct Replica {
    /// The wool of each colour of `Colour::ALL`, its block and its item.
    wools: Vec<(BlockId, ItemId)>,
    /// What the models are drawn with: the world's seed and the tick the round started.
    seed: u64,
    /// The round, 0 for the first, its model (an index of `MODELS`), what it does and the tick
    /// of the round that ends it.
    round: usize,
    model: usize,
    step: Step,
    until: u64,
    builders: Vec<Builder>,
    /// The wrong blocks of the bots that they did not notice, (bot, cell of the copy): seen
    /// again when they look back at the model.
    #[serde(default)]
    overlooked: Vec<(PlayerId, [usize; 3])>,
}

/// A text of the lang files of `common`, to send.
fn text((key, args): common::Text) -> LangText {
    LangText {
        key: key.to_string(),
        args,
    }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

/// The cell `offset` from `origin`.
fn at(origin: [i32; 3], [dx, dy, dz]: [usize; 3]) -> [i32; 3] {
    [
        origin[0] + dx as i32,
        origin[1] + dy as i32,
        origin[2] + dz as i32,
    ]
}

impl Replica {
    fn model(&self) -> &'static common::Model {
        &MODELS[self.model]
    }

    /// The colour of the wool `block`, if it is one.
    fn colour(&self, block: BlockId) -> Option<Colour> {
        let index = self.wools.iter().position(|(wool, _)| *wool == block)?;
        Some(Colour::ALL[index])
    }

    /// The wool of `colour`, as an item: `wools` follows the order of `Colour::ALL`.
    fn item(&self, colour: Colour) -> ItemId {
        self.wools[colour as usize].1
    }

    fn builder(&mut self, player: PlayerId) -> Option<&mut Builder> {
        self.builders.iter_mut().find(|b| b.player == player)
    }

    /// The copy on `plot` against the model, read from the world.
    fn compare(&self, plot: Plot) -> Tally {
        let origin = plot.build_origin();
        common::compare(self.model(), |cell| {
            self.colour(world::get_block(pos(at(origin, cell))))
        })
    }

    /// The seconds left to build, rounded up.
    fn secs_left(&self, ctx: &Ctx) -> u64 {
        self.until
            .saturating_sub(ctx.elapsed_ticks())
            .div_ceil(TICKS_PER_SECOND)
    }

    /// Clears the place of the copies and the pads of the models of every plot of the round,
    /// lays the model of round `round` on them, and puts the players back on their plots to look
    /// at it.
    fn begin_round(&mut self, ctx: &mut Ctx, round: usize) {
        self.round = round;
        self.model = common::pick(round, self.seed);
        let model = self.model();
        for builder in &self.builders {
            let plot = builder.plot();
            let (copy, shown) = (plot.build_origin(), plot.model_origin());
            for y in 0..common::BUILD_LAYERS {
                for z in 0..common::SIDE {
                    for x in 0..common::SIDE {
                        world::set_block(pos(at(copy, [x, y, z])), AIR);
                        let block = match model.at([x, y, z]) {
                            Some(colour) => self.wools[colour as usize].0,
                            None => AIR,
                        };
                        world::set_block(pos(at(shown, [x, y, z])), block);
                    }
                }
            }
        }
        let empty = common::compare(model, |_| None);
        for builder in &mut self.builders {
            builder.set_tally(empty);
            builder.finished = None;
            builder.feedback_until = 0;
            let player = builder.player;
            if ctx.is_alive(player) {
                ctx.host.teleport(player, vec3(builder.plot().stand()));
                ctx.host.set_game_mode(player, GameMode::Adventure);
                ctx.host.clear_inventory(player);
            }
        }
        ctx.title_all("replica.look", &model.key());
        ctx.tell_all_lang(&client::lang(
            "replica.chat.round",
            &[
                &(round + 1).to_string(),
                &ROUNDS.to_string(),
                &model.key(),
                &model.blocks().len().to_string(),
            ],
        ));
        client::play_sound("ui/enchant", MIDDLE, 1.0);
        self.step = Step::Look;
        self.until = ctx.elapsed_ticks() + common::LOOK_SECS * TICKS_PER_SECOND;
    }

    /// The players may build: each gets the wool of the model, and one more of each colour.
    fn start_building(&mut self, ctx: &mut Ctx) {
        let model = self.model();
        let secs = model.build_secs();
        for builder in &self.builders {
            let player = builder.player;
            if !ctx.is_alive(player) {
                continue;
            }
            ctx.host.set_game_mode(player, GameMode::Survival);
            for (colour, count) in model.colours() {
                ctx.host.give_item(player, self.item(colour), count + 1);
            }
        }
        ctx.title_all("replica.build", &format!("{secs} s"));
        client::play_sound("ui/boss_bar", MIDDLE, 1.0);
        self.step = Step::Build;
        self.overlooked.clear();
        self.until = ctx.elapsed_ticks() + secs * TICKS_PER_SECOND;
    }

    /// The copy of `player` became perfect: its round ends with its points and its bonus.
    fn finish(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let secs_left = self.secs_left(ctx);
        let name = self.model().key();
        let Some(builder) = self.builder(player) else {
            return;
        };
        let points = common::points(&builder.tally(), secs_left);
        builder.finished = Some(secs_left);
        builder.total += points;
        builder.perfect += 1;
        let stand = builder.plot().stand();
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.clear_inventory(player);
        ctx.host.show_title_lang(
            player,
            &client::lang("replica.perfect", &[]),
            &client::lang("replica.points", &[&points.to_string()]),
        );
        client::play_sound("ui/achievement", vec3(stand), 1.0);
        let who = ctx.name(player);
        ctx.tell_all_lang(&client::lang(
            "replica.chat.perfect",
            &[&who, &name, &secs_left.to_string(), &points.to_string()],
        ));
        // the others hurry: they have `HURRY_SECS` at most
        let hurry = common::HURRY_SECS * TICKS_PER_SECOND;
        let now = ctx.elapsed_ticks();
        if self.until > now + hurry {
            self.until = now + hurry;
            let building: Vec<PlayerId> = self
                .builders
                .iter()
                .filter(|b| b.finished.is_none() && ctx.is_alive(b.player))
                .map(|b| b.player)
                .collect();
            for &other in &building {
                ctx.host.show_title_lang(
                    other,
                    &client::lang("replica.hurry", &[]),
                    &client::lang("replica.seconds", &[&common::HURRY_SECS.to_string()]),
                );
            }
            if !building.is_empty() {
                let left = common::HURRY_SECS.to_string();
                ctx.tell_all_lang(&client::lang("replica.chat.hurry", &[&left]));
            }
        }
    }

    /// The time is up, or every copy is perfect: the others are scored as they stand.
    fn end_building(&mut self, ctx: &mut Ctx) {
        let mut summary = Vec::new();
        for index in 0..self.builders.len() {
            let player = self.builders[index].player;
            if !ctx.is_alive(player) {
                continue;
            }
            let tally = self.compare(self.builders[index].plot());
            let builder = &mut self.builders[index];
            let points = match builder.finished {
                Some(secs_left) => common::points(&builder.tally(), secs_left),
                None => {
                    builder.set_tally(tally);
                    let points = common::points(&tally, 0);
                    builder.total += points;
                    points
                }
            };
            let accuracy = builder.tally().accuracy();
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.clear_inventory(player);
            ctx.host.show_title_lang(
                player,
                &client::lang("replica.accuracy", &[&accuracy.to_string()]),
                &client::lang("replica.points", &[&points.to_string()]),
            );
            // the clock of the round would stay over the hotbar
            let scored = builder.tally();
            let text = client::lang(
                "replica.bar.scored",
                &[
                    &scored.correct.to_string(),
                    &scored.blocks().to_string(),
                    &points.to_string(),
                ],
            );
            ctx.host.action_bar_lang(player, &text);
            summary.push(format!("{} {accuracy}% (+{points})", ctx.name(player)));
        }
        ctx.tell_all_lang(&client::lang(
            "replica.chat.summary",
            &[&(self.round + 1).to_string(), &summary.join(", ")],
        ));
        client::play_sound("player/level_up", MIDDLE, 1.0);
        self.step = Step::Scores;
        self.until = ctx.elapsed_ticks() + common::SCORE_SECS * TICKS_PER_SECOND;
    }

    /// Tells `player` what its block did, over its hotbar, and finishes it if its copy is
    /// perfect now.
    fn scored(
        &mut self,
        ctx: &mut Ctx,
        player: PlayerId,
        wanted: Option<Colour>,
        put: Option<Colour>,
    ) {
        let now = ctx.elapsed_ticks();
        let Some(plot) = self
            .builders
            .iter()
            .find(|b| b.player == player)
            .map(Builder::plot)
        else {
            return;
        };
        let tally = self.compare(plot);
        if let Some(builder) = self.builder(player) {
            builder.set_tally(tally);
            builder.feedback_until = now + FEEDBACK_TICKS;
        }
        ctx.host
            .action_bar_lang(player, &text(common::feedback(wanted, put, &tally)));
        if tally.perfect() {
            self.finish(ctx, player);
        }
    }

    /// Takes back onto their plots the players who fell off them, or stayed walled in for
    /// `WALLED_SECS`: nobody falls into a hollow build, a model or a copy, and stays there.
    /// Everyone is free to walk anywhere else, onto the models and the others' plots included,
    /// before, during and after its round: only the blocks are protected (`on_block_placed`,
    /// `on_block_broken`).
    fn unstick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        for builder in &mut self.builders {
            let player = builder.player;
            if !ctx.is_alive(player) {
                continue;
            }
            let Some(centre) = ctx.host.position(player) else {
                continue;
            };
            let feet = [centre.x, centre.y - 0.9, centre.z];
            if now.is_multiple_of(WALLED_CHECK_TICKS) {
                let cell = feet.map(|v| v.floor() as i32);
                let walled = common::walled_in(cell, |cell| world::get_block(pos(cell)) != AIR);
                builder.walled_since = walled.then(|| builder.walled_since.unwrap_or(now));
            }
            let walled = builder
                .walled_since
                .is_some_and(|since| now >= since + common::WALLED_SECS * TICKS_PER_SECOND);
            if common::fallen(feet) || walled {
                ctx.host.teleport(player, vec3(builder.plot().stand()));
                builder.walled_since = None;
            }
            if walled {
                ctx.host
                    .action_bar_lang(player, &client::lang("replica.unstuck", &[]));
            }
        }
    }

    /// The cell of the copy of `player` at `at`, if it builds now and `at` is on its pad.
    fn building_at(&self, ctx: &Ctx, player: PlayerId, at: [i32; 3]) -> Option<[usize; 3]> {
        if self.step != Step::Build || !ctx.is_alive(player) {
            return None;
        }
        let builder = self.builders.iter().find(|b| b.player == player)?;
        if builder.finished.is_some() {
            return None;
        }
        builder.plot().build_cell(at)
    }
}

impl Game for Replica {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(reg: &mut Registry) -> Self {
        reg.on_blocks();
        // nothing but the building: no blows, no hunger, no mob, nothing dropped (a block broken
        // on the pad is given back), no harm from a fall
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        Replica {
            wools: Colour::ALL
                .iter()
                .map(|colour| (block(colour.wool()), item(colour.wool())))
                .collect(),
            seed: 0,
            round: 0,
            model: 0,
            step: Step::Look,
            until: 0,
            builders: Vec::new(),
            overlooked: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new(
            "replica.name",
            1,
            common::PLOTS as u32,
            vec3(common::WAITING_SPAWN),
        );
        settings.stage = MIDDLE;
        settings.stage_radius = 10.0;
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.intro_goal = "replica.intro.goal".to_string();
        // a player stuck in a hollow model, or anywhere, goes back to its plot at once
        settings.return_compass = Some(item("compass"));
        settings.intro_rules = vec![
            rule("orange_wool", "replica.intro.copy"),
            rule("gold_ingot", "replica.intro.bonus"),
            rule("gold_block", "replica.intro.rounds"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.seed = terrain::seed() ^ ctx.now();
        self.builders = ctx
            .alive()
            .into_iter()
            .enumerate()
            .map(|(plot, player)| Builder {
                player,
                plot,
                tally: [0; 4],
                total: 0,
                finished: None,
                perfect: 0,
                feedback_until: 0,
                walled_since: None,
            })
            .collect();
        for builder in &self.builders {
            let stand = vec3(builder.plot().stand());
            ctx.host.set_spawn(builder.player, Some(stand));
        }
        ctx.tell_all_lang(&client::lang("replica.chat.welcome", &[]));
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        self.unstick(ctx);
        match self.step {
            Step::Look if now >= self.until => self.start_building(ctx),
            Step::Build => {
                let building: Vec<PlayerId> = self
                    .builders
                    .iter()
                    .filter(|b| b.finished.is_none() && ctx.is_alive(b.player))
                    .map(|b| b.player)
                    .collect();
                if now >= self.until || building.is_empty() {
                    self.end_building(ctx);
                    return;
                }
                let secs_left = self.secs_left(ctx);
                // the last five seconds tick
                let to_go = self.until - now;
                if to_go <= 5 * TICKS_PER_SECOND && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now.is_multiple_of(10) {
                    for builder in &self.builders {
                        if building.contains(&builder.player) && now >= builder.feedback_until {
                            let bar = text(common::action_bar(secs_left, &builder.tally()));
                            ctx.host.action_bar_lang(builder.player, &bar);
                        }
                    }
                }
            }
            Step::Scores if now >= self.until => {
                if self.round + 1 < ROUNDS {
                    self.begin_round(ctx, self.round + 1);
                } else {
                    self.step = Step::Over;
                }
            }
            _ => {}
        }
    }

    /// The compass of return takes back onto its player's plot.
    fn return_point(&self, _: &Ctx, player: PlayerId) -> Option<Vec3> {
        let builder = self.builders.iter().find(|b| b.player == player)?;
        Some(vec3(builder.plot().stand()))
    }

    /// Nobody is out: a player who dies (in the void) respawns on its plot, its spawn, and
    /// keeps its wool (nothing drops).
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    fn results(&self, _: &Ctx) -> Vec<Standing> {
        let totals: Vec<u32> = self.builders.iter().map(|b| b.total).collect();
        // alone, a game is practice: no win to earn
        let alone = self.builders.len() < 2;
        self.builders
            .iter()
            .zip(common::placements(&totals))
            .map(|(builder, placement)| Standing {
                player: builder.player,
                placement,
                won: placement == 1 && !alone,
                score: i64::from(builder.total),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the copies and the models of every plot go, and the
    /// builders with them.
    fn reset(&mut self, _: &mut Ctx) {
        for index in 0..common::PLOTS {
            let plot = Plot(index);
            for [x, y, z] in [plot.build_origin(), plot.model_origin()] {
                let side = common::SIDE as i32 - 1;
                let layers = common::BUILD_LAYERS as i32 - 1;
                let region = Region {
                    min: pos([x, y, z]),
                    max: pos([x + side, y + layers, z + side]),
                };
                world::fill(region, AIR);
            }
        }
        self.builders.clear();
        self.round = 0;
        self.step = Step::Look;
        self.until = 0;
    }

    /// The time left to look or to build, and each builder's total, the best first.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let left = self
            .until
            .saturating_sub(ctx.elapsed_ticks())
            .div_ceil(TICKS_PER_SECOND);
        let mut builders: Vec<&Builder> = self.builders.iter().collect();
        builders.sort_by_key(|builder| std::cmp::Reverse(builder.total));
        let entries = builders
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|builder| HudEntry {
                label: ctx.name(builder.player),
                value: builder.total.to_string(),
                color: ctx.colour_of(builder.player),
                you: builder.player == viewer,
                out: !ctx.is_alive(builder.player),
            })
            .collect();
        let clock = match self.step {
            Step::Look | Step::Build => clock(left * TICKS_PER_SECOND),
            Step::Scores | Step::Over => String::new(),
        };
        Some(RoundHud {
            clock,
            urgent: self.step == Step::Build && left <= URGENT_SECS,
            entries,
            objective: "replica.hud.objective".to_string(),
        })
    }

    /// The perfect copies, for the trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let builder = self.builders.iter().find(|b| b.player == standing.player);
        let perfect = builder.map_or(0, |builder| builder.perfect);
        vec![("perfect".to_string(), i64::from(perfect))]
    }

    /// The points of the five models.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "replica.results.points".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .builders
            .iter()
            .map(|builder| Row {
                name: ctx.name(builder.player),
                accuracy: builder.tally().accuracy(),
                total: builder.total,
                done: builder.finished.is_some(),
            })
            .collect();
        let stage = match self.step {
            Step::Look => Stage::Look(
                self.until
                    .saturating_sub(ctx.elapsed_ticks())
                    .div_ceil(TICKS_PER_SECOND),
            ),
            Step::Build => Stage::Build(self.secs_left(ctx)),
            Step::Scores | Step::Over => Stage::Scores,
        };
        let viewer = self
            .builders
            .iter()
            .position(|b| b.player == viewer)
            .filter(|_| ctx.is_alive(viewer));
        common::sidebar(self.round, &self.model().key(), stage, &rows, viewer)
    }

    fn on_block_placed(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        let put = self.colour(event.block);
        match self.building_at(ctx, event.player, [x, y, z]) {
            Some(cell) => {
                let wanted = self.model().at(cell);
                self.scored(ctx, event.player, wanted, put);
            }
            None => {
                // only its own pad is a player's: the block goes back to its hand
                world::set_block(event.pos, AIR);
                if let Some(colour) = put {
                    ctx.host.give_item(event.player, self.item(colour), 1);
                }
                ctx.host
                    .action_bar_lang(event.player, &client::lang("replica.pad_only", &[]));
            }
        }
    }

    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        match self.building_at(ctx, event.player, [x, y, z]) {
            Some(cell) => {
                // nothing drops: the wool goes back to the player
                if let Some(colour) = self.colour(event.block) {
                    ctx.host.give_item(event.player, self.item(colour), 1);
                }
                let wanted = self.model().at(cell);
                self.scored(ctx, event.player, wanted, None);
            }
            // the map, the models and the others' copies stay as they are
            None => {
                world::set_block(event.pos, event.block);
            }
        }
    }
}

rustcraft_modapi::gameplay!(MiniGame<Replica>);
