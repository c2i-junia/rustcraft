//! The Descent's gameplay, as the pack's `gameplay.wasm`: a run of the kit of the mini-games
//! (`docs/MINIGAMES.md`) where a cordée of 1 to 4 players goes down the five levels of the
//! Abyss under its camp, saved maps of the pack laid when the mod starts and put back as saved
//! before each run (the kit's `Arena`).
//!
//! A shared ember burns a second a second: the ember hearts of the halls feed it, a guardian
//! beaten rekindles it, and once it is out the run is lost with its loot. In each level the
//! cordée gathers the relics of the hall (its loot, worth more the deeper), fights its lesser
//! mobs, then crosses the threshold, which wakes the guardian (the kit's `BossFight`, its bar at
//! the top of the screen). The guardian beaten leaves its hoard, and the cordée chooses
//! together: everyone on the rope climbs back to the camp with the loot, everyone on the well
//! goes one level deeper. A player who falls waits in the cairn of the level, behind glass; a
//! living partner standing on the brazier beside it brings it back, for half the loot. The run
//! is lost when every player of the cordée has fallen. The danger grows with the cordée: one
//! more mob in each hall and in each escort per player past the first; a player alone strikes
//! harder.

mod bots;

use common::{Outcome, Row, LEVELS, LEVEL_DEFS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::hud::GOLD;
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Arena, BarColour, BossFight, BossState, Ctx, Game, MiniGame, ModHost, ResultLine,
    Settings, Standing,
};
use rustcraft_modapi::client::{BossBar, BossColour, HudEntry, RoundHud, Verdict};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;

/// The height of a player, its position being the middle of its body.
const PLAYER_HEIGHT: f32 = 1.8;
/// How long an effect of the run lasts: the whole of it.
const RUN_EFFECT_TICKS: u32 = 72_000;
/// The ticks between two lines of the action bar that repeat.
const NOTICE_TICKS: u64 = 10;

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn lang(key: &str, args: &[String]) -> LangText {
    LangText {
        key: key.to_string(),
        args: args.to_vec(),
    }
}

fn no_text() -> LangText {
    lang("", &[])
}

/// Where the run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The cordée goes through the hall, the guardian asleep.
    Explore,
    /// Someone crossed the threshold: the guardian fights.
    Guardian,
    /// The guardian is beaten: the cordée chooses between the rope and the well.
    Camp,
    /// The run is over (or not begun).
    Over,
}

/// What the cordée chooses at the camp of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Choice {
    Rope,
    Well,
}

/// A player of the cordée.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Roped {
    player: PlayerId,
    /// It fell, and waits in the cairn for a revive.
    fallen: bool,
    /// The partners it brought back.
    revives: u32,
}

/// The gear of the cordée.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Gear {
    sword: ItemId,
    bow: ItemId,
    arrows: ItemId,
    chestplate: ItemId,
    helmet: ItemId,
}

#[derive(Serialize, Deserialize)]
struct Descent {
    camp: Arena,
    rooms: Vec<Arena>,
    gear: Gear,
    step: Step,
    /// The level the cordée is in, 0 the first.
    level: usize,
    /// The ember left, in ticks.
    ember: u64,
    /// The loot carried, and what was brought up at the end.
    loot: u32,
    banked: u32,
    outcome: Option<Outcome>,
    guardians: u32,
    cordee: Vec<Roped>,
    /// Which pickups of the level were taken: its relics, then its embers.
    taken: Vec<bool>,
    fight: Option<BossFight>,
    /// The mobs of the level, as their ids, and those still to come (their chunks loading).
    mobs: Vec<(u64, u64)>,
    pending: Vec<(MobKind, [f32; 3])>,
    /// The living player on the brazier, and since when.
    brazier: Option<(PlayerId, u64)>,
    /// What everyone stands on at the camp, and since when.
    choice: Option<(Choice, u64)>,
    /// Whether the cordée was told its ember is dying.
    warned: bool,
}

impl Descent {
    fn roped(&self, player: PlayerId) -> Option<&Roped> {
        self.cordee.iter().find(|r| r.player == player)
    }

    fn roped_mut(&mut self, player: PlayerId) -> Option<&mut Roped> {
        self.cordee.iter_mut().find(|r| r.player == player)
    }

