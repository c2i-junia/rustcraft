//! The Orb's gameplay, as the pack's `gameplay.wasm`: a match of the kit of the mini-games
//! (`docs/MINIGAMES.md`, `docs/design/orb.md`). Braise against Givre, every wizard with a staff
//! and every glyph: they push the orb of ether (`MobKind::EtherOrb`, which only spells and bodies
//! move) into the other side's goal.
//!
//! A match is kick-offs and goals: at each kick-off the wizards stand in their halves, and after a
//! countdown the orb drops on the centre spot. A goal is the last toucher's (`mobs::touched_by`),
//! with an assist for its team mate who touched it before; an own goal counts for the other side.
//! After each goal the pitch is laid again (the craters, the bulwarks, the trees, the fires go)
//! and a new kick-off follows. An orb that leaves the stadium drops on the centre spot again.
//! The spells hurt the other side: a wizard knocked out comes back at once before its goal.
//!
//! The first side to the goals of the option Goals wins; when the time is up the side ahead
//! wins, a tie plays a golden goal, and a golden goal that never comes is a draw. A side with
//! fewer wizards holds the Ember Sceptre.

use common::{OrbCheck, Row, Touch};
use rustcraft_minigame_kit::{
    loadouts, rule, Ctx, Game, GameOption, MiniGame, ResultLine, Settings, Standing, COLOURS,
    TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::world::Blast;

/// The id of the option of the goals a side needs.
const GOALS: &str = "goals";
/// The touches of the orb the match remembers, for the assists.
const TOUCHES_KEPT: usize = 32;

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn region(([x0, y0, z0], [x1, y1, z1]): common::Zone) -> Region {
    Region {
        min: BlockPos {
            x: x0,
            y: y0,
            z: z0,
        },
        max: BlockPos {
            x: x1,
            y: y1,
            z: z1,
        },
    }
}

/// Where the sounds of the whole pitch are played from: over its centre.
fn middle() -> Vec3 {
    vec3([0.5, (common::FLOOR_Y + 6) as f32, 0.5])
}

/// What the match is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The wizards wait in their halves; the orb drops at the tick given.
    Kickoff(u64),
    /// The orb is in play.
    Play,
    /// A goal was scored: the cheers last until the tick given, then the pitch is laid again.
    Goal(u64),
    /// The orb left the stadium: it drops on the centre spot again at the tick given.
    Out(u64),
    /// The match is decided: the round of the kit is over.
    Over,
}

/// A wizard of the match.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Wizard {
    player: PlayerId,
    side: usize,
    /// Its place among the wizards of its side, and how many they are.
    index: usize,
    of: usize,
    /// Its goals, its assists, and the wizards of the other side it knocked out.
    goals: u32,
    assists: u32,
    knockouts: u32,
}

/// The items and the blocks the match hands out and lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Things {
    staff: ItemId,
    sceptre: ItemId,
    orb: MobKind,
    air: BlockId,
    grass: BlockId,
    dirt: BlockId,
    bedrock: BlockId,
    line: BlockId,
    rune: BlockId,
    wall: BlockId,
    glass: BlockId,
    gold: BlockId,
    sides: [BlockId; 2],
    nets: [BlockId; 2],
}

impl Things {
    fn block_of(&self, cell: common::Cell) -> BlockId {
        use common::Cell;
        match cell {
            Cell::Air => self.air,
            Cell::Grass => self.grass,
            Cell::Dirt => self.dirt,
            Cell::Bedrock => self.bedrock,
            Cell::Line => self.line,
            Cell::Rune => self.rune,
            Cell::Wall => self.wall,
            Cell::Glass => self.glass,
            Cell::Gold => self.gold,
            Cell::Side(side) => self.sides[side % 2],
            Cell::Net(side) => self.nets[side % 2],
        }
    }
}

/// The state of the match.
#[derive(Serialize, Deserialize)]
struct Match {
    things: Things,
    step: Step,
    /// The goals of each side, and the goals that win.
    goals: [u32; 2],
    needed: u32,
    /// The ticks the orb was in play: the clock of the match stops at the goals and the
    /// kick-offs.
    played: u64,
    /// Whether the golden goal was called.
    golden: bool,
    /// Whether both sides had a wizard at the start: a match on the bench alone plays on with one.
    two_sides: bool,
    wizards: Vec<Wizard>,
    /// The orb, while it is on the pitch, and its touches, the last last.
    orb: Option<(u64, u64)>,
    touches: Vec<Touch>,
}

