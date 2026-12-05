//! The Skyway's gameplay, as the pack's `gameplay.wasm`: a race of the kit of the mini-games
//! (`docs/MINIGAMES.md`) as The Maze's, on a course of four modules, one a section, each asking
//! for a move of the mobility overhaul (`common`, `docs/design/skyway.md`).
//!
//! The modules are saved maps of the pack, placed when the server starts and put back before
//! each round (the kit's `Arena`); the worldgen lays the waiting box and the start. The race
//! itself (checkpoints, falls, gates, medals, ghosts, ranking, side panel) is the kit's
//! `race`, shared with The Maze; its ghosts and records are the Skyway's own (`skyway-00`, ...).
//!
//! Every move is allowed but the ether runes (`blinking`), and the rest of the rules are The
//! Maze's: no fight, hunger, mobs, drops or fall damage, the time and the weather still, and
//! adventure. The moves the items give come with the kit of each checkpoint (`common::kit`):
//! nothing at the start, two ice axes (main hand and off hand) at the first, the chain grapple at
//! the second, the Ember Wings worn at the third, each with the title of its section. A fall back
//! to a checkpoint gives that checkpoint's kit again; the teleport back resets the whole
//! movement state, so the flaps are recharged and the stamina full. Nobody keeps a piece before
//! its checkpoint: one picked up, thrown by another runner, is taken back at once.

use common::{Course, Gear, FINISH, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::race::{self, Moment, Race};
use rustcraft_minigame_kit::{
    rule, Arena, Ctx, Game, MiniGame, ModHost, ResultLine, Settings, Standing, TICKS_PER_SECOND,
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

/// The modules of the course, laid as saved maps.
fn arenas(course: &Course) -> Vec<Arena> {
    course
        .modules
        .iter()
        .map(|module| Arena::new(&module.name, pos(module.corner), 0))
        .collect()
}

/// The state of the round: the race on the course, the modules laid, and whether the zipline of
/// the islets is strung. The course itself is built again from `common` after a reload.
#[derive(Serialize, Deserialize)]
struct Skyway {
    #[serde(skip)]
    course: Course,
    race: Race,
    modules: Vec<Arena>,
    strung: bool,
}

impl Skyway {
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
    fn setup(_: &mut Registry) -> Self {
        for (rule, value) in RULES {
            rules::set(rule, value);
        }
        let course = Course::default();
        let mut modules = arenas(&course);
        for module in &mut modules {
            if let Err(err) = module.lay(&mut ModHost) {
                log::error(&format!("a module of the Skyway: {err}"));
            }
        }
        Skyway {
            course,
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

    fn on_start(&mut self, ctx: &mut Ctx) {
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
        for module in &mut self.modules {
            if let Err(err) = module.lay(ctx.host) {
                ctx.host.log(&format!("a module of the Skyway: {err}"));
            }
        }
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