    fn is_fallen(&self, player: PlayerId) -> bool {
        self.roped(player).is_some_and(|r| r.fallen)
    }

    /// The players of the cordée still in the run, fallen or not.
    fn present(&self, ctx: &Ctx) -> Vec<PlayerId> {
        self.cordee
            .iter()
            .map(|r| r.player)
            .filter(|&p| ctx.is_alive(p))
            .collect()
    }

    /// The players of the cordée on their feet.
    fn standing(&self, ctx: &Ctx) -> Vec<PlayerId> {
        self.cordee
            .iter()
            .filter(|r| !r.fallen && ctx.is_alive(r.player))
            .map(|r| r.player)
            .collect()
    }

    /// The feet of `player` in the coordinates of the room of the level.
    fn local_feet(&self, ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        let feet = [at.x, at.y - PLAYER_HEIGHT / 2.0, at.z];
        Some(common::local(self.level, feet))
    }

    fn entry(&self, ctx: &Ctx) -> Vec3 {
        self.rooms[self.level]
            .mark(ctx.host, "enter")
            .unwrap_or_else(|| vec3(common::world_feet(self.level, common::ENTRY)))
    }

    fn arm(&self, ctx: &mut Ctx, player: PlayerId) {
        let gear = self.gear;
        ctx.host.clear_inventory(player);
        ctx.host.clear_effects(player);
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.set_slot(player, 0, gear.sword, 1);
        ctx.host.set_slot(player, 1, gear.bow, 1);
        ctx.host.set_slot(player, 8, gear.arrows, 24);
        ctx.host.select_slot(player, 0);
        ctx.host.equip(player, gear.chestplate);
        ctx.host.equip(player, gear.helmet);
        ctx.host.set_health(player, 20);
        if self.cordee.len() == 1 {
            // alone, the blows strike harder
            ctx.host
                .add_effect(player, Effect::Strength, 1, RUN_EFFECT_TICKS);
        }
    }

    /// `player` waits in the cairn of the level, out of harm's way, with nothing in hand.
    fn to_cairn(&self, ctx: &mut Ctx, player: PlayerId) {
        let cairn = vec3(common::cairn_feet(self.level));
        ctx.host.set_spawn(player, Some(cairn));
        ctx.host.clear_inventory(player);
        ctx.host.clear_effects(player);
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host
            .add_effect(player, Effect::Regeneration, 2, RUN_EFFECT_TICKS);
        ctx.host
            .add_effect(player, Effect::FireResistance, 1, RUN_EFFECT_TICKS);
        ctx.host.teleport_facing(player, cairn, 270.0, 0.0);
    }

    fn tell_all(&self, ctx: &mut Ctx, key: &str, args: &[String]) {
        let text = lang(key, args);
        for player in ctx.connected() {
            ctx.host.tell_lang(player, &text);
        }
    }