impl Match {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.wizards.iter().position(|w| w.player == player)
    }

    fn side_of(&self, player: PlayerId) -> Option<usize> {
        self.index_of(player).map(|i| self.wizards[i].side)
    }

    /// Whether each side still has a wizard in the match.
    fn sides_present(&self, ctx: &Ctx) -> [bool; 2] {
        let mut present = [false; 2];
        for wizard in &self.wizards {
            present[wizard.side] |= ctx.is_alive(wizard.player);
        }
        present
    }

    /// The side, if any, that holds the Ember Sceptre: the one with fewer wizards.
    fn sceptre_side(&self) -> Option<usize> {
        let mut sizes = [0; 2];
        for wizard in &self.wizards {
            sizes[wizard.side] += 1;
        }
        common::sceptre_side(sizes)
    }

    /// Arms the wizard `index` for play: its staff (or sceptre) in hand, every glyph, its ether
    /// full, its health whole.
    fn arm(&self, ctx: &mut Ctx, index: usize) {
        let wizard = &self.wizards[index];
        let player = wizard.player;
        let sceptre = self.sceptre_side() == Some(wizard.side);
        let (staff, ether) = if sceptre {
            (self.things.sceptre, 150.0)
        } else {
            (self.things.staff, 100.0)
        };
        let host = &mut *ctx.host;
        host.set_slot(player, 0, staff, 1);
        host.select_slot(player, 0);
        host.set_glyphs(player, &common::GLYPHS);
        host.set_ether(player, ether);
        host.set_health(player, 20);
        host.set_hunger(player, 20);
    }

    /// A kick-off: the orb goes, the wizards stand in their halves, armed, and the orb drops on
    /// the centre spot after the countdown.
    fn kickoff(&mut self, ctx: &mut Ctx) {
        self.remove_orb(ctx);
        for index in 0..self.wizards.len() {
            let wizard = &self.wizards[index];
            if !ctx.is_alive(wizard.player) {
                continue;
            }
            let (feet, yaw) = common::kickoff(wizard.side, wizard.index, wizard.of);
            ctx.host
                .teleport_facing(wizard.player, vec3(feet), yaw, 0.0);
            ctx.host.clear_effects(wizard.player);
            self.arm(ctx, index);
        }
        let go = ctx.now() + common::KICKOFF_SECS * TICKS_PER_SECOND;
        self.step = Step::Kickoff(go);
        self.touches.clear();
    }

    /// The orb drops `drop` over the centre spot; false while the world cannot have it yet.
    fn drop_orb(&mut self, ctx: &mut Ctx, drop: f32) -> bool {
        self.remove_orb(ctx);
        self.orb = ctx
            .host
            .spawn_mob(self.things.orb, vec3(common::orb_spawn(drop)))
            .map(|mob| (mob.hi, mob.lo));
        self.orb.is_some()
    }

    fn remove_orb(&mut self, ctx: &mut Ctx) {
        if let Some((hi, lo)) = self.orb.take() {
            ctx.host.remove_mob(MobId { hi, lo });
        }
    }

    /// Lays the pitch and the goals again as the worldgen laid them.
    fn restore(&self, ctx: &mut Ctx) {
        for (zone, cell) in common::restore() {
            ctx.host.fill(region(zone), self.things.block_of(cell));
        }
    }

    /// Notes the last touch of the orb, if it is new.
    fn follow_touches(&mut self, ctx: &mut Ctx) {
        let Some((player, ago)) = self
            .orb
            .and_then(|(hi, lo)| ctx.host.touched_by(MobId { hi, lo }))
        else {
            return;
        };
        let Some(side) = self.side_of(player) else {
            return;
        };
        let tick = ctx.now().saturating_sub(u64::from(ago));
        match self.touches.last_mut() {
            Some(last) if last.player == player => last.tick = last.tick.max(tick),
            _ => {
                self.touches.push(Touch { player, side, tick });
                if self.touches.len() > TOUCHES_KEPT {
                    self.touches.remove(0);
                }
            }
        }
    }

    /// The orb went into the goal of `conceding`: a goal for the other side, its scorer's (or an
    /// own goal), and the cheers.
    fn goal(&mut self, ctx: &mut Ctx, conceding: usize, at: Vec3) {
        let now = ctx.now();
        let side = common::scoring_side(conceding);
        self.goals[side] += 1;
        let credit = common::scorer(&self.touches, conceding);
        let scorer = credit.map(|(touch, _)| touch);
        let own = scorer.is_some_and(|touch| touch.side == conceding);
        if let Some((touch, assist)) = credit.filter(|_| !own) {
            if let Some(i) = self.index_of(touch.player) {
                self.wizards[i].goals += 1;
            }
            if let Some(i) = assist.and_then(|assist| self.index_of(assist.player)) {
                self.wizards[i].assists += 1;
            }
        }
        // a flash of ether in the net, which throws who stands there
        ctx.host.explode(&Blast {
            at,
            power: 2.5,
            breaks: false,
            only: None,
            hurts: false,
            stops: Vec::new(),
        });
        self.remove_orb(ctx);
        let [braise, givre] = self.goals.map(|g| g.to_string());
        let name = scorer.map_or_else(|| "?".to_string(), |touch| ctx.name(touch.player));
        let assist = credit
            .and_then(|(_, assist)| assist)
            .filter(|_| !own)
            .map(|assist| ctx.name(assist.player));
        let title = client::lang(if own { "orb.own_goal" } else { "orb.goal" }, &[]);
        let subtitle = client::lang("orb.goal.score", &[&name, &braise, &givre]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &subtitle);
            let sound = match self.side_of(player) {
                Some(s) if s == side => "ui/victory",
                Some(_) => "ui/refused",
                None => "ui/click",
            };
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        }
        client::play_sound("ui/boss_bar", middle(), 1.0);
        let line = match (own, assist) {
            (true, _) => client::lang("orb.chat.own_goal", &[&name, &braise, &givre]),
            (false, Some(assist)) => {
                client::lang("orb.chat.goal_assist", &[&name, &assist, &braise, &givre])
            }
            (false, None) => client::lang("orb.chat.goal", &[&name, &braise, &givre]),
        };
        ctx.tell_all_lang(&line);
        self.step = Step::Goal(now + common::GOAL_SECS * TICKS_PER_SECOND);
    }

    /// A tick of play: the touches, then where the orb is: a goal, out, or lost.
    fn play(&mut self, ctx: &mut Ctx) {
        self.played += 1;
        self.follow_touches(ctx);
        let at = self
            .orb
            .and_then(|(hi, lo)| ctx.host.mob_position(MobId { hi, lo }));
        let Some(at) = at else {
            // gone (a mod's removal, an unloaded chunk): it drops again
            self.drop_orb(ctx, common::OUT_DROP);
            return;
        };
        match common::check_orb([at.x, at.y, at.z]) {
            OrbCheck::Play => {}
            OrbCheck::Goal(conceding) => self.goal(ctx, conceding, at),
            OrbCheck::Out => {
                self.remove_orb(ctx);
                let text = client::lang("orb.out", &[]);
                for player in ctx.connected() {
                    ctx.host.action_bar_lang(player, &text);
                }
                client::play_sound("ui/click", middle(), 1.0);
                self.step = Step::Out(ctx.now() + common::OUT_SECS * TICKS_PER_SECOND);
            }
        }
        if !self.golden && common::golden_goal(self.goals, self.played) {
            self.golden = true;
            for player in ctx.connected() {
                ctx.host
                    .show_title(player, "orb.golden_goal", "orb.golden_goal.rule");
            }
            client::play_sound("ui/enchant", middle(), 1.0);
        }
    }

    fn decided(&self) -> bool {
        common::decided(self.goals, self.needed, self.played)
    }
}

