//! La Ligne Rouge's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the
//! mini-games (`docs/MINIGAMES.md`) on the circuit the waiting room chose (the option
//! `circuit`). Each player runs its own lane of the circuit (`common::lane_origin`), in
//! adventure, with a locked loadout of movement (the Dash Bracer, the Gust Anklet, the crampon
//! soles, the grip gloves, the slide greaves), a dagger, a bow and arrows.
//!
//! Its targets (`redline_target`, a mob of one health the pack pins in the air) fall to one
//! blow: the dagger, an arrow, or the runner running or dashing into them. Each kill gives the
//! runner its moves back at once, in the air too (`players.recharge-moves`): its air jump, its
//! dash. A section's gate, the red line, opens once each of its targets is down; a checkpoint
//! counts only past it, and the finish only with every target of the circuit down. A fall
//! takes the runner back to its last checkpoint, the targets of the sections it had not closed
//! standing again.
//!
//! The race itself (progress, medals, ghosts, gates of a race of three or more, the live
//! ranking, the side panel) is the kit's, `rustcraft_minigame_kit::race`, shared with The Maze
//! and The Skyway.

use common::{lane_origin, runs_into, to_world, Circuit, Lane, Round, Standing};
use rustcraft_minigame_kit::race::{self, Moment, Race, Track};
use rustcraft_minigame_kit::{
    rule, Ctx, Game, GameOption, MiniGame, ResultLine, Settings, Standing as Place,
};
use rustcraft_modapi::client::{self, lang, CameraKey, CameraSubject, RoundHud, Verdict};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::prelude::*;

/// How far from the box the checkpoints the intro flies over may be, in blocks: within the
/// ground a client has around a player who waits there.
const SHOT_REACH: f32 = 88.0;
/// The option of the waiting room that picks the circuit.
const CIRCUIT: &str = "circuit";
/// How near its runner a target that went with no blow seen is counted as struck down (an arrow
/// or a blade finished it between two ticks), in blocks; farther, its chunk went, and it stands
/// again when the runner comes back.
const NEAR: f32 = 48.0;
/// The farthest a runner moves in a tick by itself, in blocks: farther, it was taken back to a
/// checkpoint, and nothing it passed was run into.
const MOVE_MAX: f32 = 3.0;
/// The arrows of the kit.
const ARROWS: u32 = 32;
/// The ticks after a kill within which the next one is a combo, its sound higher.
const COMBO_TICKS: u64 = 40;

/// The rules of the world: no blows between players, no hunger, no mob of the world, nothing
/// dropped, no harm from a fall; the moves of the loadout on, those of other gear off.
const RULES: [(&str, bool); 14] = [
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
    ("gliding", false),
    ("grappling", false),
    ("ziplining", false),
    ("blinking", false),
];

/// The accessories lent and locked: the dash in the active slot, the four passive slots.
const LOADOUT: [&str; 5] = [
    "dash_bracer",
    "gust_anklet",
    "crampon_soles",
    "grip_gloves",
    "slide_greaves",
];

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn circuits() -> Vec<Circuit> {
    common::circuits()
}

/// A gate of a lane to open or close, until its chunk is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct GateWork {
    lane: usize,
    section: usize,
    open: bool,
}

/// The state of the round, kept across reloads: the circuit, the race, each runner's lane, and
/// the work on the world still to do. The circuits themselves are built again from `common`.
#[derive(Serialize, Deserialize)]
struct Redline {
    #[serde(skip, default = "circuits")]
    circuits: Vec<Circuit>,
    circuit: usize,
    race: Race,
    lanes: Vec<Lane>,
    gates: Vec<GateWork>,
    /// Where each runner's body was at the last tick.
    last: Vec<(PlayerId, [f32; 3])>,
    /// Each runner's last kill, its tick, and how many came in a row.
    combos: Vec<(PlayerId, u64, u32)>,
}

