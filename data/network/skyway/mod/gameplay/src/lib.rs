//! The Skyway's gameplay, as the pack's `gameplay.wasm`: a race of the kit of the mini-games
//! (`docs/MINIGAMES.md`) as The Maze's, on a course of four modules, one a section, each asking
//! for a move of the mobility overhaul (`common`, `docs/design/skyway.md`).
//!
//! The modules are saved maps of the pack, three a section: the month's seed picks one of each
//! (`common::layout_of_month`), placed when the server starts and put back before each round (the
//! kit's `Arena`), and a new month's course is laid as the next round's intro begins, before its
//! camera flies over it; the worldgen lays
//! the waiting box and the start. The race itself (checkpoints, falls, gates, medals, ghosts,
//! ranking, side panel) is the kit's `race`, shared with The Maze; its ghosts and records are the
//! Skyway's own, one course each of the 81 (`skyway-00` to `skyway-80`). An operator's
//! `/skyway <course>` lays another course between two rounds, kept until `/skyway month` lays the
//! month's again or the server restarts.
//!
//! The waiting room chooses the route (the option `route`): that classic course, or the advanced
//! route (`common::advanced`), always the same, thirteen stages laid for good in a lane of their
//! own, each lending its own gear, its ghosts and records `skyway-advanced`.
//!
//! Every move is allowed but the ether runes (`blinking`), and the rest of the rules are The
//! Maze's: no fight, hunger, mobs, drops or fall damage, the time and the weather still, and
//! adventure. The moves the items give come with the kit of each checkpoint (`common::kit`),
//! worn as accessories: nothing at the start, the ice axes at the first, the chain grapple at the
//! second, the Ember Wings at the third, each with the title of its section. The kit is lent with
//! the accessories of the body (`common::body`), the accessory slots locked (`common::loadout`). A fall back
//! to a checkpoint gives that checkpoint's kit again; the teleport back resets the whole
//! movement state, so the flaps are recharged and the stamina full. Nobody keeps a piece before
//! its checkpoint: one picked up, thrown by another runner, is taken back at once.