impl Game for Match {
    fn setup(_: &mut Registry) -> Self {
        // the wizards fight with their spells alone: no hunger, no mob, nothing dropped, no
        // harm from a fall (the updrafts and the shadow steps), the blasts break the pitch (laid
        // again after each goal), never the walls; the moves of the body stay
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            ("blast_breaking", true),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        let shields: Vec<Region> = common::shields().into_iter().map(region).collect();
        world::set_blast_shields(&shields);
        Match {
            things: Things {
                staff: item(common::STAFF_ITEM),
                sceptre: item(common::SCEPTRE_ITEM),
                orb: mob(common::ORB_MOB),
                air: AIR,
                grass: block(common::GRASS_BLOCK),
                dirt: block(common::DIRT_BLOCK),
                bedrock: block(common::BEDROCK_BLOCK),
                line: block(common::LINE_BLOCK),
                rune: block(common::RUNE_BLOCK),
                wall: block(common::WALL_BLOCK),
                glass: block(common::GLASS_BLOCK),
                gold: block(common::GOLD_BLOCK),
                sides: common::SIDE_BLOCKS.map(block),
                nets: common::NET_BLOCKS.map(block),
            },
            step: Step::Over,
            goals: [0; 2],
            needed: common::GOALS_DEFAULT,
            played: 0,
            golden: false,
            two_sides: true,
            wizards: Vec::new(),
            orb: None,
            touches: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let spawn = vec3(common::WAITING_SPAWN);
        let mut settings = Settings::new("orb.name", 2, 8, spawn);
        // The roll and the slide, lent and locked: no wings nor boots of one's own
        // (`docs/design/accessories.md`)
        settings.loadout = Some(loadouts::RUNNER.map(item).to_vec());
        settings.stage = middle();
        settings.stage_radius = (common::HALF_LENGTH + 4) as f32;
        settings.teams = common::SIDE_NAMES.map(String::from).to_vec();
        settings.intro_goal = "orb.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::STAFF_ITEM, "orb.intro.glyphs"),
            rule("ether_orb_spawn_egg", "orb.intro.shoot"),
            rule(common::RUNE_BLOCK, "orb.intro.knock"),
        ];
        settings
    }