impl Redline {
    fn round(&self) -> Round<'_> {
        let circuit = &self.circuits[self.circuit];
        Round {
            circuit,
            index: self.circuit,
            circuits: self.circuits.len(),
            lanes: &self.lanes,
            medals: common::medals(circuit),
        }
    }

    /// The circuit the waiting room chose; the bests of another one let go.
    fn choose(&mut self, ctx: &mut Ctx) {
        let wanted = ctx.option(CIRCUIT);
        let index = self
            .circuits
            .iter()
            .position(|circuit| circuit.id == wanted)
            .unwrap_or(0);
        if index != self.circuit {
            self.race.forget_bests(ctx);
            // the gates of the old circuit still asked are not this one's: a round of it
            // closes its lanes' own at its start
            self.gates.clear();
            self.circuit = index;
        }
    }

    /// Takes the targets of the lanes away, and asks every gate of them closed again.
    fn clear(&mut self, ctx: &mut Ctx) {
        for lane in &mut self.lanes {
            for target in &mut lane.targets {
                if let Standing::Up(hi, lo) = *target {
                    ctx.host.remove_mob(MobId { hi, lo });
                }
                *target = Standing::Pending;
            }
            for (section, open) in lane.open.iter_mut().enumerate() {
                *open = false;
                self.gates.push(GateWork {
                    lane: lane.lane,
                    section,
                    open: false,
                });
            }
        }
        self.lanes.clear();
        self.last.clear();
        self.combos.clear();
    }

    /// The dagger in the first slot, the bow in the second, the arrows: the kit, and nothing
    /// else.
    fn give_kit(ctx: &mut Ctx, player: PlayerId) {
        ctx.host.clear_inventory(player);
        ctx.host.set_slot(player, 0, item("dagger"), 1);
        ctx.host.set_slot(player, 1, item("bow"), 1);
        ctx.host.set_slot(player, 2, item("arrow"), ARROWS);
        ctx.host.select_slot(player, 0);
    }

    /// Opens or closes the gates asked, the last order of each gate winning; those whose
    /// chunks are not there wait.
    fn work_gates(&mut self, ctx: &mut Ctx) {
        let mut orders: Vec<GateWork> = Vec::new();
        for work in std::mem::take(&mut self.gates) {
            orders.retain(|other| (other.lane, other.section) != (work.lane, work.section));
            orders.push(work);
        }
        let circuit = &self.circuits[self.circuit];
        let gate_block = block("red_stained_glass");
        for work in orders {
            let Some(gate) = circuit.gates.get(work.section) else {
                continue;
            };
            let o = lane_origin(self.circuit, work.lane, self.circuits.len());
            let (from, to) = gate.panes();
            let at = |p: [i32; 3]| BlockPos {
                x: p[0] + o[0],
                y: p[1] + o[1],
                z: p[2] + o[2],
            };
            let cells = (to[1] - from[1] + 1) * (to[2] - from[2] + 1);
            let region = Region {
                min: at(from),
                max: at(to),
            };
            let filled = ctx
                .host
                .fill(region, if work.open { AIR } else { gate_block });
            if (filled as i32) < cells {
                self.gates.push(work);
            }
        }
    }

    /// Makes the targets that wait appear, those whose chunks are there, pinned in the air.
    fn raise_targets(&mut self, ctx: &mut Ctx) {
        let kind = mob("redline_target");
        let circuit = &self.circuits[self.circuit];
        for lane in &mut self.lanes {
            let o = lane_origin(self.circuit, lane.lane, self.circuits.len());
            for (index, target) in circuit.targets.iter().enumerate() {
                if lane.targets[index] != Standing::Pending {
                    continue;
                }
                if let Some(id) = ctx.host.spawn_mob(kind, vec3(to_world(target.feet, o))) {
                    ctx.host.pin_mob(id, true);
                    lane.targets[index] = Standing::Up(id.hi, id.lo);
                }
            }
        }
    }

    /// The targets struck down this tick: by a blow or an arrow (their health), or run into.
    /// Each gives its runner its moves back; the last of a section opens its gate.
    fn strike_targets(&mut self, ctx: &mut Ctx) {
        let tick = ctx.elapsed_ticks();
        let count = self.circuits.len();
        let circuit = &self.circuits[self.circuit];
        for lane in &mut self.lanes {
            let player = lane.player;
            if !ctx.is_alive(player) {
                continue;
            }
            let Some(now) = ctx.host.position(player) else {
                continue;
            };
            let now = [now.x, now.y, now.z];
            let before = self
                .last
                .iter()
                .find(|(runner, _)| *runner == player)
                .map(|(_, at)| *at)
                .filter(|at| {
                    let d = [now[0] - at[0], now[1] - at[1], now[2] - at[2]];
                    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= MOVE_MAX
                });
            let o = lane_origin(self.circuit, lane.lane, count);
            let mut struck = Vec::new();
            for (index, target) in circuit.targets.iter().enumerate() {
                let Standing::Up(hi, lo) = lane.targets[index] else {
                    continue;
                };
                let id = MobId { hi, lo };
                let feet = to_world(target.feet, o);
                let ran_into = before.is_some_and(|from| runs_into(from, now, feet));
                let down = match ctx.host.mob_health(id) {
                    Some(health) => health.health < health.max,
                    None => {
                        let d = [now[0] - feet[0], now[1] - feet[1], now[2] - feet[2]];
                        let near = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= NEAR;
                        if !near {
                            // its chunk went: it stands again when the runner comes back
                            lane.targets[index] = Standing::Pending;
                            continue;
                        }
                        true
                    }
                };
                if down || ran_into {
                    ctx.host.remove_mob(id);
                    struck.push(index);
                }
            }
            for index in struck {
                let Some(strike) = lane.strike(circuit, index) else {
                    continue;
                };
                // the moves back at once, and a sound that climbs with the combo
                ctx.host.recharge_moves(player);
                let combo = match self
                    .combos
                    .iter_mut()
                    .find(|(runner, ..)| *runner == player)
                {
                    Some(entry) => {
                        entry.2 = if tick.saturating_sub(entry.1) <= COMBO_TICKS {
                            entry.2 + 1
                        } else {
                            0
                        };
                        entry.1 = tick;
                        entry.2
                    }
                    None => {
                        self.combos.push((player, tick, 0));
                        0
                    }
                };
                let pitch = (0.9 + 0.12 * combo as f32).min(1.8);
                ctx.host
                    .play_sound_for(player, "combat/critical", 1.0, pitch);
                ctx.host.play_sound_for(player, "player/orb2", 0.6, 1.4);
                let (down, all) = lane.count();
                ctx.host.action_bar_lang(
                    player,
                    &lang("redline.bar.kill", &[&down.to_string(), &all.to_string()]),
                );
                if strike.cleared {
                    self.gates.push(GateWork {
                        lane: lane.lane,
                        section: strike.section,
                        open: true,
                    });
                    ctx.host.play_sound_for(player, "break/glass1", 1.0, 0.8);
                    ctx.host.show_title_lang(
                        player,
                        &lang("redline.title.open", &[]),
                        &lang("redline.title.open_sub", &[]),
                    );
                }
            }
        }
    }

    /// Where each runner's body is, for the next tick.
    fn remember(&mut self, ctx: &mut Ctx) {
        self.last.clear();
        for lane in &self.lanes {
            if let Some(at) = ctx.host.position(lane.player) {
                self.last.push((lane.player, [at.x, at.y, at.z]));
            }
        }
    }
}

