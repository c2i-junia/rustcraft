//! The Hearths' gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) on the saved map of the pack, laid with the kit's `Arena` when the mod
//! starts and put back before each round. Each team holds an island and its Hearth: while the
//! Hearth burns, a player of it who dies (or falls into the void) comes back after a few seconds
//! in the gallery; once it is out, a death is the end. The players mine veins (iron on their
//! island, gold at the forge), get iron from their Hearth's bellows, and trade with the Smith of
//! their island (a right click on him opens his offers); coal and the embers of the Ember
//! Mother, given to a Hearth with a right click, heal it.
//!
//! Two or three players hold one Hearth together against eight waves of Cinderlings, which burn
//! it while they hover near; the Ember Mother wakes at the forge with the fifth, and the siege is
//! won once the last wave and she are beaten. Four to eight play in teams of two (one of three
//! when they are odd), breaking the others' Hearths; the Ember Mother wakes at the forge at five
//! minutes, and everyone must deal with her. The last team standing wins.

use std::collections::BTreeSet;

use common::{Mode, Row, TeamScore, ISLANDS, TEAMS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::hud::GOLD;
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Arena, BarColour, BossFight, BossState, Ctx, Game, Host, MiniGame, ModHost, Phase,
    ResultLine, Settings, Standing,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::network::QueueOutcome;
use rustcraft_modapi::prelude::*;

/// The height of a player, its position being the middle of its body.
const PLAYER_HEIGHT: f32 = 1.8;

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn mob_id((hi, lo): (u64, u64)) -> MobId {
    MobId { hi, lo }
}

fn kept(mob: MobId) -> (u64, u64) {
    (mob.hi, mob.lo)
}

fn lang(key: &str, args: &[&str]) -> LangText {
    client::lang(key, args)
}

fn far(a: Vec3, b: [f32; 3]) -> f32 {
    ((a.x - b[0]).powi(2) + (a.y - b[1]).powi(2) + (a.z - b[2]).powi(2)).sqrt()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// No round: waiting, or the results.
    Idle,
    Playing {
        start: u64,
    },
    Over,
}

/// A player of the round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fighter {
    player: PlayerId,
    team: usize,
    /// When it comes back from the gallery, after a death while its Hearth burns.
    back_at: Option<u64>,
    /// The breaks it made of the others' Hearths, and whether it fought the Ember Mother to
    /// her fall.
    breaks: u32,
    mother: bool,
}

/// A team's Hearth: its health, and the order its team was put out in (0 while it stands).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Hearth {
    health: u32,
    out_order: u32,
}

/// A vein mined, growing back: its cell, when, and whether it is of gold.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Regrowth {
    at: [i32; 3],
    when: u64,
    gold: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    hearth: BlockId,
    cold: BlockId,
    iron: BlockId,
    gold: BlockId,
    spent: BlockId,
}

#[derive(Serialize, Deserialize)]
struct Hearths {
    arena: Arena,
    blocks: Blocks,
    mode: Mode,
    step: Step,
    fighters: Vec<Fighter>,
    hearths: Vec<Hearth>,
    /// The teams put out so far.
    outs: u32,
    /// The Smith of each Hearth in play.
    smiths: Vec<Option<(u64, u64)>>,
    /// The cells of the blocks the players placed: theirs to break, and given back.
    placed: BTreeSet<[i32; 3]>,
    regrowths: Vec<Regrowth>,
    /// The siege: the wave (from 1), when it came, its Cinderlings, whether it is beaten, when
    /// the next comes, and whether the siege is won.
    wave: u32,
    wave_start: u64,
    wave_mobs: Vec<(u64, u64)>,
    wave_beaten: bool,
    next_wave: Option<u64>,
    won: bool,
    /// The Ember Mother: her fight once she woke, and whether she fell.
    fight: Option<BossFight>,
    mother_due: bool,
    mother_beaten: bool,
}

