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
//! Every move is allowed but the ether runes (`blinking`), and the rest of the rules are The
//! Maze's: no fight, hunger, mobs, drops or fall damage, the time and the weather still, and
//! adventure. The moves the items give come with the kit of each checkpoint (`common::kit`):
//! nothing at the start, two ice axes (main hand and off hand) at the first, the chain grapple at
//! the second, the Ember Wings worn at the third, each with the title of its section. A fall back
//! to a checkpoint gives that checkpoint's kit again; the teleport back resets the whole
//! movement state, so the flaps are recharged and the stamina full. Nobody keeps a piece before
//! its checkpoint: one picked up, thrown by another runner, is taken back at once.

use common::{Course, Gear, FINISH, LAYOUTS, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::race::{self, Moment, Race, Track};
use rustcraft_minigame_kit::{
    rule, Arena, Ctx, Game, Host, MiniGame, ModHost, Phase, ResultLine, Settings, Standing,
    TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{CameraKey, CameraSubject, RoundHud};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::players::OFF_HAND_SLOT;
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

/// The state of the round: the race on the course (kept as its number), whether an operator
/// forced that course, the modules laid, and whether the zipline of the islets is strung.
#[derive(Serialize, Deserialize)]
struct Skyway {
    #[serde(with = "layout")]
    course: Course,
    #[serde(default)]
    forced: bool,
    race: Race,
    modules: Vec<Arena>,
    strung: bool,
}

impl Skyway {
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

    /// Gives `player` the kit of `checkpoint`, and nothing else: its inventory emptied, the ice
    /// axes in both hands, the grapple beside them, the wings worn, and the tool of the section
    /// in hand.
    fn give_kit(&self, ctx: &mut Ctx, player: PlayerId, checkpoint: usize) {
        ctx.host.clear_inventory(player);
        for gear in common::kit(checkpoint) {
            let piece = item(gear.item());
            match gear {
                Gear::IceAxes => {
                    ctx.host.set_slot(player, common::AXE_SLOT, piece, 1);
                    ctx.host.set_slot(player, OFF_HAND_SLOT, piece, 1);
                }
                Gear::Grapple => {
                    ctx.host.set_slot(player, common::GRAPPLE_SLOT, piece, 1);
                }
                Gear::Wings => {
                    ctx.host.equip(player, piece);
                }
            }
        }
        ctx.host.select_slot(player, common::held_slot(checkpoint));
    }

    /// The title of the section after `checkpoint`, with what was given there.
    fn title(ctx: &mut Ctx, player: PlayerId, checkpoint: usize) {
        let given = common::given_at(checkpoint).map_or("skyway.gear.none", Gear::key);
        let title = lang(&common::section_key(checkpoint));
        ctx.host.show_title_lang(player, &title, &lang(given));
    }

    /// Takes back from each runner the pieces of the checkpoints it has not reached, picked up
    /// from another's throw.
    fn police(&self, ctx: &mut Ctx) {
        for player in ctx.alive() {
            let checkpoint = self.race.run(player).checkpoint;
            for gear in Gear::ALL {
                if gear.checkpoint() <= checkpoint {
                    continue;
                }
                let piece = item(gear.item());
                let count = ctx.host.count_item(player, piece);
                if count > 0 {
                    ctx.host.take_item(player, piece, count);
                }
            }
        }
    }

    /// Strings the zipline of the islets once its posts are loaded; the world keeps it after.
    fn string_zipline(&mut self, ctx: &mut Ctx) {
        if self.strung || !ctx.elapsed_ticks().is_multiple_of(TICKS_PER_SECOND) {
            return;
        }
        if let Some((top, bottom)) = self.course.zipline() {
            self.strung = ctx.host.string_zipline(pos(top), pos(bottom));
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
        Skyway {
            course,
            forced: false,
            race: Race::new(TIME_LIMIT_SECS),
            modules,
            strung: false,
        }
    }

    fn settings(&self) -> Settings {
        // everyone waits in the box at the spawn; the start of the round takes them to the start
        let mut settings = Settings::new("skyway.name", 1, 16, vec3(common::WAITING_SPAWN));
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
        let tops: Vec<[f32; 3]> = (0..common::CHECKPOINTS)
            .map(|index| self.course.checkpoint(index).top())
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
    /// unless an operator forced another.
    fn on_intro(&mut self, ctx: &mut Ctx) {
        let layout = common::round_layout(self.course.layout(), self.forced, layout_now());
        self.switch(ctx, layout);
    }

    /// The round starts on the month's course (laid by `on_intro`, or here for a round with no
    /// intro), unless an operator forced another.
    fn on_start(&mut self, ctx: &mut Ctx) {
        let layout = common::round_layout(self.course.layout(), self.forced, layout_now());
        self.switch(ctx, layout);
        self.race.start(
            ctx,
            &self.course,
            "Run to the gold at the end: each checkpoint gives you a new piece of gear, and a \
             fall takes you back to your last checkpoint with its gear",
        );
        for player in ctx.alive() {
            self.give_kit(ctx, player, 0);
            Self::title(ctx, player, 0);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        for moment in self.race.tick(ctx, &self.course) {
            match moment {
                Moment::Reached { player, checkpoint } if checkpoint < FINISH => {
                    self.give_kit(ctx, player, checkpoint);
                    Self::title(ctx, player, checkpoint);
                }
                Moment::Fell { player, checkpoint } => {
                    self.give_kit(ctx, player, checkpoint);
                }
                Moment::Reached { .. } => {}
            }
        }
        self.police(ctx);
        self.string_zipline(ctx);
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
    /// the modules are put back as they were saved.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.race.reset(ctx);
        lay(&mut self.modules, ctx.host);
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
            return Err(format!("/{name} does nothing"));
        }
        let Some(wanted) = args.first() else {
            return Ok(format!("The course is {}", describe(&self.course)));
        };
        let (layout, forced) = match wanted.as_str() {
            "month" => (layout_now(), false),
            number => number
                .parse::<usize>()
                .ok()
                .filter(|&layout| layout < LAYOUTS)
                .map(|layout| (layout, true))
                .ok_or_else(|| format!("Usage: {SKYWAY_USAGE}"))?,
        };
        if !matches!(ctx.phase(), Phase::Waiting { .. }) {
            return Err("The course changes between two rounds only".to_string());
        }
        self.forced = forced;
        self.switch(ctx, layout);
        Ok(format!("The course is now {}", describe(&self.course)))
    }

    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        Some(
            self.race
                .hud(ctx, viewer, "skyway.hud.objective", "course.hud.gates"),
        )
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        race::result_line(&self.course.medals, standing)
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        self.race.sidebar(ctx, viewer, &self.course.medals)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Skyway>);