    fn title_all(&self, ctx: &mut Ctx, title: &LangText, subtitle: &LangText) {
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, title, subtitle);
        }
    }

    fn sound_all(&self, ctx: &mut Ctx, name: &str, pitch: f32) {
        for player in ctx.connected() {
            ctx.host.play_sound_for(player, name, 1.0, pitch);
        }
    }

    /// Takes the mobs of the level away, the guardian's fight with them.
    fn clear_mobs(&mut self, ctx: &mut Ctx) {
        for (hi, lo) in self.mobs.drain(..) {
            ctx.host.remove_mob(MobId { hi, lo });
        }
        self.pending.clear();
        if let Some(mut fight) = self.fight.take() {
            fight.end(ctx.host);
        }
    }

    /// The cordée comes down into `level`: the living at its entry, healed, the fallen in its
    /// cairn, and its hall's mobs on their way.
    fn enter_level(&mut self, ctx: &mut Ctx, level: usize) {
        self.clear_mobs(ctx);
        self.level = level;
        self.step = Step::Explore;
        self.taken = vec![false; 7];
        self.brazier = None;
        self.choice = None;
        let def = &LEVEL_DEFS[level];
        let count = common::hall_mobs(self.cordee.len());
        self.pending = def.mobs[..count]
            .iter()
            .map(|&cell| (mob(def.lesser), common::world_feet(level, cell)))
            .collect();
        let entry = self.entry(ctx);
        for player in self.present(ctx) {
            if self.is_fallen(player) {
                self.to_cairn(ctx, player);
            } else {
                ctx.host.set_spawn(player, Some(entry));
                ctx.host
                    .teleport_facing(player, entry, common::NORTH_YAW, 0.0);
                ctx.host.set_health(player, 20);
            }
        }
        let title = lang(&format!("descent.level.{}", level + 1), &[]);
        let depth = lang("descent.depth", &[common::depth_m(level).to_string()]);
        self.title_all(ctx, &title, &depth);
        self.sound_all(ctx, "ui/depth", 1.0 - level as f32 * 0.08);
    }

    /// Makes the mobs on their way appear, those whose chunk is loaded.
    fn spawn_pending(&mut self, ctx: &mut Ctx) {
        let mut waiting = Vec::new();
        for (kind, at) in std::mem::take(&mut self.pending) {
            match ctx.host.spawn_mob(kind, vec3(at)) {
                Some(id) => self.mobs.push((id.hi, id.lo)),
                None => waiting.push((kind, at)),
            }
        }
        self.pending = waiting;
    }

    /// The relics and the embers the players on their feet pass by.
    fn pickups(&mut self, ctx: &mut Ctx) {
        let def = &LEVEL_DEFS[self.level];
        let cells: Vec<[i32; 3]> = def.relics.iter().chain(&def.embers).copied().collect();
        for player in self.standing(ctx) {
            let Some(feet) = self.local_feet(ctx, player) else {
                continue;
            };
            for (i, &cell) in cells.iter().enumerate() {
                if self.taken[i] || !common::reaches(feet, cell) {
                    continue;
                }
                self.taken[i] = true;
                world::set_block(pos(common::world_cell(self.level, cell)), AIR);
                if i < def.relics.len() {
                    self.loot += def.relic;
                    let text = lang(
                        "descent.relic",
                        &[def.relic.to_string(), self.loot.to_string()],
                    );
                    for other in ctx.connected() {
                        ctx.host.action_bar_lang(other, &text);
                    }
                    ctx.host.play_sound_for(player, "player/orb1", 1.0, 1.2);
                } else {
                    self.ember = common::rekindle(self.ember, common::EMBER_PICKUP_SECS);
                    self.warned = self.ember <= common::EMBER_LOW_SECS * TICKS_PER_SECOND;
                    let text = lang(
                        "descent.ember_found",
                        &[common::EMBER_PICKUP_SECS.to_string()],
                    );
                    for other in ctx.connected() {
                        ctx.host.action_bar_lang(other, &text);
                    }
                    ctx.host.play_sound_for(player, "mob/ember/cry1", 1.0, 1.0);
                }
            }
        }
    }

    /// A living player on the brazier brings back the first fallen after `REVIVE_TICKS`, for
    /// half the loot.
    fn brazier(&mut self, ctx: &mut Ctx, now: u64) {
        let Some(fallen) = self
            .cordee
            .iter()
            .find(|r| r.fallen && ctx.is_alive(r.player))
            .map(|r| r.player)
        else {
            self.brazier = None;
            return;
        };
        let on = self.standing(ctx).into_iter().find(|&player| {
            self.local_feet(ctx, player)
                .is_some_and(|feet| common::on_pad(feet, common::BRAZIER))
        });
        let Some(reviver) = on else {
            self.brazier = None;
            return;
        };
        let since = match self.brazier {
            Some((player, since)) if player == reviver => since,
            _ => {
                self.brazier = Some((reviver, now));
                now
            }
        };
        let cost = common::revive_cost(self.loot);
        let held = now - since;
        if held < common::REVIVE_TICKS {
            if held.is_multiple_of(NOTICE_TICKS) {
                let left = (common::REVIVE_TICKS - held).div_ceil(TICKS_PER_SECOND);
                let text = lang(
                    "descent.reviving",
                    &[ctx.name(fallen), cost.to_string(), left.to_string()],
                );
                ctx.host.action_bar_lang(reviver, &text);
                let text = lang("descent.being_revived", &[ctx.name(reviver)]);
                ctx.host.action_bar_lang(fallen, &text);
            }
            return;
        }
        self.brazier = None;
        self.loot -= cost;
        if let Some(r) = self.roped_mut(fallen) {
            r.fallen = false;
        }
        if let Some(r) = self.roped_mut(reviver) {
            r.revives += 1;
        }
        let entry = self.entry(ctx);
        ctx.host.set_spawn(fallen, Some(entry));
        self.arm(ctx, fallen);
        ctx.host.teleport_facing(
            fallen,
            vec3(common::revived_feet(self.level)),
            common::NORTH_YAW,
            0.0,
        );
        ctx.host
            .show_title_lang(fallen, &lang("descent.back", &[]), &no_text());
        let names = [ctx.name(reviver), ctx.name(fallen), cost.to_string()];
        self.tell_all(ctx, "descent.revived", &names);
        self.sound_all(ctx, "player/level_up", 1.0);
    }

    /// The first player on its feet past the threshold wakes the guardian, and its escort.
    fn threshold(&mut self, ctx: &mut Ctx) {
        let crossed = self.standing(ctx).into_iter().any(|player| {
            self.local_feet(ctx, player)
                .is_some_and(common::past_threshold)
        });
        if !crossed {
            return;
        }
        let def = &LEVEL_DEFS[self.level];
        let lair = self.rooms[self.level]
            .mark(ctx.host, "boss")
            .unwrap_or_else(|| vec3(common::world_feet(self.level, common::BOSS)));
        let title = lang(def.title, &[]);
        // its chunk not loaded yet: again at the next tick
        let Some(fight) = BossFight::spawn(
            ctx.host,
            mob(def.guardian),
            lair,
            title.clone(),
            BarColour::Braise,
        ) else {
            return;
        };
        self.fight = Some(fight);
        self.step = Step::Guardian;
        let count = common::escort(self.level, self.cordee.len());
        for &cell in &common::ESCORT[..count] {
            self.pending
                .push((mob(def.escort), common::world_feet(self.level, cell)));
        }
        self.title_all(ctx, &lang("descent.wakes", &[]), &title);
        self.sound_all(ctx, "mob/ember_mother/approach", 1.0);
    }

    /// The guardian is beaten: its hoard, the ember rekindled, its escort gone, the living
    /// healed, and the choice.
    fn beaten(&mut self, ctx: &mut Ctx) {
        let def = &LEVEL_DEFS[self.level];
        // the guardian too: no blow ends it, it stands at 0 until removed
        self.clear_mobs(ctx);
        self.loot += def.hoard;
        self.guardians += 1;
        self.ember = common::rekindle(self.ember, common::EMBER_GUARDIAN_SECS);
        self.warned = self.ember <= common::EMBER_LOW_SECS * TICKS_PER_SECOND;
        self.step = Step::Camp;
        self.choice = None;
        for player in self.standing(ctx) {
            ctx.host.set_health(player, 20);
        }
        let hoard = lang(
            "descent.hoard",
            &[def.hoard.to_string(), self.loot.to_string()],
        );
        self.title_all(ctx, &lang("descent.beaten", &[]), &hoard);
        let key = if common::has_well(self.level) {
            "descent.choose"
        } else {
            "descent.choose_last"
        };
        self.tell_all(ctx, key, &[self.loot.to_string()]);
        self.sound_all(ctx, "ui/achievement", 1.0);
    }

    /// Everyone on its feet on the same pad for `CHOICE_TICKS` chooses it.
    fn choose(&mut self, ctx: &mut Ctx, now: u64) {
        let standing = self.standing(ctx);
        let mut rope = 0;
        let mut well = 0;
        for &player in &standing {
            let Some(feet) = self.local_feet(ctx, player) else {
                continue;
            };
            if common::on_pad(feet, common::ROPE) {
                rope += 1;
            } else if common::has_well(self.level) && common::on_pad(feet, common::WELL) {
                well += 1;
            }
        }
        let all = standing.len();
        let chosen = if all > 0 && rope == all {
            Some(Choice::Rope)
        } else if all > 0 && well == all {
            Some(Choice::Well)
        } else {
            None
        };
        let since = match (chosen, self.choice) {
            (None, _) => {
                self.choice = None;
                None
            }
            (Some(choice), Some((held, since))) if held == choice => Some(since),
            (Some(choice), _) => {
                self.choice = Some((choice, now));
                Some(now)
            }
        };
        if now.is_multiple_of(NOTICE_TICKS) && (rope > 0 || well > 0) {
            let text = if common::has_well(self.level) {
                lang(
                    "descent.choice",
                    &[rope.to_string(), well.to_string(), all.to_string()],
                )
            } else {
                lang("descent.choice_last", &[rope.to_string(), all.to_string()])
            };
            for &player in &standing {
                ctx.host.action_bar_lang(player, &text);
            }
        }
        let (Some(choice), Some(since)) = (chosen, since) else {
            return;
        };
        if now - since < common::CHOICE_TICKS {
            return;
        }
        match choice {
            Choice::Rope => self.finish(ctx, Outcome::Climbed),
            Choice::Well => {
                let next = self.level + 1;
                self.enter_level(ctx, next);
            }
        }
    }

    /// The run is over: everyone back up to the camp, the loot brought up or lost.
    fn finish(&mut self, ctx: &mut Ctx, outcome: Outcome) {
        self.clear_mobs(ctx);
        self.step = Step::Over;
        self.outcome = Some(outcome);
        self.banked = if outcome == Outcome::Climbed {
            self.loot
        } else {
            0
        };
        let camp = vec3(common::WAITING_SPAWN);
        for player in ctx.connected() {
            ctx.host.set_boss_bar(player, None);
            ctx.host.clear_effects(player);
            ctx.host.set_spawn(player, Some(camp));
            ctx.host
                .teleport_facing(player, camp, common::NORTH_YAW, 0.0);
        }
        let loot = self.loot.to_string();
        let (title, subtitle, sound) = match outcome {
            Outcome::Climbed => ("descent.climbed", "descent.banked", "ui/victory"),
            Outcome::EmberOut => ("descent.ember_out", "descent.lost", "ui/refused"),
            Outcome::Wiped => ("descent.wiped", "descent.lost", "ui/refused"),
        };
        let subtitle = match subtitle {
            "descent.lost" if self.loot == 0 => "descent.lost_none",
            other => other,
        };
        self.title_all(ctx, &lang(title, &[]), &lang(subtitle, &[loot]));
        self.sound_all(ctx, sound, 1.0);
    }

    /// The ember's gauge at the top of the screen, while no guardian fights: by whole seconds,
    /// so that it is sent once a second.
    fn ember_bar(&self, ctx: &mut Ctx) {
        let max = common::EMBER_MAX_SECS * TICKS_PER_SECOND;
        let seconds = self.ember.div_ceil(TICKS_PER_SECOND) * TICKS_PER_SECOND;
        let bar = BossBar {
            title: lang("descent.ember", &[]),
            fraction: seconds as f32 / max as f32,
            colour: BossColour::Braise,
            music: false,
        };
        for player in ctx.connected() {
            ctx.host.set_boss_bar(player, Some(&bar));
        }
    }

    /// A player on its feet on a pad before its guardian is beaten is told it is barred.
    fn barred(&self, ctx: &mut Ctx, now: u64) {
        if !now.is_multiple_of(2 * NOTICE_TICKS) {
            return;
        }
        for player in self.standing(ctx) {
            let on = self.local_feet(ctx, player).is_some_and(|feet| {
                common::on_pad(feet, common::ROPE)
                    || common::has_well(self.level) && common::on_pad(feet, common::WELL)
            });
            if on {
                ctx.host
                    .action_bar_lang(player, &lang("descent.barred", &[]));
            }
        }
    }

    /// The deepest level the cordée reached, 1 the first.
    fn deepest(&self) -> usize {
        self.level + 1
    }
}