    fn options(&self) -> Vec<GameOption> {
        let choices = [
            ("3", "orb.option.goals.3"),
            ("5", "orb.option.goals.5"),
            ("7", "orb.option.goals.7"),
        ];
        vec![GameOption::new(GOALS, "orb.option.goals", &choices).with_default("5")]
    }

    /// A match lasts up to 8 minutes: never a series.
    fn has_series(&self) -> bool {
        false
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.needed = common::goals_needed(ctx.option(GOALS));
        self.goals = [0; 2];
        self.played = 0;
        self.golden = false;
        let players = ctx.alive();
        let sides: Vec<usize> = players
            .iter()
            .enumerate()
            .map(|(i, &p)| ctx.team_of(p).unwrap_or(i) % 2)
            .collect();
        self.wizards = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Wizard {
                player,
                side: sides[i],
                index: sides[..i].iter().filter(|&&s| s == sides[i]).count(),
                of: sides.iter().filter(|&&s| s == sides[i]).count(),
                goals: 0,
                assists: 0,
                knockouts: 0,
            })
            .collect();
        self.two_sides = self.sides_present(ctx).iter().all(|&here| here);
        let sceptre = self.sceptre_side();
        for wizard in &self.wizards {
            let player = wizard.player;
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.set_build_zones(player, Some(&[]));
            let comeback = common::comeback(wizard.side, wizard.index);
            ctx.host.set_spawn(player, Some(vec3(comeback)));
            let side = common::SIDE_NAMES[wizard.side].to_lowercase();
            let key = if sceptre == Some(wizard.side) {
                format!("orb.you_{side}.sceptre")
            } else {
                format!("orb.you_{side}")
            };
            ctx.host.action_bar_lang(player, &client::lang(&key, &[]));
        }
        ctx.tell_all_lang(&client::lang(
            "orb.chat.welcome",
            &[&self.needed.to_string()],
        ));
        self.restore(ctx);
        self.kickoff(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        let step = self.step;
        match step {
            Step::Kickoff(go) if now >= go => {
                if self.drop_orb(ctx, common::KICKOFF_DROP) {
                    self.step = Step::Play;
                    for player in ctx.connected() {
                        ctx.host.show_title(player, "minigame.go", "");
                    }
                    client::play_sound("ui/enchant", middle(), 1.0);
                }
            }
            Step::Kickoff(go) => {
                // 3, 2, 1, from the first tick of the countdown
                let left = go - now;
                if left % TICKS_PER_SECOND == TICKS_PER_SECOND - 1 {
                    let count = left.div_ceil(TICKS_PER_SECOND).to_string();
                    for player in ctx.connected() {
                        ctx.host.show_title(player, &count, "");
                        ctx.host.play_sound_for(player, "ui/click", 1.0, 1.0);
                    }
                }
            }
            Step::Play => {
                self.play(ctx);
                if self.step == Step::Play && self.decided() {
                    self.remove_orb(ctx);
                    self.step = Step::Over;
                }
            }
            Step::Goal(until) if now >= until => {
                if self.decided() {
                    self.step = Step::Over;
                } else {
                    self.restore(ctx);
                    self.kickoff(ctx);
                }
            }
            Step::Out(until) if now >= until && self.drop_orb(ctx, common::OUT_DROP) => {
                self.step = Step::Play;
            }
            _ => {}
        }
    }