impl Hearths {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.fighters.iter().position(|f| f.player == player)
    }

    fn feet(host: &dyn Host, player: PlayerId) -> Option<Vec3> {
        let at = host.position(player)?;
        Some(Vec3 {
            y: at.y - PLAYER_HEIGHT / 2.0,
            ..at
        })
    }

    /// The members of team `t` still in the round.
    fn standing(&self, ctx: &Ctx, t: usize) -> usize {
        self.fighters
            .iter()
            .filter(|f| f.team == t && ctx.is_alive(f.player))
            .count()
    }

    /// The team of `player`, if it plays.
    fn team_of(&self, player: PlayerId) -> Option<usize> {
        self.index_of(player).map(|i| self.fighters[i].team)
    }

    /// Whether `player` fights now: in the round, and not waiting to come back.
    fn fighting(&self, ctx: &Ctx, player: PlayerId) -> bool {
        self.index_of(player)
            .is_some_and(|i| self.fighters[i].back_at.is_none() && ctx.is_alive(player))
    }

    /// The wool of team `t`.
    fn wool(t: usize) -> ItemId {
        item(TEAMS[t].wool)
    }

    fn named(name: &str, team: usize) -> ItemId {
        match name {
            common::WOOL => Self::wool(team),
            name => item(name),
        }
    }

    /// The fighter `index` at its island, in survival, healed.
    fn send_home(&mut self, host: &mut dyn Host, index: usize) {
        let fighter = &mut self.fighters[index];
        fighter.back_at = None;
        let island = ISLANDS[fighter.team];
        host.teleport_facing(
            fighter.player,
            vec3(island.spawn()),
            island.spawn_yaw(),
            0.0,
        );
        host.set_game_mode(fighter.player, GameMode::Survival);
        host.set_health(fighter.player, 20);
        host.set_hunger(fighter.player, 20);
        let (low, high) = common::build_zone();
        let zone = Region {
            min: pos(low),
            max: pos(high),
        };
        host.set_build_zones(fighter.player, Some(&[zone]));
    }

    /// Lays the cells of the Hearths: lit in play, cold for the islands nobody holds.
    fn light_hearths(&self) {
        for (t, island) in ISLANDS.iter().enumerate() {
            let lit = self.hearths.get(t).is_some_and(|h| h.health > 0);
            let block = if lit {
                self.blocks.hearth
            } else {
                self.blocks.cold
            };
            world::set_block(pos(island.hearth()), block);
        }
    }

    /// Takes `damage` from the Hearth of team `t`; puts it out at 0.
    fn hurt_hearth(&mut self, ctx: &mut Ctx, t: usize, damage: u32) {
        let hearth = &mut self.hearths[t];
        if hearth.health == 0 || damage == 0 {
            return;
        }
        hearth.health = hearth.health.saturating_sub(damage);
        if hearth.health == 0 {
            self.hearth_out(ctx, t);
        }
    }

    /// The Hearth of team `t` is out: its players who die are out of the round, those waiting
    /// to come back at once.
    fn hearth_out(&mut self, ctx: &mut Ctx, t: usize) {
        self.hearths[t].health = 0;
        world::set_block(pos(ISLANDS[t].hearth()), self.blocks.cold);
        client::play_sound(
            "mob/ember_mother/cry2",
            vec3(ISLANDS[t].hearth_centre()),
            1.0,
        );
        let team = TEAMS[t].name;
        for player in ctx.connected() {
            let (title, sub) = if self.team_of(player) == Some(t) {
                (
                    lang("hearths.hearth_out.yours", &[]),
                    lang("hearths.hearth_out.no_return", &[]),
                )
            } else {
                (lang("hearths.hearth_out", &[team]), lang("", &[]))
            };
            ctx.host.show_title_lang(player, &title, &sub);
        }
        let waiting: Vec<PlayerId> = self
            .fighters
            .iter()
            .filter(|f| f.team == t && f.back_at.is_some())
            .map(|f| f.player)
            .collect();
        for player in waiting {
            if let Some(i) = self.index_of(player) {
                self.fighters[i].back_at = None;
            }
            ctx.eliminate(player);
        }
        if self.mode == Mode::Siege {
            self.finish(ctx, false);
        }
    }

    /// The round is over: what fights in it goes.
    fn finish(&mut self, ctx: &mut Ctx, won: bool) {
        self.won = won;
        self.step = Step::Over;
        self.clear_mobs(ctx.host);
        let key = match (self.mode, won) {
            (Mode::Siege, true) => "hearths.siege_won",
            (Mode::Siege, false) => "hearths.siege_lost",
            _ => "hearths.game_over",
        };
        // a siege is won or lost by everyone; the results of teams tell each its own
        let sound = match (self.mode, won) {
            (Mode::Siege, true) => Some("ui/victory"),
            (Mode::Siege, false) => Some("ui/refused"),
            _ => None,
        };
        for player in ctx.connected() {
            ctx.host
                .show_title_lang(player, &lang(key, &[]), &lang("", &[]));
            if let Some(sound) = sound {
                ctx.host.play_sound_for(player, sound, 1.0, 1.0);
            }
        }
    }

    /// Removes the Cinderlings of the waves, the Ember Mother and the Smiths.
    fn clear_mobs(&mut self, host: &mut dyn Host) {
        for mob in self.wave_mobs.drain(..) {
            host.remove_mob(mob_id(mob));
        }
        if let Some(mut fight) = self.fight.take() {
            fight.end(host);
        }
        for smith in self.smiths.drain(..).flatten() {
            host.remove_mob(mob_id(smith));
        }
    }

    /// The players back from the gallery whose time came, and those fallen into the void.
    fn players(&mut self, ctx: &mut Ctx, now: u64) {
        for index in 0..self.fighters.len() {
            let fighter = &self.fighters[index];
            let player = fighter.player;
            let dead = ctx.member(player).is_none_or(|member| member.dead);
            if !ctx.is_alive(player) || dead {
                continue;
            }
            match fighter.back_at {
                Some(when) if now >= when => {
                    self.send_home(ctx.host, index);
                    ctx.host.action_bar_lang(player, &lang("hearths.back", &[]));
                }
                Some(when) => {
                    let left = (when - now).div_ceil(TICKS_PER_SECOND).to_string();
                    if (when - now).is_multiple_of(TICKS_PER_SECOND) {
                        ctx.host
                            .action_bar_lang(player, &lang("hearths.back_in", &[&left]));
                    }
                }
                None => {
                    let fell = Self::feet(ctx.host, player).is_some_and(|at| at.y < common::FALL_Y);
                    if fell {
                        // the void kills: `on_death` then brings it back, or puts it out
                        ctx.host.set_health(player, 0);
                    }
                }
            }
        }
    }

    /// The bellows of the Hearths: an iron ingot to each player who fights.
    fn bellows(&self, ctx: &mut Ctx) {
        let iron = item("iron_ingot");
        for fighter in &self.fighters {
            if fighter.back_at.is_none()
                && ctx.is_alive(fighter.player)
                && self.hearths[fighter.team].health > 0
            {
                ctx.host.give_item(fighter.player, iron, 1);
            }
        }
    }

    /// The veins whose time came grow back.
    fn regrow(&mut self, now: u64) {
        let blocks = self.blocks;
        self.regrowths.retain(|vein| {
            if now < vein.when {
                return true;
            }
            let ore = if vein.gold { blocks.gold } else { blocks.iron };
            !world::set_block(pos(vein.at), ore)
        });
    }

    /// Once a second: the Hearths in play stand (the Ember Mother burns what is in her way),
    /// the veins not mined are there, and each Smith in his stall.
    fn upkeep(&mut self, ctx: &mut Ctx) {
        for (t, hearth) in self.hearths.iter().enumerate() {
            let at = pos(ISLANDS[t].hearth());
            if hearth.health > 0 && world::get_block(at) != self.blocks.hearth {
                world::set_block(at, self.blocks.hearth);
            }
        }
        let growing: Vec<[i32; 3]> = self.regrowths.iter().map(|r| r.at).collect();
        let veins = (0..self.hearths.len())
            .flat_map(|t| {
                ISLANDS[t]
                    .veins()
                    .into_iter()
                    .map(|at| (at, self.blocks.iron))
            })
            .chain(
                common::gold_veins()
                    .into_iter()
                    .map(|at| (at, self.blocks.gold)),
            );
        for (at, ore) in veins.collect::<Vec<_>>() {
            if !growing.contains(&at) && world::get_block(pos(at)) != ore {
                world::set_block(pos(at), ore);
            }
        }
        let smith = mob("smith");
        for t in 0..self.smiths.len() {
            let here = self.smiths[t].is_some_and(|id| ctx.host.mob_health(mob_id(id)).is_some());
            if !here {
                self.smiths[t] = ctx
                    .host
                    .spawn_mob(smith, vec3(ISLANDS[t].smith_feet()))
                    .map(kept);
            }
        }
    }

    /// The Cinderlings near each Hearth, and the Ember Mother, burn it.
    fn burn(&mut self, ctx: &mut Ctx) {
        let cinderling = mob("cinderling");
        let mother = self
            .fight
            .as_ref()
            .filter(|_| !self.mother_beaten)
            .and_then(|fight| mobs::position(fight.mob()));
        for t in 0..self.hearths.len() {
            if self.hearths[t].health == 0 {
                continue;
            }
            let centre = ISLANDS[t].hearth_centre();
            let mut damage = mobs::count(cinderling, vec3(centre), common::BURN_REACH);
            if mother.is_some_and(|at| far(at, centre) <= common::BURN_REACH) {
                damage += common::MOTHER_BURN;
            }
            if damage == 0 {
                continue;
            }
            self.hurt_hearth(ctx, t, damage);
            let health = self.hearths[t].health.to_string();
            for fighter in self.fighters.iter().filter(|f| f.team == t) {
                ctx.host
                    .action_bar_lang(fighter.player, &lang("hearths.burning", &[&health]));
            }
        }
    }

    /// The Ember Mother wakes at the forge; tried again each second until she comes.
    fn wake_mother(&mut self, ctx: &mut Ctx) {
        let title = lang("mob.EmberMother", &[]);
        self.fight = BossFight::summon(
            ctx.host,
            vec3(common::MOTHER_FEET),
            title,
            BarColour::Braise,
        );
        if self.fight.is_none() {
            ctx.host.log("the Ember Mother could not be summoned yet");
            return;
        }
        self.mother_due = false;
        client::play_sound("mob/ember_mother/cry1", vec3(common::MOTHER_FEET), 1.0);
        for player in ctx.connected() {
            ctx.host.show_title_lang(
                player,
                &lang("hearths.mother.wakes", &[]),
                &lang("hearths.mother.wakes.sub", &[]),
            );
        }
    }

    /// Her bar to everyone while she fights; her embers to those who fought her once she falls.
    fn follow_mother(&mut self, ctx: &mut Ctx) {
        let viewers = ctx.connected();
        let Some(fight) = self.fight.as_mut().filter(|_| !self.mother_beaten) else {
            return;
        };
        if fight.update(ctx.host, &viewers) != BossState::Beaten {
            return;
        }
        self.mother_beaten = true;
        let ember = item("mother_ember");
        for index in 0..self.fighters.len() {
            let player = self.fighters[index].player;
            let near = ctx
                .host
                .position(player)
                .is_some_and(|at| far(at, common::MOTHER_FEET) <= common::MOTHER_REACH);
            if self.fighting(ctx, player) && near {
                self.fighters[index].mother = true;
                ctx.host.give_item(player, ember, common::MOTHER_EMBERS);
            }
        }
        for player in ctx.connected() {
            ctx.host.show_title_lang(
                player,
                &lang("hearths.mother.falls", &[]),
                &lang("hearths.mother.falls.sub", &[]),
            );
            ctx.host.play_sound_for(player, "ui/achievement", 1.0, 1.0);
        }
    }

    /// A wave of the siege comes, from the void around the Hearth; the Ember Mother with the
    /// fifth.
    fn start_wave(&mut self, ctx: &mut Ctx, now: u64) {
        self.wave += 1;
        self.wave_start = now;
        self.wave_beaten = false;
        self.next_wave = None;
        let count = common::wave_size(self.wave, self.fighters.len());
        let cinderling = mob("cinderling");
        for at in ISLANDS[0].wave_spawns(count) {
            if let Some(mob) = ctx.host.spawn_mob(cinderling, vec3(at)) {
                self.wave_mobs.push(kept(mob));
            }
        }
        client::play_sound(
            "mob/cinderling/approach",
            vec3(ISLANDS[0].hearth_centre()),
            1.0,
        );
        let (wave, waves, count) = (
            self.wave.to_string(),
            common::WAVES.to_string(),
            count.to_string(),
        );
        for player in ctx.connected() {
            ctx.host.show_title_lang(
                player,
                &lang("hearths.wave", &[&wave, &waves]),
                &lang("hearths.wave.sub", &[&count]),
            );
        }
        if self.wave == common::MOTHER_WAVE {
            self.mother_due = true;
        }
    }

    /// The waves of a siege: the next after a breath once one is beaten, or once it lasted too
    /// long; won once the last is beaten and the Ember Mother fell.
    fn siege(&mut self, ctx: &mut Ctx, now: u64, elapsed: u64) {
        let host = &*ctx.host;
        self.wave_mobs
            .retain(|&mob| host.mob_health(mob_id(mob)).is_some());
        if self.wave == 0 && self.next_wave.is_none() {
            self.next_wave = Some(now + common::FIRST_WAVE_SECS * TICKS_PER_SECOND);
        }
        if self.wave > 0 && !self.wave_beaten && self.wave_mobs.is_empty() {
            self.wave_beaten = true;
            if self.wave < common::WAVES {
                self.next_wave = Some(now + common::BREATHER_SECS * TICKS_PER_SECOND);
            }
            let wave = self.wave.to_string();
            for player in ctx.connected() {
                ctx.host
                    .action_bar_lang(player, &lang("hearths.wave_held", &[&wave]));
                ctx.host.play_sound_for(player, "ui/achievement", 1.0, 1.2);
            }
        }
        let overdue = self.wave > 0
            && self.wave < common::WAVES
            && !self.wave_beaten
            && now >= self.wave_start + common::WAVE_MAX_SECS * TICKS_PER_SECOND;
        if self.next_wave.is_some_and(|at| now >= at) || overdue {
            self.start_wave(ctx, now);
        }
        if self.wave == common::WAVES && self.wave_beaten && self.mother_beaten {
            self.finish(ctx, true);
        } else if elapsed >= common::SIEGE_LIMIT_SECS * TICKS_PER_SECOND {
            self.finish(ctx, false);
        }
    }

    /// A game of teams: the Ember Mother's warning and waking, the teams put out, and its end.
    fn teams(&mut self, ctx: &mut Ctx, elapsed: u64) {
        let warn = (common::MOTHER_AT_SECS - common::MOTHER_WARN_SECS) * TICKS_PER_SECOND;
        if elapsed == warn {
            client::play_sound("weather/thunder_far1", vec3(common::MOTHER_FEET), 1.0);
            for player in ctx.connected() {
                ctx.host.show_title_lang(
                    player,
                    &lang("hearths.mother.rumbles", &[]),
                    &lang("hearths.mother.rumbles.sub", &[]),
                );
            }
        }
        if elapsed == common::MOTHER_AT_SECS * TICKS_PER_SECOND {
            self.mother_due = true;
        }
        for t in 0..self.hearths.len() {
            let out = self.hearths[t].out_order > 0;
            if !out && self.hearths[t].health == 0 && self.standing(ctx, t) == 0 {
                self.outs += 1;
                self.hearths[t].out_order = self.outs;
                let out = lang("hearths.team_out", &[TEAMS[t].name]);
                for player in ctx.connected() {
                    ctx.host.tell_lang(player, &out);
                }
            }
        }
        let standing = (0..self.hearths.len())
            .filter(|&t| self.standing(ctx, t) > 0)
            .count();
        if standing <= 1 || elapsed >= common::TEAMS_LIMIT_SECS * TICKS_PER_SECOND {
            self.finish(ctx, false);
        }
    }

    /// A right click holding coal or an ember of the Mother: given to the player's Hearth when
    /// it aims at it, it heals it.
    fn feed(
        &mut self,
        host: &mut dyn Host,
        player: PlayerId,
        used: ItemId,
        target: Option<BlockPos>,
    ) {
        if !matches!(self.step, Step::Playing { .. }) {
            return;
        }
        let Some(index) = self
            .index_of(player)
            .filter(|&i| self.fighters[i].back_at.is_none())
        else {
            return;
        };
        let t = self.fighters[index].team;
        let hearth = pos(ISLANDS[t].hearth());
        if target != Some(hearth) || self.hearths[t].health == 0 {
            host.action_bar_lang(player, &lang("hearths.feed_hint", &[]));
            return;
        }
        if self.hearths[t].health >= common::HEARTH_HEALTH {
            host.action_bar_lang(player, &lang("hearths.full", &[]));
            return;
        }
        if players::take_item(player, used, 1) == 0 {
            return;
        }
        let heat = if used == item("mother_ember") {
            common::EMBER_HEAT
        } else {
            common::COAL_HEAT
        };
        let health = &mut self.hearths[t].health;
        *health = (*health + heat).min(common::HEARTH_HEALTH);
        let health = health.to_string();
        client::play_sound("ui/anvil_use", vec3(ISLANDS[t].hearth_centre()), 0.8);
        for fighter in self.fighters.iter().filter(|f| f.team == t) {
            host.action_bar_lang(fighter.player, &lang("hearths.fed", &[&health]));
        }
    }

    /// A right click on a Smith: his offers, the wool of the player's team.
    fn trade(&self, host: &mut dyn Host, player: PlayerId, smith: MobId) {
        if !matches!(self.step, Step::Playing { .. }) {
            return;
        }
        let Some(fighter) = self
            .index_of(player)
            .map(|i| &self.fighters[i])
            .filter(|f| f.back_at.is_none())
        else {
            return;
        };
        let offers: Vec<players::TradeOffer> = common::SHOP
            .iter()
            .map(
                |&((cost, cost_count), (goods, goods_count))| players::TradeOffer {
                    cost: Self::named(cost, fighter.team),
                    cost_count,
                    goods: Self::named(goods, fighter.team),
                    goods_count,
                },
            )
            .collect();
        // the trade screen plays its own sound as it opens
        host.open_trade(player, smith, &offers);
    }
}