impl Game for Descent {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // the guardians and the mobs do the harm: no fight between players, no hunger, no
        // mob but the run's, no drop, no harm from a fall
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
        // laid at once, so that the players wait on the camp: their chunks get them as they load
        let [x, y, z] = common::CAMP_AT;
        let mut camp = Arena::new("camp", BlockPos { x, y, z }, 0);
        let mut rooms: Vec<Arena> = (0..LEVELS)
            .map(|level| {
                let at = common::room_at(level);
                Arena::new(&format!("level{}", level + 1), pos(at), 0)
            })
            .collect();
        for arena in std::iter::once(&mut camp).chain(rooms.iter_mut()) {
            if let Err(err) = arena.lay(&mut ModHost) {
                log::warn(&format!("a map of The Descent could not be laid: {err}"));
            }
        }
        Descent {
            camp,
            rooms,
            gear: Gear {
                sword: item("iron_sword"),
                bow: item("bow"),
                arrows: item("arrow"),
                chestplate: item("iron_chestplate"),
                helmet: item("iron_helmet"),
            },
            step: Step::Over,
            level: 0,
            ember: common::EMBER_START_SECS * TICKS_PER_SECOND,
            loot: 0,
            banked: 0,
            outcome: None,
            guardians: 0,
            cordee: Vec::new(),
            taken: vec![false; 7],
            fight: None,
            mobs: Vec::new(),
            pending: Vec::new(),
            brazier: None,
            choice: None,
            warned: false,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("descent.name", 1, 4, vec3(common::WAITING_SPAWN));
        settings.intro_goal = "descent.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::RELIC_BLOCK, "descent.intro.loot"),
            rule(common::FIRE_BLOCK, "descent.intro.revive"),
            rule(common::ROPE_BLOCK, "descent.intro.choice"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.cordee = ctx
            .alive()
            .into_iter()
            .map(|player| Roped {
                player,
                fallen: false,
                revives: 0,
            })
            .collect();
        self.ember = common::EMBER_START_SECS * TICKS_PER_SECOND;
        self.loot = 0;
        self.banked = 0;
        self.outcome = None;
        self.guardians = 0;
        self.warned = false;
        for player in ctx.alive() {
            self.arm(ctx, player);
        }
        ctx.tell_all(match self.cordee.len() {
            1 => "Alone into the Abyss: you strike harder, but nobody can revive you",
            _ => "Down together: a fallen partner waits by the brazier, and a revive costs half the loot",
        });
        self.enter_level(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        if self.step == Step::Over {
            return;
        }
        let now = ctx.now();
        self.ember = self.ember.saturating_sub(1);
        if self.ember == 0 {
            self.finish(ctx, Outcome::EmberOut);
            return;
        }
        if !self.warned && self.ember <= common::EMBER_LOW_SECS * TICKS_PER_SECOND {
            self.warned = true;
            let text = lang("descent.ember_low", &[]);
            for player in ctx.connected() {
                ctx.host.show_title_lang(player, &no_text(), &text);
            }
            self.sound_all(ctx, "mob/ember_mother/hurt", 0.7);
        }
        self.spawn_pending(ctx);
        self.pickups(ctx);
        self.brazier(ctx, now);
        match self.step {
            Step::Explore => {
                self.barred(ctx, now);
                self.threshold(ctx);
            }
            Step::Guardian => {
                self.barred(ctx, now);
                let viewers = ctx.connected();
                let state = self
                    .fight
                    .as_mut()
                    .map(|fight| fight.update(ctx.host, &viewers));
                if state == Some(BossState::Beaten) {
                    self.beaten(ctx);
                }
            }
            Step::Camp => self.choose(ctx, now),
            Step::Over => {}
        }
        if matches!(self.step, Step::Explore | Step::Camp) {
            self.ember_bar(ctx);
        }
    }

    /// A death does not put a player out: it falls, and waits in the cairn for a revive, unless
    /// nobody of the cordée is left on its feet.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if self.step != Step::Over && !self.is_fallen(player) {
            if let Some(r) = self.roped_mut(player) {
                r.fallen = true;
            }
            ctx.host
                .set_spawn(player, Some(vec3(common::cairn_feet(self.level))));
            if self.standing(ctx).is_empty() {
                ctx.host.respawn(player);
                self.finish(ctx, Outcome::Wiped);
                return;
            }
            let cost = common::revive_cost(self.loot).to_string();
            self.tell_all(ctx, "descent.fell", &[ctx.name(player), cost]);
            self.sound_all(ctx, "mob/ember_mother/cry2", 1.2);
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        if self.step == Step::Over {
            let camp = vec3(common::WAITING_SPAWN);
            ctx.host
                .teleport_facing(player, camp, common::NORTH_YAW, 0.0);
        } else if self.is_fallen(player) {
            self.to_cairn(ctx, player);
            let cost = common::revive_cost(self.loot).to_string();
            ctx.host.show_title_lang(
                player,
                &lang("descent.down", &[]),
                &lang("descent.down.wait", &[cost]),
            );
        }
    }

    /// The last one on its feet left: the others, fallen, cannot go on.
    fn on_leave(&mut self, ctx: &mut Ctx, _: PlayerId) {
        if self.step != Step::Over && self.standing(ctx).is_empty() && !self.present(ctx).is_empty()
        {
            self.finish(ctx, Outcome::Wiped);
        }
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over && self.outcome.is_some()
    }

    /// A fallen player waits in the cairn for a revive, its camera following one of the cordée
    /// still on its feet.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && !self.is_fallen(player)
    }