    /// A wizard knocked out by the other side counts for its knocker, and comes back at once
    /// before its goal (`on_respawn`).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let side = self.side_of(player);
        if let Some(k) = killer.and_then(|k| self.index_of(k)) {
            if Some(self.wizards[k].side) != side {
                self.wizards[k].knockouts += 1;
                let name = ctx.name(player);
                let knocker = ctx.name(self.wizards[k].player);
                let text = client::lang("orb.knocked_out", &[&knocker]);
                ctx.host.action_bar_lang(player, &text);
                let text = client::lang("orb.knocked", &[&name]);
                ctx.host.action_bar_lang(self.wizards[k].player, &text);
            }
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        if let Some(index) = self.index_of(player) {
            self.arm(ctx, index);
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over
            || (self.two_sides && !self.sides_present(ctx).iter().all(|&here| here))
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose wizards all left ranks after the other
        let present = self.sides_present(ctx);
        let keys =
            [0, 1].map(|side| self.goals[side] + if present[side] { self.needed * 2 } else { 0 });
        let places = common::placements(keys);
        self.wizards
            .iter()
            .map(|wizard| Standing {
                player: wizard.player,
                placement: places[wizard.side],
                won: common::won(places[wizard.side], places),
                score: i64::from(self.goals[wizard.side]),
                time_ms: None,
            })
            .collect()
    }

    /// A match begins, or the players chose to play again: the orb goes, the glyphs lent are
    /// taken back, the pitch is laid again, and the match forgets its wizards; `on_start` sets
    /// the rest again.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.remove_orb(ctx);
        for player in ctx.connected() {
            ctx.host.set_glyphs(player, &[]);
        }
        self.restore(ctx);
        self.goals = [0; 2];
        self.played = 0;
        self.golden = false;
        self.wizards.clear();
        self.touches.clear();
        self.step = Step::Over;
    }

    /// The time left (or the golden goal's), red at its end, and the goals of each side.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mine = self.side_of(viewer);
        let entries = (0..2)
            .map(|side| HudEntry {
                label: common::SIDE_NAMES[side].to_string(),
                value: self.goals[side].to_string(),
                color: COLOURS[side],
                you: mine == Some(side),
                out: false,
            })
            .collect();
        let _ = ctx;
        let (left, objective) = if self.golden {
            (common::overtime_left(self.played), "orb.hud.golden_goal")
        } else {
            (common::left_ticks(self.played), "orb.hud.objective")
        };
        Some(RoundHud {
            clock: common::clock(left),
            urgent: self.golden || left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: objective.to_string(),
        })
    }

    /// The player's own goals, assists and knock-outs, for the trophies and the challenges of the
    /// hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(wizard) = self.wizards.iter().find(|w| w.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("goals".to_string(), i64::from(wizard.goals)),
            ("assists".to_string(), i64::from(wizard.assists)),
            ("knockouts".to_string(), i64::from(wizard.knockouts)),
        ]
    }

    /// The goals of the player's side.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "orb.results.goals".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .wizards
            .iter()
            .map(|wizard| Row {
                name: ctx.name(wizard.player),
                side: wizard.side,
                goals: wizard.goals,
                assists: wizard.assists,
                knockouts: wizard.knockouts,
            })
            .collect();
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        common::sidebar(self.goals, self.needed, self.played, &rows, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Match>);