impl Game for Redline {
    fn setup(_: &mut Registry) -> Self {
        for (rule, value) in RULES {
            rules::set(rule, value);
        }
        Redline {
            circuits: circuits(),
            circuit: 0,
            race: Race::new(common::TIME_LIMIT_SECS),
            lanes: Vec::new(),
            gates: Vec::new(),
            last: Vec::new(),
            combos: Vec::new(),
        }
    }

    /// The circuit.
    fn options(&self) -> Vec<GameOption> {
        let names: Vec<(String, String)> = self
            .circuits
            .iter()
            .map(|circuit| {
                (
                    circuit.id.to_string(),
                    format!("redline.circuit.{}", circuit.id),
                )
            })
            .collect();
        let choices: Vec<(&str, &str)> = names
            .iter()
            .map(|(id, key)| (id.as_str(), key.as_str()))
            .collect();
        vec![GameOption::new(CIRCUIT, "redline.option.circuit", &choices)]
    }

    fn settings(&self) -> Settings {
        // everyone waits in the box at the spawn; the start of the round takes each to its lane
        let mut settings = Settings::new("redline.name", 1, 8, vec3(common::WAITING_SPAWN));
        settings.loadout = Some(LOADOUT.into_iter().map(item).collect());
        settings.spectator_spawn = vec3(common::WAITING_SPAWN);
        settings.intro_goal = "redline.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("dagger", "redline.intro.targets"),
            rule("dash_bracer", "redline.intro.refresh"),
            rule("red_stained_glass", "redline.intro.gates"),
            rule("gold_block", "course.intro.medals"),
        ];
        settings
    }

    /// From checkpoint to checkpoint of the first lane, beside and above them, looking at the
    /// next: those within `SHOT_REACH` of the box alone, whose ground the players have.
    fn intro_shot(&self, ctx: &Ctx) -> Option<CameraSubject> {
        let wanted = ctx.option(CIRCUIT);
        let index = self
            .circuits
            .iter()
            .position(|circuit| circuit.id == wanted)
            .unwrap_or(self.circuit);
        let o = lane_origin(index, 0, self.circuits.len());
        let [bx, _, bz] = common::WAITING_SPAWN;
        let tops: Vec<[f32; 3]> = self.circuits[index]
            .pads
            .iter()
            .map(|pad| to_world(pad.top(), o))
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

    /// The round starts on the circuit chosen: a lane a runner, in the order the race puts
    /// them on their starts, its gates closed and its targets up; the kit in hand.
    fn on_start(&mut self, ctx: &mut Ctx) {
        self.clear(ctx);
        self.work_gates(ctx);
        self.choose(ctx);
        let circuit = &self.circuits[self.circuit];
        self.lanes = ctx
            .alive()
            .into_iter()
            .enumerate()
            .map(|(lane, player)| Lane::new(player, lane, circuit))
            .collect();
        // the gates of the lanes in play, closed whatever a round before left
        for lane in 0..self.lanes.len() {
            for section in 0..circuit.sections() {
                self.gates.push(GateWork {
                    lane,
                    section,
                    open: false,
                });
            }
        }
        let round = Round {
            circuit,
            index: self.circuit,
            circuits: self.circuits.len(),
            lanes: &self.lanes,
            medals: common::medals(circuit),
        };
        self.race.start(ctx, &round, "redline.chat.welcome");
        for lane in &self.lanes {
            Self::give_kit(ctx, lane.player);
            // on its start, facing along the lane (+x)
            let start = round.lane_respawn(lane.lane, 0);
            ctx.host
                .teleport_facing(lane.player, vec3(start), 270.0, 0.0);
        }
        self.work_gates(ctx);
        self.raise_targets(ctx);
        self.remember(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        self.work_gates(ctx);
        self.raise_targets(ctx);
        self.strike_targets(ctx);
        let circuit = &self.circuits[self.circuit];
        let round = Round {
            circuit,
            index: self.circuit,
            circuits: self.circuits.len(),
            lanes: &self.lanes,
            medals: common::medals(circuit),
        };
        let finish = round.finish();
        for moment in self.race.tick(ctx, &round) {
            match moment {
                Moment::Reached { player, checkpoint } if checkpoint < finish => {
                    let of = format!("{checkpoint}/{}", finish - 1);
                    ctx.host.show_title_lang(
                        player,
                        &lang("course.checkpoint", &[]),
                        &lang("redline.title.checkpoint_sub", &[&of]),
                    );
                    Self::give_kit(ctx, player);
                }
                Moment::Fell { player, checkpoint } => {
                    if let Some(lane) = self.lanes.iter_mut().find(|lane| lane.player == player) {
                        for section in lane.fall(circuit, checkpoint) {
                            self.gates.push(GateWork {
                                lane: lane.lane,
                                section,
                                open: false,
                            });
                        }
                    }
                    ctx.host.tell_lang(player, &lang("redline.chat.fell", &[]));
                    Self::give_kit(ctx, player);
                }
                Moment::Reached { .. } => {}
            }
        }
        self.remember(ctx);
    }

    /// Nobody is out: a player who dies (it should not, with no fall damage) respawns at its
    /// last checkpoint, its spawn.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    /// Back at its checkpoint, with its kit.
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        Self::give_kit(ctx, player);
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

    /// A finisher, free at the finish, watches the others race.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        self.race.in_play(ctx, player)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Place> {
        self.race.results(ctx)
    }

    /// Alone, a finish with a medal is a victory and anything else a defeat; in a race of
    /// several, the first to finish wins and the others lose. Never the kit's draw of a round
    /// nobody won: the line was there to be crossed.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        let standing = self.results(ctx).into_iter().find(|s| s.player == viewer)?;
        let won = if self.lanes.len() == 1 {
            standing
                .time_ms
                .and_then(|time| self.round().medals.of(time))
                .is_some()
        } else {
            standing.won
        };
        Some(if won {
            Verdict::Victory
        } else {
            Verdict::Defeat
        })
    }

    /// The players chose to play again: their progress goes, the ghosts of the round stop, the
    /// targets go and the gates close; and so do the title of the finish and the bar over the
    /// hotbar, which would otherwise stay their few seconds over the waiting room and the next
    /// intro (an empty title takes the one shown away).
    fn reset(&mut self, ctx: &mut Ctx) {
        for lane in &self.lanes {
            ctx.host.action_bar(lane.player, "");
            ctx.host.show_title(lane.player, "", "");
        }
        self.race.reset(ctx);
        self.clear(ctx);
        self.work_gates(ctx);
    }

    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        Some(
            self.race
                .hud(ctx, viewer, "redline.hud.objective", "redline.hud.gates"),
        )
    }

    fn result_line(&self, _: &Ctx, standing: &Place) -> ResultLine {
        let round = self.round();
        race::result_line_of(&round.medals, standing, round.finish())
    }

    /// The race's panel, and the viewer's targets.
    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let round = self.round();
        let mut lines = self.race.sidebar(ctx, viewer, &round.medals);
        if let Some(lane) = self.lanes.iter().find(|lane| lane.player == viewer) {
            let (down, all) = lane.count();
            lines.push(client::lang_line(
                "redline.sidebar.targets",
                &[&down.to_string(), &all.to_string()],
            ));
        }
        lines
    }
}

rustcraft_modapi::gameplay!(MiniGame<Redline>);