    /// The cordée shares its fate: all first, all won when it climbed back; the loot brought up
    /// is the score. One who left before the end comes after.
    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let climbed = self.outcome == Some(Outcome::Climbed);
        self.cordee
            .iter()
            .map(|r| {
                let here = ctx.is_alive(r.player);
                Standing {
                    player: r.player,
                    placement: if here { 1 } else { 2 },
                    won: climbed && here,
                    score: if here { i64::from(self.banked) } else { 0 },
                    time_ms: None,
                }
            })
            .collect()
    }

    /// A victory for the cordée that climbed back, a defeat for one the Abyss kept.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        self.roped(viewer)?;
        Some(
            if self.outcome == Some(Outcome::Climbed) && ctx.is_alive(viewer) {
                Verdict::Victory
            } else {
                Verdict::Defeat
            },
        )
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        if self.outcome == Some(Outcome::Climbed) && standing.won {
            ResultLine {
                score: standing.score.to_string(),
                stat: "descent.results.banked".to_string(),
            }
        } else {
            ResultLine {
                score: format!("{}/{LEVELS}", self.deepest()),
                stat: "descent.results.level".to_string(),
            }
        }
    }

    /// The guardians the cordée beat, the deepest level it reached, the loot it brought up, and
    /// the partners this player revived.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let revives = self.roped(standing.player).map_or(0, |r| r.revives);
        vec![
            ("guardians".to_string(), i64::from(self.guardians)),
            ("depth".to_string(), self.deepest() as i64),
            ("banked".to_string(), standing.score),
            ("revives".to_string(), i64::from(revives)),
        ]
    }

    /// The camp and the levels as they were saved, the mobs of the last run gone.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear_mobs(ctx);
        for arena in std::iter::once(&mut self.camp).chain(self.rooms.iter_mut()) {
            if let Err(err) = arena.lay(ctx.host) {
                ctx.host.log(&format!(
                    "a map of The Descent could not be put back: {err}"
                ));
            }
        }
        self.step = Step::Over;
        self.outcome = None;
        self.cordee.clear();
        self.level = 0;
    }

    /// The ember's time left as the clock (red when it is dying), the level, the loot, and the
    /// cordée, the fallen greyed.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mut entries = vec![
            HudEntry {
                label: "descent.hud.level".to_string(),
                value: format!("{}/{LEVELS}", self.level + 1),
                color: 0xB07CFF,
                you: false,
                out: false,
            },
            HudEntry {
                label: "descent.hud.loot".to_string(),
                value: self.loot.to_string(),
                color: GOLD,
                you: false,
                out: false,
            },
        ];
        for r in self.cordee.iter().take(4) {
            entries.push(HudEntry {
                label: ctx.name(r.player),
                value: String::new(),
                color: ctx.colour_of(r.player),
                you: r.player == viewer,
                out: r.fallen || !ctx.is_alive(r.player),
            });
        }
        let objective = if self.is_fallen(viewer) {
            "descent.hud.fallen"
        } else {
            match self.step {
                Step::Explore => "descent.hud.explore",
                Step::Guardian => "descent.hud.guardian",
                Step::Camp if common::has_well(self.level) => "descent.hud.camp",
                Step::Camp => "descent.hud.camp_last",
                Step::Over => "",
            }
        };
        Some(RoundHud {
            clock: clock(self.ember),
            urgent: self.ember <= common::EMBER_LOW_SECS * TICKS_PER_SECOND,
            entries,
            objective: objective.to_string(),
        })
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .cordee
            .iter()
            .map(|r| Row {
                name: ctx.name(r.player),
                fallen: r.fallen,
            })
            .collect();
        let viewer = self.cordee.iter().position(|r| r.player == viewer);
        common::sidebar(self.level, self.ember, self.loot, &rows, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Descent>);