impl Game for Hearths {
    fn setup(reg: &mut Registry) -> Self {
        reg.on_blocks();
        // the void and the others are the danger: no hunger, no mob of its own, nothing
        // dropped (the veins and the blocks broken are given by the game), the day held
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("natural_regen", true),
            ("fall_damage", true),
            ("item_drops", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        // laid at once, so that the players wait in its gallery: its chunks get it as they load
        let [x, y, z] = common::MAP_AT;
        let mut arena = Arena::new(common::MAP_NAME, BlockPos { x, y, z }, 0);
        if let Err(err) = arena.lay(&mut ModHost) {
            log::warn(&format!("the map could not be laid: {err}"));
        }
        Hearths {
            arena,
            blocks: Blocks {
                hearth: block(common::HEARTH_BLOCK),
                cold: block(common::COLD_HEARTH_BLOCK),
                iron: block(common::IRON_VEIN_BLOCK),
                gold: block(common::GOLD_VEIN_BLOCK),
                spent: block(common::SPENT_VEIN_BLOCK),
            },
            mode: Mode::Siege,
            step: Step::Idle,
            fighters: Vec::new(),
            hearths: Vec::new(),
            outs: 0,
            smiths: Vec::new(),
            placed: BTreeSet::new(),
            regrowths: Vec::new(),
            wave: 0,
            wave_start: 0,
            wave_mobs: Vec::new(),
            wave_beaten: false,
            next_wave: None,
            won: false,
            fight: None,
            mother_due: false,
            mother_beaten: false,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("hearths.name", 2, 8, vec3(common::WAITING_SPAWN));
        settings.stage = vec3([0.5, common::FEET_Y, 0.5]);
        settings.stage_radius = common::ISLAND_DISTANCE as f32 + common::ISLAND_RADIUS;
        settings.intro_goal = "hearths.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::HEARTH_BLOCK, "hearths.intro.hearth"),
            rule("iron_ingot", "hearths.intro.smith"),
            rule("mother_ember", "hearths.intro.mother"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.fighters = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Fighter {
                player,
                team: self.mode.team_of(i),
                back_at: None,
                breaks: 0,
                mother: false,
            })
            .collect();
        self.hearths = (0..self.mode.teams())
            .map(|_| Hearth {
                health: common::HEARTH_HEALTH,
                out_order: 0,
            })
            .collect();
        self.light_hearths();
        for index in 0..self.fighters.len() {
            let Fighter { player, team, .. } = self.fighters[index];
            // a death comes back through the gallery
            ctx.host
                .set_spawn(player, Some(vec3(common::WAITING_SPAWN)));
            ctx.host
                .set_team(player, Some(&TEAMS[team].name["hearths.team.".len()..]));
            self.send_home(ctx.host, index);
            for (name, count) in common::KIT {
                ctx.host.give_item(player, Self::named(name, team), count);
            }
            let title = match self.mode {
                Mode::Siege => lang("hearths.you_siege", &[]),
                Mode::Teams(_) => lang("hearths.you_team", &[TEAMS[team].name]),
            };
            ctx.host
                .show_title_lang(player, &title, &lang("hearths.protect", &[]));
        }
        self.smiths = vec![None; self.mode.teams()];
        self.upkeep(ctx);
        let now = ctx.now();
        self.step = Step::Playing { start: now };
        let told = match self.mode {
            Mode::Siege => lang("hearths.chat.siege", &[]),
            Mode::Teams(_) => lang("hearths.chat.teams", &[]),
        };
        for player in ctx.connected() {
            ctx.host.tell_lang(player, &told);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let Step::Playing { start } = self.step else {
            return;
        };
        let now = ctx.now();
        let elapsed = now.saturating_sub(start);
        self.players(ctx, now);
        if elapsed > 0 && elapsed.is_multiple_of(common::BELLOWS_SECS * TICKS_PER_SECOND) {
            self.bellows(ctx);
        }
        self.regrow(now);
        if elapsed.is_multiple_of(TICKS_PER_SECOND) {
            self.upkeep(ctx);
            if self.mother_due {
                self.wake_mother(ctx);
            }
        }
        if elapsed > 0 && elapsed.is_multiple_of(common::BURN_EVERY) {
            self.burn(ctx);
        }
        self.follow_mother(ctx);
        if self.step != Step::Over {
            match self.mode {
                Mode::Siege => self.siege(ctx, now, elapsed),
                Mode::Teams(_) => self.teams(ctx, elapsed),
            }
        }
    }

    /// While its Hearth burns, a player comes back through the gallery; once it is out, the
    /// death puts it out of the round.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        let burns = self
            .team_of(player)
            .is_some_and(|t| self.hearths[t].health > 0);
        if burns && matches!(self.step, Step::Playing { .. }) {
            ctx.host.respawn(player);
        } else {
            ctx.eliminate(player);
            // back at once, to watch from the gallery
            ctx.host.respawn(player);
            ctx.host.show_title_lang(
                player,
                &lang("hearths.out", &[]),
                &lang("hearths.out.sub", &[]),
            );
        }
    }

    /// Back from a death, in the gallery: to its island a few seconds later.
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.set_build_zones(player, None);
        self.fighters[index].back_at = Some(ctx.now() + common::RESPAWN_SECS * TICKS_PER_SECOND);
        let left = common::RESPAWN_SECS.to_string();
        ctx.host
            .action_bar_lang(player, &lang("hearths.back_in", &[&left]));
    }

    fn on_block_placed(&mut self, _: &mut Ctx, event: BlockEvent) {
        if matches!(self.step, Step::Playing { .. }) {
            let BlockPos { x, y, z } = event.pos;
            self.placed.insert([x, y, z]);
        }
    }

    /// What a player breaks: its own blocks come back to its hand, a vein gives its ingots and
    /// grows back, an enemy's Hearth takes a blow, and the map is put back.
    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let BlockPos { x, y, z } = event.pos;
        let at = [x, y, z];
        let playing = matches!(self.step, Step::Playing { .. });
        if playing && self.placed.remove(&at) {
            if let Some(given) = rustcraft_modapi::content::item_of(event.block) {
                ctx.host.give_item(event.player, given, 1);
            }
            return;
        }
        let now = ctx.now();
        let hearth = ISLANDS.iter().position(|island| island.hearth() == at);
        if let (true, Some(t)) = (playing, hearth.filter(|&t| t < self.hearths.len())) {
            if self.hearths[t].health > 0 {
                let mine = self.team_of(event.player) == Some(t);
                if mine {
                    ctx.host
                        .action_bar_lang(event.player, &lang("hearths.own_hearth", &[]));
                } else if let Some(index) = self.index_of(event.player) {
                    self.fighters[index].breaks += 1;
                    self.hurt_hearth(ctx, t, common::BREAK_DAMAGE);
                    let health = self.hearths[t].health.to_string();
                    client::play_sound("ui/anvil_use", vec3(ISLANDS[t].hearth_centre()), 1.0);
                    ctx.host.action_bar_lang(
                        event.player,
                        &lang("hearths.hit", &[TEAMS[t].name, &health]),
                    );
                    for fighter in self.fighters.iter().filter(|f| f.team == t) {
                        ctx.host
                            .action_bar_lang(fighter.player, &lang("hearths.attacked", &[&health]));
                    }
                }
            }
            if self.hearths[t].health > 0 {
                world::set_block(event.pos, event.block);
            }
            return;
        }
        let iron_vein = (0..self.hearths.len()).any(|t| ISLANDS[t].veins().contains(&at));
        let gold_vein = common::gold_veins().contains(&at);
        let ore = (iron_vein && event.block == self.blocks.iron)
            || (gold_vein && event.block == self.blocks.gold);
        if playing && ore {
            let (given, count, secs) = if gold_vein {
                ("gold_ingot", common::GOLD_YIELD, common::GOLD_REGROW_SECS)
            } else {
                ("iron_ingot", common::IRON_YIELD, common::IRON_REGROW_SECS)
            };
            ctx.host.give_item(event.player, item(given), count);
            world::set_block(event.pos, self.blocks.spent);
            self.regrowths.push(Regrowth {
                at,
                when: now + secs * TICKS_PER_SECOND,
                gold: gold_vein,
            });
            return;
        }
        // the map stays as it is
        world::set_block(event.pos, event.block);
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        match self.mode {
            Mode::Siege => self
                .fighters
                .iter()
                .map(|fighter| Standing {
                    player: fighter.player,
                    placement: 1,
                    won: self.won,
                    score: i64::from(self.waves_held()),
                    time_ms: None,
                })
                .collect(),
            Mode::Teams(_) => {
                let scores: Vec<TeamScore> = (0..self.hearths.len())
                    .map(|t| TeamScore {
                        standing: self.standing(ctx, t) > 0,
                        out_order: self.hearths[t].out_order,
                        health: self.hearths[t].health,
                    })
                    .collect();
                let places = common::placements(&scores);
                let winners = places.iter().filter(|&&p| p == 1).count();
                self.fighters
                    .iter()
                    .map(|fighter| Standing {
                        player: fighter.player,
                        placement: places[fighter.team],
                        won: places[fighter.team] == 1 && winners == 1,
                        score: i64::from(self.hearths[fighter.team].health),
                        time_ms: None,
                    })
                    .collect()
            }
        }
    }

