//! The Maze's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) on the layout of the month (`common::layout_at`), picked when the
//! server starts. Every player starts on the gold start and jumps along the course, in adventure,
//! each section by its normal line or its expert one; a player who falls goes back to the last
//! checkpoint it reached. Its time runs in its action bar, the live ranking (checkpoint, then
//! time) and the times of the medals in the side panel. A player who reaches the finish stays
//! there, free, with the medal of its time; the round ends once everyone finished, or after
//! `TIME_LIMIT_SECS`. The hub gets each finisher's time (`time_ms`), the best one winning.
//!
//! A race of three players or more has gates: once the places of a checkpoint are taken, those
//! still behind it are out (`common::gate_places`), the last gate leaving two for the end.
//!
//! Each run is recorded as a ghost (`docs/MINIGAMES.md`, "Ghosts"): a player's best is kept, on
//! the hub too, and at the next start each player races the best ghost of another player (its
//! own when it is alone), and reads its gap to it at each checkpoint.
//!
//! The bookkeeping of the race (progress, gates, ghosts, ranking, side panel) is the kit's,
//! `rustcraft_minigame_kit::race`, shared with The Skyway.

mod bots;

use common::{Course, FINISH, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::race::{self, Moment, Race};
use rustcraft_minigame_kit::{rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing};
use rustcraft_modapi::client::{CameraKey, CameraSubject, RoundHud};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::prelude::*;

/// How far from the box the checkpoints the intro flies over may be, in blocks: within the
/// ground a client has around a player who waits there.
const SHOT_REACH: f32 = 88.0;

/// The layout of this month, by the clock of the server.
fn layout_now() -> usize {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    common::layout_at(secs)
}

/// A course kept across a reload as its layout, and laid again from it.
mod layout {
    use common::{Course, LAYOUTS};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(course: &Course, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(course.layout as u64)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Course, D::Error> {
        let layout = u64::deserialize(from)?;
        Ok(Course::new((layout as usize).min(LAYOUTS - 1)))
    }
}

/// The state of the round: the layout, and the race on it (each player's progress, the ghosts
/// and the gates). The course itself is laid again from `common` after a reload.
#[derive(Serialize, Deserialize)]
struct Maze {
    #[serde(with = "layout", default)]
    course: Course,
    race: Race,
    /// The falls of each bot in each section, (bot, section, falls): after two, a bot leaves
    /// the expert line of the section for the normal one.
    #[serde(default)]
    bot_falls: Vec<(PlayerId, usize, u32)>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

impl Game for Maze {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // nothing but the jumps: no blows, no hunger, no mob, nothing dropped, no harm from a
        // fall (a fall only takes back to the checkpoint)
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the jumps of the course are made for a plain jump, which a mantle onto
            // its two-block walls, a wall-kick, a long jump out of a slide, wings or a hook
            // would skip; a bounce cap a map lays still bounces
            ("sliding", false),
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Maze {
            course: Course::new(layout_now()),
            race: Race::new(TIME_LIMIT_SECS),
            bot_falls: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        // everyone waits in the box at the spawn, whatever the layout: the start of the round
        // takes them to the month's
        let mut settings = Settings::new("course.name", 1, 16, vec3(common::WAITING_SPAWN));
        // No accessory: the slots locked empty, every player on the same feet
        settings.loadout = Some(Vec::new());
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.intro_goal = "course.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("light_blue_wool", "course.intro.checkpoints"),
            rule("purple_concrete", "course.intro.expert"),
            rule("gold_block", "course.intro.medals"),
        ];
        settings
    }

    /// From checkpoint to checkpoint of the month's layout, beside and above them, looking at
    /// the next: those within `SHOT_REACH` of the box alone, whose ground the players have
    /// (a layout farther off keeps the players' eyes).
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
        self.bot_falls.clear();
        self.race.start(ctx, &self.course, "course.chat.welcome");
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        for moment in self.race.tick(ctx, &self.course) {
            if let Moment::Reached { player, checkpoint } = moment {
                if checkpoint != FINISH {
                    let of = format!("{checkpoint}/{}", FINISH - 1);
                    ctx.host.show_title(player, "course.checkpoint", &of);
                }
            }
        }
    }

    /// Nobody is out: a player who dies (it should not, with no fall damage) respawns at its
    /// last checkpoint, its spawn.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        self.race.on_leave(ctx, player);
    }

    /// A best from the hub, for a player who has none here yet.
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

    /// A finisher, free at the finish, watches the others race, its camera following one of
    /// them.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        self.race.in_play(ctx, player)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        self.race.results(ctx)
    }

    /// The players chose to play again: their progress goes, and the ghosts of the round stop;
    /// the course itself never changes, and the bests stay for the next start.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.race.reset(ctx);
    }

    /// The time left, and the leaders: each one's time once it finished, else its checkpoint.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        Some(
            self.race
                .hud(ctx, viewer, "course.hud.objective", "course.hud.gates"),
        )
    }

    /// A finisher's time and its medal; the checkpoints of the others.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        race::result_line(&self.course.medals, standing)
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        self.race.sidebar(ctx, viewer, &self.course.medals)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Maze>);