use common::{Course, Route, LAYOUTS, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::race::{self, Moment, Race, Track};
use rustcraft_minigame_kit::{
    options, rule, Arena, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine,
    Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{CameraKey, CameraSubject, RoundHud};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::prelude::*;

/// How far from the box the checkpoints the intro flies over may be, in blocks: within the
/// ground a client has around a player who waits there.
const SHOT_REACH: f32 = 88.0;

/// The rules of the world: The Maze's, every move on but the ether runes.
const RULES: [(&str, bool); 17] = [
    ("pvp", false),
    ("hunger", false),
    ("mob_spawning", false),
    ("item_drops", false),
    ("fall_damage", false),
    ("daylight_cycle", false),
    ("weather", false),
    ("sliding", true),
    ("mantling", true),
    ("wall_kicking", true),
    ("gliding", true),
    ("flapping", true),
    ("grappling", true),
    ("ziplining", true),
    ("bouncing", true),
    ("climbing", true),
    // the ether step would cut almost every section short
    ("blinking", false),
];

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn lang(key: &str) -> LangText {
    LangText {
        key: key.to_string(),
        args: Vec::new(),
    }
}

/// The operators' command that lays another course between two rounds.
const SKYWAY_USAGE: &str = "/skyway [<course 0-80>|month]";

/// The course of this month, by the clock of the server.
fn layout_now() -> usize {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    common::layout_of_month(common::month_of(secs))
}

/// A course kept across a reload as its number, and built again from it.
mod layout {
    use common::Course;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(course: &Course, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(course.layout() as u64)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Course, D::Error> {
        Ok(Course::of_layout(u64::deserialize(from)? as usize))
    }
}

/// The route of the round kept across a reload as the id of its choice.
mod route {
    use common::Route;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(route: &Route, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(route.id())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Route, D::Error> {
        Ok(Route::of(&String::deserialize(from)?))
    }
}

/// The modules of the course, laid as saved maps.
fn arenas(course: &Course) -> Vec<Arena> {
    course
        .modules
        .iter()
        .map(|module| Arena::new(&module.name, pos(module.corner), 0))
        .collect()
}

/// Lays the modules of `modules`, saying why one could not be.
fn lay(modules: &mut [Arena], host: &mut dyn Host) {
    for module in modules {
        if let Err(err) = module.lay(host) {
            host.log(&format!("a module of the Skyway: {err}"));
        }
    }
}

/// The course and its modules, for the operators: `skyway-07: piste-hurdles, ...`.
fn describe(course: &Course) -> String {
    let titles: Vec<&str> = course
        .variants
        .iter()
        .enumerate()
        .map(|(section, &variant)| common::modules::TITLES[section][variant])
        .collect();
    format!("{}: {}", course.ghost_course(), titles.join(", "))
}

/// The state of the round: the classic course (kept as its number), whether an operator forced
/// it, its modules laid and whether its zipline is strung; the route of the round, the advanced
/// route (built again after a reload), its modules and which of its ziplines are strung; the
/// race.
#[derive(Serialize, Deserialize)]
struct Skyway {
    #[serde(with = "layout")]
    course: Course,
    #[serde(default)]
    forced: bool,
    race: Race,
    modules: Vec<Arena>,
    strung: bool,
    #[serde(default, with = "route")]
    route: Route,
    #[serde(skip, default = "Course::advanced")]
    advanced: Course,
    #[serde(default)]
    advanced_modules: Vec<Arena>,
    #[serde(default)]
    advanced_strung: Vec<bool>,
}

/// The course of `route`: the classic `course` or the `advanced` one.
fn track_of<'a>(route: Route, course: &'a Course, advanced: &'a Course) -> &'a Course {
    match route {
        Route::Classic => course,
        Route::Advanced => advanced,
    }
}

impl Skyway {
    /// The course of the round's route.
    fn track(&self) -> &Course {
        track_of(self.route, &self.course, &self.advanced)
    }

    /// The route the waiting room chose, its course's time limit on the race.
    fn choose_route(&mut self, ctx: &Ctx) {
        self.route = Route::of(ctx.option(Route::OPTION));
        self.race.set_limit_secs(self.route.time_limit_secs());
    }

    /// Lays the course `layout` in place of the one laid, when it is another: the modules of the
    /// one before taken out of the world (their placements forgotten, their loaded cells
    /// emptied), those of the new one placed, its zipline strung again, and the bests of the
    /// course before let go.
    fn switch(&mut self, ctx: &mut Ctx, layout: usize) {
        if layout == self.course.layout() {
            return;
        }
        for module in &mut self.modules {
            module.clear(ctx.host);
        }
        self.race.forget_bests(ctx);
        self.course = Course::of_layout(layout);
        self.modules = arenas(&self.course);
        lay(&mut self.modules, ctx.host);
        self.strung = false;
    }

    /// Gives `player` the kit of `checkpoint` on the round's route, and nothing else: its
    /// inventory emptied, then its loadout lent, its accessory slots locked
    /// (`Course::loadout`): on the classic route the ice axes in a passive slot, the grapple in
    /// the active slot, the wings on the back; on the advanced route each stage's own gear.
    fn give_kit(&self, ctx: &mut Ctx, player: PlayerId, checkpoint: usize) {
        ctx.host.clear_inventory(player);
        let loadout: Vec<ItemId> = self
            .track()
            .loadout(checkpoint)
            .into_iter()
            .map(item)
            .collect();
        ctx.host.lock_accessories(player, &loadout);
    }

    /// The title of the section after `checkpoint`, with what was given there.
    fn title(&self, ctx: &mut Ctx, player: PlayerId, checkpoint: usize) {
        let track = self.track();
        let title = lang(&track.section_key(checkpoint));
        ctx.host
            .show_title_lang(player, &title, &lang(track.gear_key(checkpoint)));
    }

    /// Takes back from each runner the pieces the route lends that its checkpoint does not,
    /// picked up from another's throw.
    fn police(&self, ctx: &mut Ctx) {
        let track = self.track();
        let gear = track.gear();
        for player in ctx.alive() {
            let lent = track.loadout(self.race.run(player).checkpoint);
            for &name in &gear {
                if lent.contains(&name) {
                    continue;
                }
                let piece = item(name);
                let count = ctx.host.count_item(player, piece);
                if count > 0 {
                    ctx.host.take_item(player, piece, count);
                }
            }
        }
    }

    /// Strings the ziplines of both routes once their posts are loaded, each second until they
    /// all are; the world keeps them after.
    fn string_ziplines(&mut self, ctx: &mut Ctx) {
        if !ctx.elapsed_ticks().is_multiple_of(TICKS_PER_SECOND) {
            return;
        }
        if !self.strung {
            if let Some((top, bottom)) = self.course.zipline() {
                self.strung = ctx.host.string_zipline(pos(top), pos(bottom));
            }
        }
        let lines = self.advanced.ziplines();
        self.advanced_strung.resize(lines.len(), false);
        for (strung, (top, bottom)) in self.advanced_strung.iter_mut().zip(lines) {
            if !*strung {
                *strung = ctx.host.string_zipline(pos(top), pos(bottom));
            }
        }
    }
}

impl Game for Skyway {
    fn setup(reg: &mut Registry) -> Self {
        reg.command("skyway", SKYWAY_USAGE);
        for (rule, value) in RULES {
            rules::set(rule, value);
        }
        let course = Course::of_layout(layout_now());
        let mut modules = arenas(&course);
        lay(&mut modules, &mut ModHost);
        let advanced = Course::advanced();
        let mut advanced_modules = arenas(&advanced);
        lay(&mut advanced_modules, &mut ModHost);
        Skyway {
            course,
            forced: false,
            race: Race::new(TIME_LIMIT_SECS),
            modules,
            strung: false,
            route: Route::Classic,
            advanced,
            advanced_modules,
            advanced_strung: Vec::new(),
        }
    }

    /// The route, classic or advanced.
    fn options(&self) -> Vec<GameOption> {
        let routes = [
            (Route::Classic.id(), "skyway.route.classic"),
            (Route::Advanced.id(), "skyway.route.advanced"),
        ];
        vec![GameOption::new(
            Route::OPTION,
            "skyway.option.route",
            &routes,
        )]
    }

    /// The advanced route's goal, its kit, and its first stage's loadout from the box on.
    fn settings_with(&self, mut settings: Settings, choices: &[(String, String)]) -> Settings {
        if Route::of(options::choice(choices, Route::OPTION)) == Route::Advanced {
            settings.loadout = Some(self.advanced.loadout(0).into_iter().map(item).collect());
            settings.intro_goal = "skyway.intro.goal.advanced".to_string();
            settings.intro_rules = vec![
                rule("light_blue_wool", "skyway.intro.checkpoints.advanced"),
                rule("chain_grapple", "skyway.intro.kit.advanced"),
                rule("gold_block", "course.intro.medals"),
            ];
        }
        settings
    }

    fn settings(&self) -> Settings {
        // everyone waits in the box at the spawn; the start of the round takes them to the start
        let mut settings = Settings::new("skyway.name", 1, 16, vec3(common::WAITING_SPAWN));
        // The accessories of the body, lent and locked from the box on
        settings.loadout = Some(common::loadout(0).into_iter().map(item).collect());
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.intro_goal = "skyway.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("light_blue_wool", "skyway.intro.checkpoints"),
            rule("ice_axe", "skyway.intro.kit"),
            rule("gold_block", "course.intro.medals"),
        ];
        settings
    }

    /// From checkpoint to checkpoint, beside and above them, looking at the next: those within
    /// `SHOT_REACH` of the box alone, whose ground the players have.
    fn intro_shot(&self, _: &Ctx) -> Option<CameraSubject> {
        let [bx, _, bz] = common::WAITING_SPAWN;
        let track = self.track();
        let tops: Vec<[f32; 3]> = (0..=track.finish())
            .map(|index| track.checkpoint(index).top())
            .take_while(|[x, _, z]| (x - bx).hypot(z - bz) <= SHOT_REACH)
            .collect();
        if tops.len() < 2 {
            return None;
        }
        let keys = tops
            .windows(2)
            .map(|pair| {
                let [[x, y, z], next] = [pair[0], pair[1]];
                CameraKey {
                    at: vec3([x - 6.0, y + 6.0, z - 10.0]),
                    look_at: vec3(next),
                }
            })
            .collect();
        Some(CameraSubject::Path(keys))
    }

    /// The round's course is laid before its intro, whose camera flies over it: the month's,
    /// unless an operator forced another; or the advanced route, always laid.
    fn on_intro(&mut self, ctx: &mut Ctx) {
        self.choose_route(ctx);
        let layout = common::round_layout(self.course.layout(), self.forced, layout_now());
        self.switch(ctx, layout);
    }

    /// The round starts on the route the waiting room chose: the month's course (laid by
    /// `on_intro`, or here for a round with no intro) unless an operator forced another, or the
    /// advanced route.
    fn on_start(&mut self, ctx: &mut Ctx) {
        self.choose_route(ctx);
        let layout = common::round_layout(self.course.layout(), self.forced, layout_now());
        self.switch(ctx, layout);
        let track = track_of(self.route, &self.course, &self.advanced);
        self.race.start(ctx, track, "skyway.chat.welcome");
        for player in ctx.alive() {
            self.give_kit(ctx, player, 0);
            self.title(ctx, player, 0);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let track = track_of(self.route, &self.course, &self.advanced);
        let finish = track.finish();
        for moment in self.race.tick(ctx, track) {
            match moment {
                Moment::Reached { player, checkpoint } if checkpoint < finish => {
                    self.give_kit(ctx, player, checkpoint);
                    self.title(ctx, player, checkpoint);
                }
                Moment::Fell { player, checkpoint } => {
                    self.give_kit(ctx, player, checkpoint);
                }
                Moment::Reached { .. } => {}
            }
        }
        self.police(ctx);
        self.string_ziplines(ctx);
    }

    /// Nobody is out: a player who dies (it should not, with no fall damage) respawns at its
    /// last checkpoint, its spawn.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    /// Back at its checkpoint, with its kit.
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let checkpoint = self.race.run(player).checkpoint;
        self.give_kit(ctx, player, checkpoint);
    }

    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        self.race.on_leave(ctx, player);
    }

    fn on_ghost_loaded(
        &mut self,
        ctx: &mut Ctx,
        request: u64,
        ghost: Result<Option<LoadedGhost>, String>,
    ) {
        self.race.on_ghost_loaded(ctx, request, ghost);
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.race.is_over(ctx)
    }

    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        self.race.in_play(ctx, player)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        self.race.results(ctx)
    }

    /// The players chose to play again: their progress goes, the ghosts of the round stop, and
    /// the modules of the route they played are put back as they were saved. The other route's
    /// stay as they are: nobody ran them, and the advanced route's alone spend over a million
    /// cells, half a tick's quota of saved maps.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.race.reset(ctx);
        match self.route {
            Route::Classic => lay(&mut self.modules, ctx.host),
            Route::Advanced => lay(&mut self.advanced_modules, ctx.host),
        }
    }

    /// `/skyway`: the course laid; `/skyway <course>` lays another one while the players wait,
    /// kept round after round, `/skyway month` the month's, which the next months' follow.
    fn command(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        args: &[String],
        _: PlayerId,
    ) -> Result<String, String> {
        if name != "skyway" {
            return Err(client::lang_line("minigame.command.nothing", &[name]));
        }
        let Some(wanted) = args.first() else {
            return Ok(client::lang_line(
                "skyway.command.course",
                &[&describe(&self.course)],
            ));
        };
        let (layout, forced) = match wanted.as_str() {
            "month" => (layout_now(), false),
            number => number
                .parse::<usize>()
                .ok()
                .filter(|&layout| layout < LAYOUTS)
                .map(|layout| (layout, true))
                .ok_or_else(|| client::lang_line("minigame.command.usage", &[SKYWAY_USAGE]))?,
        };
        if !matches!(ctx.phase(), Phase::Waiting { .. }) {
            return Err(client::lang_line("skyway.command.between_rounds", &[]));
        }
        self.forced = forced;
        self.switch(ctx, layout);
        Ok(client::lang_line(
            "skyway.command.course_now",
            &[&describe(&self.course)],
        ))
    }

    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        Some(
            self.race
                .hud(ctx, viewer, "skyway.hud.objective", "course.hud.gates"),
        )
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let track = self.track();
        race::result_line_of(&track.medals, standing, track.finish())
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        self.race.sidebar(ctx, viewer, &self.track().medals)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Skyway>);