    /// The players chose to play again: the map as it was saved, what fought in the last round
    /// gone.
    fn reset(&mut self, ctx: &mut Ctx) {
        if let Err(err) = self.arena.lay(ctx.host) {
            ctx.host
                .log(&format!("the map could not be put back: {err}"));
        }
        self.clear_mobs(ctx.host);
        self.step = Step::Idle;
        self.fighters.clear();
        self.hearths.clear();
        self.outs = 0;
        self.placed.clear();
        self.regrowths.clear();
        self.wave = 0;
        self.wave_mobs.clear();
        self.wave_beaten = false;
        self.next_wave = None;
        self.won = false;
        self.mother_due = false;
        self.mother_beaten = false;
    }

    /// The time (left, for teams), each Hearth's health, and in a siege the wave and the
    /// Cinderlings left.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let elapsed = match self.step {
            Step::Playing { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let mine = self.team_of(viewer);
        let mut entries: Vec<HudEntry> = self
            .hearths
            .iter()
            .enumerate()
            .map(|(t, hearth)| HudEntry {
                label: match self.mode {
                    Mode::Siege => "hearths.hud.hearth".to_string(),
                    Mode::Teams(_) => TEAMS[t].name.to_string(),
                },
                value: match hearth.health {
                    0 => "hearths.hud.out".to_string(),
                    health => health.to_string(),
                },
                color: TEAMS[t].colour,
                you: mine == Some(t),
                out: hearth.health == 0 && self.standing(ctx, t) == 0,
            })
            .collect();
        let (clock_ticks, urgent, objective) = match self.mode {
            Mode::Siege => {
                entries.push(HudEntry {
                    label: "hearths.hud.wave".to_string(),
                    value: format!("{}/{}", self.wave, common::WAVES),
                    color: GOLD,
                    you: false,
                    out: false,
                });
                entries.push(HudEntry {
                    label: "hearths.hud.cinderlings".to_string(),
                    value: self.wave_mobs.len().to_string(),
                    color: 0xD4874A,
                    you: false,
                    out: false,
                });
                (elapsed, false, "hearths.hud.siege")
            }
            Mode::Teams(_) => {
                let limit = common::TEAMS_LIMIT_SECS * TICKS_PER_SECOND;
                let left = limit.saturating_sub(elapsed);
                (left, left <= 60 * TICKS_PER_SECOND, "hearths.hud.teams")
            }
        };
        Some(RoundHud {
            clock: clock(clock_ticks),
            urgent,
            entries,
            objective: objective.to_string(),
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        match self.mode {
            Mode::Siege => ResultLine {
                score: format!("{}/{}", standing.score, common::WAVES),
                stat: "hearths.results.waves".to_string(),
            },
            Mode::Teams(_) => ResultLine {
                score: standing.score.to_string(),
                stat: "hearths.results.hearth".to_string(),
            },
        }
    }

    /// The waves held, the breaks of the others' Hearths, and whether the player fought the
    /// Ember Mother to her fall.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(fighter) = self.fighters.iter().find(|f| f.player == standing.player) else {
            return Vec::new();
        };
        let waves = match self.mode {
            Mode::Siege => self.waves_held(),
            Mode::Teams(_) => 0,
        };
        vec![
            ("waves".to_string(), i64::from(waves)),
            ("breaks".to_string(), i64::from(fighter.breaks)),
            ("mother".to_string(), i64::from(fighter.mother)),
        ]
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let elapsed = match self.step {
            Step::Playing { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let mine = self.team_of(viewer);
        let names = ["Braise", "Givre", "Moss", "Amethyst"];
        let rows: Vec<Row> = self
            .hearths
            .iter()
            .enumerate()
            .map(|(t, hearth)| Row {
                name: if self.mode == Mode::Siege {
                    "Hearth"
                } else {
                    names[t]
                },
                health: hearth.health,
                players: self.standing(ctx, t),
                mine: mine == Some(t),
            })
            .collect();
        let wave = (self.mode == Mode::Siege).then_some((self.wave, self.wave_mobs.len() as u32));
        common::sidebar(&clock(elapsed), wave, &rows)
    }
}

impl Hearths {
    /// The waves the siege held: those beaten.
    fn waves_held(&self) -> u32 {
        if self.wave_beaten {
            self.wave
        } else {
            self.wave.saturating_sub(1)
        }
    }
}

/// The game, with the right clicks on the Smiths and those holding coal or an ember of the
/// Mother, which the kit does not pass on.
struct TheHearths {
    kit: MiniGame<Hearths>,
    feeds: [ItemId; 2],
}

impl TheHearths {
    fn playing(&self, player: PlayerId) -> bool {
        self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(player)
                .is_some_and(|member| member.alive())
    }
}

impl Gameplay for TheHearths {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Hearths> as Gameplay>::init(reg);
        let feeds = [item("coal"), item("mother_ember")];
        for fed in feeds {
            reg.on_use_item(fed);
        }
        reg.on_use_mob(mob("smith"));
        TheHearths { kit, feeds }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        if self.playing(event.player) && self.feeds.contains(&event.item) {
            self.kit
                .game_mut()
                .feed(&mut ModHost, event.player, event.item, event.target);
        }
    }

    fn use_mob(&mut self, event: MobUseEvent) {
        if self.playing(event.player) {
            self.kit.game().trade(&mut ModHost, event.player, event.mob);
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        Gameplay::command(&mut self.kit, name, args, player)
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

    fn report_result(&mut self, credited: Result<Vec<rustcraft_modapi::network::Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(TheHearths);
