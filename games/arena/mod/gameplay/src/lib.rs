//! The Cage's gameplay (the pack `arena`), as the pack's `gameplay.wasm`: a round of the kit of the
//! mini-games (`docs/MINIGAMES.md`) in rounds of its own, on a floor over the void ringed by a low
//! rim. Before each round every player chooses one of five kits by standing on its pedestal in its
//! base (blade, bow, frost, ember, shield); then the fight: a player knocked off the cage, or
//! killed, is out of the round, and the last side standing wins it, as does a side that holds the
//! gold zone at the centre alone for 8 s. Each hit a player takes knocks it back farther than the
//! last (`players::launch`): a few hits stay within the rim, many fly over it.
//!
//! The engine tells a mod no hit: the game reads each player's health each tick, and a fall of 2
//! or more is a hit, by the nearest player of another side. Two players play the best of 7
//! rounds; an even count from four, two teams to 3 rounds won; an odd count, each for itself.
//! The option Length of the waiting room makes it short: 2 rounds won, whatever the count.
//!
//! The option Rules of the waiting room plays a Duel instead (`docs/rfcs/combat.md`, F4): two
//! players under crossing blades, the best of 3 rounds, each fought to the death on the same
//! cage with the same kits, without the knock back of the hits nor the centre; at the time, the
//! one with more health takes the round. The side panel keeps the duels each player won on this
//! server, from a game to the next.
//!
//! The frost's shard and the ember are the game's own: a right click with one (`reg.on_use_item`,
//! which the kit does not pass on: the mod is a `Cage` around the `MiniGame<Cages>`) bursts or
//! dashes.

mod bots;

use common::{Capture, Kit, Mode, Outcome, Row, FLOOR_Y};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    loadouts, options, rule, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine,
    Settings, Standing, COLOURS, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::network::{Credit, QueueOutcome};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;

/// Where the sounds of the whole map are played from: over the zone, heard in the gallery too.
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: (FLOOR_Y + 4) as f32,
    z: 0.5,
};
/// How often the capture bar and the hints are shown again, in ticks.
const SHOW_EVERY: u64 = 10;
/// The scores the bar at the top shows at most (`hud::MAX_ENTRIES`).
const HUD_ENTRIES: usize = 6;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The players choose their kits in their bases until the tick given.
    Choose(u64),
    /// The round is fought.
    Fight,
    /// A round is over; the next starts at the tick given.
    Between(u64),
    /// The game is decided: the round of the kit is over.
    Over,
}

/// A player of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fighter {
    player: PlayerId,
    side: usize,
    /// Its place among the players of its base, and how many they are.
    index: usize,
    of: usize,
    kit: Kit,
    /// The hits it took this round, the players it put out in the game, and whether it is out
    /// of this round.
    hits: u32,
    outs: u32,
    down: bool,
    /// Its health and the hits its guard met (`players::parries`) last tick, and who hit it last
    /// this round.
    health: u32,
    #[serde(default)]
    parries: u32,
    hit_by: Option<PlayerId>,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Cages {
    mode: Mode,
    /// The rounds a side must win to take the game: the mode's, or `common::SHORT_WINS`.
    needed: u32,
    step: Step,
    /// The round, 0 for the first, the rounds played, and the tick the fight began at.
    round: u32,
    played: u32,
    fight_start: u64,
    /// The rounds won by each side, and the centre's capture.
    wins: Vec<u32>,
    capture: Capture,
    fighters: Vec<Fighter>,
    /// The bots' grudges, (bot, who put it out last), kept from a round to the next of a game.
    #[serde(default)]
    grudges: Vec<(PlayerId, PlayerId)>,
    /// Whether the game is played under the rules Duel (the option Rules).
    #[serde(default)]
    duel: bool,
    /// The duels each player won on this server, by name, kept from a game to the next: the hub
    /// ranks the games of the Cage, not the duels alone.
    #[serde(default)]
    duels_won: Vec<(String, u32)>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

impl Cages {
    /// The feet of `player`, if it is connected.
    fn feet(host: &dyn Host, player: PlayerId) -> Option<[f32; 3]> {
        let at = host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.fighters.iter().position(|f| f.player == player)
    }

    fn sides(&self) -> usize {
        self.wins.len()
    }

    /// The players of each side still in the round.
    fn standing(&self, ctx: &Ctx) -> Vec<usize> {
        let mut standing = vec![0; self.sides()];
        for fighter in &self.fighters {
            if ctx.is_alive(fighter.player) && !fighter.down {
                standing[fighter.side] += 1;
            }
        }
        standing
    }

    /// How many sides still have a player in the game.
    fn sides_present(&self, ctx: &Ctx) -> usize {
        let mut present = vec![false; self.sides()];
        for fighter in &self.fighters {
            present[fighter.side] |= ctx.is_alive(fighter.player);
        }
        present.iter().filter(|&&here| here).count()
    }

    /// The colour of a side: Braise and Givre, or the kit's colours in a melee.
    fn colour(&self, side: usize) -> u32 {
        COLOURS[side % COLOURS.len()]
    }

    /// The fight's ticks left.
    fn left(&self, now: u64) -> u64 {
        match self.step {
            Step::Fight => (common::ROUND_SECS * TICKS_PER_SECOND)
                .saturating_sub(now.saturating_sub(self.fight_start)),
            Step::Choose(until) => until.saturating_sub(now),
            _ => 0,
        }
    }

    /// Puts the player `index` at its place in its base, with nothing in hand, to choose its
    /// kit.
    fn to_base(&self, host: &mut dyn Host, index: usize) {
        let fighter = &self.fighters[index];
        let (feet, yaw) = common::start(common::base_of(fighter.side), fighter.index, fighter.of);
        host.teleport_facing(fighter.player, vec3(feet), yaw, 0.0);
        host.set_game_mode(fighter.player, GameMode::Adventure);
        host.clear_inventory(fighter.player);
        host.clear_effects(fighter.player);
        host.set_health(fighter.player, 20);
        host.set_hunger(fighter.player, 20);
    }

    /// Sends the player `index` out of the round, to the gallery, with nothing in hand.
    fn to_gallery(&self, host: &mut dyn Host, index: usize) {
        let player = self.fighters[index].player;
        host.teleport(player, vec3(common::WAITING_SPAWN));
        host.set_game_mode(player, GameMode::Adventure);
        host.clear_inventory(player);
        host.clear_effects(player);
        host.set_health(player, 20);
    }

    /// Gives the player `index` its kit.
    fn arm(&self, host: &mut dyn Host, index: usize) {
        const { assert!(common::OFF_HAND_SLOT == players::OFF_HAND_SLOT) };
        let fighter = &self.fighters[index];
        let player = fighter.player;
        host.clear_inventory(player);
        for &(slot, name, count) in fighter.kit.items() {
            host.set_slot(player, slot, item(name), count);
        }
        host.select_slot(player, 0);
        match fighter.kit {
            Kit::Blade => {
                let ticks = (common::ROUND_SECS * TICKS_PER_SECOND) as u32;
                host.add_effect(player, Effect::Swiftness, 1, ticks);
            }
            Kit::Shield if !host.equip(player, item("iron_chestplate")) => {
                host.give_item(player, item("iron_chestplate"), 1);
            }
            _ => {}
        }
        host.set_health(player, 20);
    }

    /// A round begins: everyone in its base, to choose its kit.
    fn begin_round(&mut self, ctx: &mut Ctx, round: u32) {
        self.round = round;
        self.capture = Capture::default();
        let title = client::lang("arena.round", &[&(round + 1).to_string()]);
        let sub = client::lang("arena.choose", &[]);
        for index in 0..self.fighters.len() {
            let player = self.fighters[index].player;
            if !ctx.is_alive(player) {
                continue;
            }
            let fighter = &mut self.fighters[index];
            fighter.down = false;
            fighter.hits = 0;
            fighter.hit_by = None;
            fighter.health = 20;
            self.to_base(ctx.host, index);
            ctx.host.show_title_lang(player, &title, &sub);
        }
        self.step = Step::Choose(ctx.now() + common::CHOOSE_SECS * TICKS_PER_SECOND);
        client::play_sound("ui/enchant", MIDDLE, 1.0);
    }

    /// The choice: the kit of the pedestal a player stands on is its own; a player stays in its
    /// base.
    fn choose(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        for index in 0..self.fighters.len() {
            let (player, side, kit) = {
                let f = &self.fighters[index];
                (f.player, f.side, f.kit)
            };
            if !ctx.is_alive(player) {
                continue;
            }
            let Some(feet) = Self::feet(ctx.host, player) else {
                continue;
            };
            if !common::in_base(common::base_of(side), feet) || common::fallen(feet) {
                self.to_base(ctx.host, index);
                continue;
            }
            let chosen = common::kit_under(feet);
            if let Some(new) = chosen.filter(|&new| new != kit) {
                self.fighters[index].kit = new;
                ctx.host.play_sound_for(player, "ui/click", 1.0, 1.2);
            }
            if chosen.is_some_and(|new| new != kit) || now.is_multiple_of(SHOW_EVERY * 2) {
                let key = format!("arena.kit.{}.hint", self.fighters[index].kit.key());
                ctx.host.action_bar_lang(player, &client::lang(&key, &[]));
            }
        }
    }

    /// The fight begins: each player armed with its kit, those of a melee around the zone.
    fn fight(&mut self, ctx: &mut Ctx) {
        self.step = Step::Fight;
        self.fight_start = ctx.now();
        let count = self.fighters.len();
        for index in 0..count {
            let player = self.fighters[index].player;
            if !ctx.is_alive(player) {
                continue;
            }
            if self.mode == Mode::Melee {
                let (feet, yaw) = common::melee_start(index, count);
                ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            }
            self.arm(ctx.host, index);
            self.fighters[index].health = 20;
            let kit = client::lang(
                &format!("arena.kit.{}", self.fighters[index].kit.key()),
                &[],
            );
            ctx.host
                .show_title_lang(player, &client::lang("minigame.go", &[]), &kit);
        }
        client::play_sound("ui/boss_bar", MIDDLE, 1.0);
    }

    /// The nearest player of another side still in the round to `at`, within the reach of a
    /// hit, and where it stands.
    fn nearest_foe(&self, ctx: &Ctx, side: usize, at: Vec3) -> Option<(usize, Vec3)> {
        self.fighters
            .iter()
            .enumerate()
            .filter(|(_, f)| f.side != side && !f.down && ctx.is_alive(f.player))
            .filter_map(|(i, f)| Some((i, ctx.host.position(f.player)?)))
            .map(|(i, p)| {
                let d = (p.x - at.x).powi(2) + (p.y - at.y).powi(2) + (p.z - at.z).powi(2);
                (i, p, d)
            })
            .filter(|&(_, _, d)| d <= common::HIT_REACH * common::HIT_REACH)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, p, _)| (i, p))
    }

    /// The hits of the tick: each player whose health fell by a blow is knocked back, farther at
    /// each hit, away from the one who hit it. A blow its guard met, which takes half its damage,
    /// throws it half as far (`common::GUARDED_KNOCK`) and does not count toward the next ones.
    fn hits(&mut self, ctx: &mut Ctx) {
        for index in 0..self.fighters.len() {
            let (player, side, before, down) = {
                let f = &self.fighters[index];
                (f.player, f.side, f.health, f.down)
            };
            if down || !ctx.is_alive(player) {
                continue;
            }
            let Some(health) = players::health(player) else {
                continue;
            };
            self.fighters[index].health = health;
            let parries = players::parries(player).unwrap_or(0);
            let guarded = std::mem::replace(&mut self.fighters[index].parries, parries) != parries;
            if health == 0 || health + common::HIT_DAMAGE > before {
                continue;
            }
            let Some(at) = ctx.host.position(player) else {
                continue;
            };
            let foe = self.nearest_foe(ctx, side, at);
            let weight = foe.map_or(1, |(i, _)| self.fighters[i].kit.weight());
            let by = foe.map(|(i, _)| self.fighters[i].player);
            if self.duel {
                // a duel's blows throw as crossing blades do, no farther
                self.fighters[index].hit_by = by;
                continue;
            }
            let fighter = &mut self.fighters[index];
            let hits = fighter.hits + weight;
            fighter.hit_by = by;
            let from = foe.map(|(_, p)| [p.x, p.y, p.z]);
            let mut knock = common::knock(hits, [at.x, at.y, at.z], from);
            if guarded {
                knock = knock.map(|speed| speed * common::GUARDED_KNOCK);
            } else {
                fighter.hits = hits;
            }
            let [x, y, z] = knock;
            ctx.host.launch(player, Vec3 { x, y, z });
            let pitch = 0.8 + 0.05 * hits.min(16) as f32;
            ctx.host
                .play_sound_for(player, "combat/critical", 0.8, pitch);
        }
    }

    /// The player `index` is out of the round: the one who hit it last, or killed it, put it out.
    fn knock_out(&mut self, ctx: &mut Ctx, index: usize, by: Option<PlayerId>) {
        let fighter = &mut self.fighters[index];
        if fighter.down {
            return;
        }
        fighter.down = true;
        let (player, by) = (fighter.player, by.or(fighter.hit_by));
        let name = ctx.name(player);
        match by.and_then(|by| self.index_of(by)) {
            Some(k) if self.fighters[k].side != self.fighters[index].side => {
                self.fighters[k].outs += 1;
                let by = self.fighters[k].player;
                if ctx.is_bot(player) {
                    self.grudges.retain(|(bot, _)| *bot != player);
                    self.grudges.push((player, by));
                }
                let text = client::lang("arena.chat.knocked", &[&ctx.name(by), &name]);
                ctx.tell_all_lang(&text);
                ctx.host
                    .action_bar_lang(by, &client::lang("arena.knocked", &[&name]));
                ctx.host.play_sound_for(by, "bow/hit_player", 1.0, 1.0);
            }
            _ => ctx.tell_all_lang(&client::lang("arena.chat.out", &[&name])),
        }
        ctx.host.show_title_lang(
            player,
            &client::lang("arena.out", &[]),
            &client::lang("arena.out.sub", &[]),
        );
    }

    /// Falls and the centre: who fell off is out; whoever stands alone in the zone takes it.
    fn watch(&mut self, ctx: &mut Ctx) -> Option<usize> {
        let mut sides_in = Vec::new();
        for index in 0..self.fighters.len() {
            let (player, side, down) = {
                let f = &self.fighters[index];
                (f.player, f.side, f.down)
            };
            if down || !ctx.is_alive(player) {
                continue;
            }
            let Some(feet) = Self::feet(ctx.host, player) else {
                continue;
            };
            if common::fallen(feet) {
                self.knock_out(ctx, index, None);
                self.to_gallery(ctx.host, index);
                continue;
            }
            if common::feet_in_zone(feet) && !self.duel {
                sides_in.push(side);
            }
        }
        let now = ctx.now();
        let captured = self.capture.tick(&sides_in, now);
        if now.is_multiple_of(SHOW_EVERY) && self.capture.ticks > 0 {
            let tags: Vec<&str> = match self.mode {
                Mode::Melee => vec!["{gold}", "{frost}", "{green}", "{white}", "{red}"],
                _ => common::SIDE_TAGS.to_vec(),
            };
            let bar = client::lang("arena.capture", &[&self.capture.bar(&tags)]);
            for player in ctx.connected() {
                ctx.host.action_bar_lang(player, &bar);
            }
        }
        captured
    }

    /// The round is over: its side wins it, and the next starts unless the game is decided.
    fn end_round(&mut self, ctx: &mut Ctx, outcome: Outcome, captured: bool) {
        self.played += 1;
        let winner = match outcome {
            Outcome::Won(side) => {
                self.wins[side] += 1;
                Some(side)
            }
            Outcome::Draw => None,
        };
        let how = client::lang(
            if captured {
                "arena.by_capture"
            } else {
                "arena.by_knockout"
            },
            &[],
        );
        for player in ctx.connected() {
            let side = self.index_of(player).map(|i| self.fighters[i].side);
            let (title, sound) = match winner {
                None => ("arena.round_draw", "ui/click"),
                Some(won) if side == Some(won) => ("arena.round_won", "ui/victory"),
                Some(_) if side.is_none() => ("arena.round_over", "ui/click"),
                Some(_) => ("arena.round_lost", "ui/refused"),
            };
            ctx.host
                .show_title_lang(player, &client::lang(title, &[]), &how);
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
            ctx.host.clear_effects(player);
        }
        let round = self.round + 1;
        let line = match (winner, self.mode) {
            (Some(side), Mode::Melee) => {
                let name = self
                    .fighters
                    .iter()
                    .find(|f| f.side == side)
                    .map(|f| ctx.name(f.player))
                    .unwrap_or_default();
                client::lang("arena.chat.round_won", &[&round.to_string(), &name])
            }
            (Some(side), _) => client::lang(
                "arena.chat.round_won_score",
                &[
                    &round.to_string(),
                    common::SIDE_NAMES[side],
                    &self.wins[0].to_string(),
                    &self.wins[1].to_string(),
                ],
            ),
            (None, _) => client::lang("arena.chat.round_draw", &[&round.to_string()]),
        };
        ctx.tell_all_lang(&line);
        for fighter in &self.fighters {
            if ctx.is_alive(fighter.player) && !fighter.down {
                ctx.host.clear_inventory(fighter.player);
            }
        }
        let decided = common::decided_at(self.needed, self.played, &self.wins);
        if decided && self.duel {
            self.count_duel_won(ctx);
        }
        self.step = if decided {
            Step::Over
        } else {
            Step::Between(ctx.now() + common::BETWEEN_SECS * TICKS_PER_SECOND)
        };
    }

    /// The duel decided: its winner, if one, adds one to its duels won.
    fn count_duel_won(&mut self, ctx: &Ctx) {
        let places = common::placements(&self.wins);
        let Some(side) = (0..self.sides()).find(|&side| common::won(places[side], &places)) else {
            return;
        };
        for fighter in self.fighters.iter().filter(|f| f.side == side) {
            let name = ctx.name(fighter.player);
            match self.duels_won.iter_mut().find(|(won, _)| *won == name) {
                Some((_, count)) => *count += 1,
                None => self.duels_won.push((name, 1)),
            }
        }
    }

    /// The duels won by `player` on this server.
    fn duels_won_by(&self, ctx: &Ctx, player: PlayerId) -> u32 {
        let name = ctx.name(player);
        self.duels_won
            .iter()
            .find(|(won, _)| *won == name)
            .map_or(0, |(_, count)| *count)
    }

    /// The health of each side's players still standing.
    fn health(&self, ctx: &Ctx) -> Vec<u32> {
        let mut health = vec![0; self.sides()];
        for fighter in &self.fighters {
            if ctx.is_alive(fighter.player) && !fighter.down {
                health[fighter.side] += fighter.health;
            }
        }
        health
    }

    /// A right click with the frost's shard: those of another side in front are slowed.
    fn frost(&mut self, host: &mut dyn Host, index: usize) {
        let fighter = &self.fighters[index];
        let (Some(at), Some(look)) = (host.position(fighter.player), host.look(fighter.player))
        else {
            return;
        };
        for other in &self.fighters {
            if other.side == fighter.side || other.down {
                continue;
            }
            let Some(p) = host.position(other.player) else {
                continue;
            };
            let d = [p.x - at.x, p.y - at.y, p.z - at.z];
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if length > common::FROST_REACH || length < 1e-3 {
                continue;
            }
            let cos = (d[0] * look.x + d[1] * look.y + d[2] * look.z) / length;
            if cos >= common::FROST_CONE {
                host.add_effect(other.player, Effect::Slowness, 2, common::FROST_TICKS);
                host.play_sound_for(other.player, "break/glass1", 1.0, 1.0);
            }
        }
        host.set_cooldown(
            fighter.player,
            item(common::FROST_ITEM),
            common::FROST_COOLDOWN,
        );
        client::play_sound("break/snow2", at, 1.0);
    }

    /// A right click with the ember: its player dashes ahead, burning those of another side near
    /// where it starts.
    fn ember(&mut self, host: &mut dyn Host, index: usize) {
        let fighter = &self.fighters[index];
        let (Some(at), Some(look)) = (host.position(fighter.player), host.look(fighter.player))
        else {
            return;
        };
        for other in &self.fighters {
            if other.side == fighter.side || other.down {
                continue;
            }
            let Some(p) = host.position(other.player) else {
                continue;
            };
            let d = (p.x - at.x).powi(2) + (p.y - at.y).powi(2) + (p.z - at.z).powi(2);
            if d <= common::EMBER_REACH * common::EMBER_REACH {
                host.add_effect(other.player, Effect::Burn, 1, common::EMBER_TICKS);
            }
        }
        let level = (look.x * look.x + look.z * look.z).sqrt().max(1e-3);
        host.launch(
            fighter.player,
            Vec3 {
                x: look.x / level * common::DASH,
                y: common::DASH_UP,
                z: look.z / level * common::DASH,
            },
        );
        host.set_cooldown(
            fighter.player,
            item(common::EMBER_ITEM),
            common::EMBER_COOLDOWN,
        );
        client::play_sound("combat/sweep", at, 1.0);
    }

    /// A right click of `player` with the item `used`, while the round is fought.
    fn use_item(&mut self, host: &mut dyn Host, player: PlayerId, used: ItemId) {
        if self.step != Step::Fight {
            return;
        }
        let Some(index) = self.index_of(player).filter(|&i| !self.fighters[i].down) else {
            return;
        };
        match self.fighters[index].kit {
            Kit::Frost if used == item(common::FROST_ITEM) => self.frost(host, index),
            Kit::Ember if used == item(common::EMBER_ITEM) => self.ember(host, index),
            _ => {}
        }
    }
}

impl Game for Cages {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // the players fight each other and nothing else: no hunger, no mob, nothing dropped, no
        // harm from a fall: the void is the danger
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the slide alone, as fair for all; nothing that saves a player knocked
            // off the edge (a ledge grabbed, a wall kicked, wings, a hook) nor that flies over
            // the fight
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("bouncing", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Cages {
            mode: Mode::Duel,
            needed: Mode::Duel.wins_needed(),
            step: Step::Over,
            round: 0,
            played: 0,
            fight_start: 0,
            wins: vec![0; 2],
            capture: Capture::default(),
            fighters: Vec::new(),
            grudges: Vec::new(),
            duel: false,
            duels_won: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("arena.name", 2, 4, vec3(common::WAITING_SPAWN));
        // The roll and the slide, lent and locked (`docs/rfcs/accessories.md`)
        settings.loadout = Some(loadouts::RUNNER.map(item).to_vec());
        settings.stage = MIDDLE;
        settings.stage_radius = (common::HALF + 4) as f32;
        settings.replay_secs = 3;
        settings.intro_goal = "arena.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::Kit::Frost.pedestal(), "arena.intro.kits"),
            rule("iron_sword", "arena.intro.knock"),
            rule(common::ZONE_BLOCK, "arena.intro.zone"),
        ];
        settings
    }

    /// Rules: the Cage, or a Duel of two to the death under crossing blades, the best of 3.
    /// Length: the usual game (the best of 7 in a duel, 3 rounds won in a group), or a short
    /// one of 2 rounds won.
    fn options(&self) -> Vec<GameOption> {
        vec![
            GameOption::new(
                "rules",
                "arena.option.rules",
                &[
                    ("cage", "arena.option.rules.cage"),
                    ("duel", "arena.option.rules.duel"),
                ],
            ),
            GameOption::new(
                "length",
                "arena.option.length",
                &[
                    ("normal", "arena.option.length.normal"),
                    ("short", "arena.option.length.short"),
                ],
            ),
        ]
    }

    /// A Duel takes two players, and has a card of its own.
    fn settings_with(&self, mut settings: Settings, choices: &[(String, String)]) -> Settings {
        if options::choice(choices, "rules") == "duel" {
            settings.max_players = 2;
            settings.intro_goal = "arena.intro.duel.goal".to_string();
            settings.intro_rules = vec![
                rule(common::Kit::Frost.pedestal(), "arena.intro.kits"),
                rule("iron_sword", "arena.intro.duel.fight"),
                rule("shield", "arena.intro.duel.time"),
            ];
        }
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.duel = ctx.option("rules") == "duel" && self.mode == Mode::Duel;
        self.needed = match ctx.option("length") {
            _ if self.duel => common::SHORT_WINS,
            "short" => common::SHORT_WINS,
            _ => self.mode.wins_needed(),
        };
        // a duel is fought under crossing blades, and its wounds stay
        if self.duel {
            rules::set_choice("combat", "crossed");
        }
        rules::set("natural_regen", !self.duel);
        self.played = 0;
        self.grudges.clear();
        self.wins = vec![0; self.mode.sides(players.len())];
        let usual: Vec<usize> = (0..players.len()).map(|i| self.mode.side_of(i)).collect();
        // the members of a group of the network fight on one side
        let sides = match self.mode {
            Mode::Teams => ctx.party_teams(&players, &usual),
            Mode::Duel | Mode::Melee => usual,
        };
        let bases: Vec<usize> = sides.iter().map(|&s| common::base_of(s)).collect();
        self.fighters = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Fighter {
                player,
                side: sides[i],
                index: bases[..i].iter().filter(|&&b| b == bases[i]).count(),
                of: bases.iter().filter(|&&b| b == bases[i]).count(),
                kit: Kit::Blade,
                hits: 0,
                outs: 0,
                down: false,
                health: 20,
                parries: players::parries(player).unwrap_or(0),
                hit_by: None,
            })
            .collect();
        for fighter in &self.fighters {
            // a death watches the rest of the round from the gallery
            ctx.host
                .set_spawn(fighter.player, Some(vec3(common::WAITING_SPAWN)));
            let team = (self.mode != Mode::Melee).then(|| common::SIDE_NAMES[fighter.side]);
            ctx.host.set_team(fighter.player, team);
        }
        let welcome = match self.mode {
            Mode::Duel if self.duel => "arena.chat.welcome.duel_rules",
            Mode::Duel => "arena.chat.welcome.duel",
            Mode::Teams => "arena.chat.welcome.teams",
            Mode::Melee => "arena.chat.welcome.melee",
        };
        let needed = self.needed.to_string();
        ctx.tell_all_lang(&client::lang(welcome, &[&needed]));
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        match self.step {
            Step::Choose(until) => {
                self.choose(ctx);
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go <= 3 * TICKS_PER_SECOND && to_go.is_multiple_of(20) {
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now >= until {
                    self.fight(ctx);
                }
            }
            Step::Fight => {
                self.hits(ctx);
                let captured = self.watch(ctx);
                let up = self.left(now) == 0;
                let standing = self.standing(ctx);
                let outcome = if self.duel {
                    common::duel_outcome(&standing, &self.health(ctx), up)
                } else {
                    common::outcome(&standing, captured, up, &self.capture)
                };
                if let Some(outcome) = outcome {
                    self.end_round(ctx, outcome, captured.is_some());
                }
            }
            Step::Between(until) if now >= until && self.sides_present(ctx) >= 2 => {
                self.begin_round(ctx, self.round + 1);
            }
            _ => {}
        }
    }

    /// A death is out of the round, put out by its killer: the player comes back at once, to
    /// watch from the gallery.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        if let Some(index) = self.index_of(player) {
            if self.step == Step::Fight {
                self.knock_out(ctx, index, killer);
            }
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        match self.step {
            Step::Choose(_) => self.to_base(ctx.host, index),
            _ => self.to_gallery(ctx.host, index),
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || self.sides_present(ctx) < 2
    }

    /// A player out of the round watches it from the gallery, its camera following one still in
    /// it.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && self.index_of(player).is_none_or(|i| !self.fighters[i].down)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose players all left ranks after the others
        let mut present = vec![false; self.sides()];
        for fighter in &self.fighters {
            present[fighter.side] |= ctx.is_alive(fighter.player);
        }
        let keys: Vec<u32> = (0..self.sides())
            .map(|side| self.wins[side] + if present[side] { 10 } else { 0 })
            .collect();
        let places = common::placements(&keys);
        let mut standings: Vec<Standing> = self
            .fighters
            .iter()
            .map(|fighter| Standing {
                player: fighter.player,
                placement: places[fighter.side],
                won: common::won(places[fighter.side], &places),
                score: i64::from(self.wins[fighter.side]),
                time_ms: None,
            })
            .collect();
        standings.sort_by_key(|standing| standing.placement);
        standings
    }

    /// The players chose to play again: the game forgets its players and its scores; the map
    /// never changes.
    fn reset(&mut self, _: &mut Ctx) {
        self.fighters.clear();
        self.wins = vec![0; 2];
        self.capture = Capture::default();
        self.step = Step::Over;
    }

    /// The time left of the choice or of the fight, the rounds won of each side, and the knock
    /// back of the players.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mine = self.index_of(viewer).map(|i| self.fighters[i].side);
        let mut entries = Vec::new();
        if self.mode != Mode::Melee {
            for side in 0..2 {
                entries.push(HudEntry {
                    label: common::SIDE_NAMES[side].to_string(),
                    value: self.wins[side].to_string(),
                    color: self.colour(side),
                    you: mine == Some(side),
                    out: false,
                });
            }
        }
        // the players, the viewer first, then by their knock back
        let mut order: Vec<usize> = (0..self.fighters.len())
            .filter(|&i| ctx.is_alive(self.fighters[i].player))
            .collect();
        order.sort_by_key(|&i| {
            let f = &self.fighters[i];
            (f.player != viewer, std::cmp::Reverse(f.hits))
        });
        for i in order {
            if entries.len() >= HUD_ENTRIES {
                break;
            }
            let f = &self.fighters[i];
            let value = match self.mode {
                _ if self.duel => format!("{} HP", f.health),
                Mode::Melee => format!("{} · {}%", self.wins[f.side], common::percent(f.hits)),
                _ => format!("{}%", common::percent(f.hits)),
            };
            entries.push(HudEntry {
                label: ctx.name(f.player),
                value,
                color: self.colour(f.side),
                you: f.player == viewer,
                out: f.down,
            });
        }
        let left = self.left(ctx.now());
        let objective = match self.step {
            Step::Choose(_) => "arena.hud.choose",
            _ if self.duel => "arena.hud.duel",
            _ => "arena.hud.objective",
        };
        Some(RoundHud {
            clock: clock(left),
            urgent: self.step == Step::Fight && left <= 10 * TICKS_PER_SECOND,
            entries,
            objective: objective.to_string(),
        })
    }

    /// The players the player put out and the rounds its side won, for the trophies and the
    /// challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(fighter) = self.index_of(standing.player).map(|i| &self.fighters[i]) else {
            return Vec::new();
        };
        vec![
            ("kills".to_string(), i64::from(fighter.outs)),
            ("rounds_won".to_string(), i64::from(self.wins[fighter.side])),
        ]
    }

    /// The rounds won by the player's side.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "arena.results.rounds".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .fighters
            .iter()
            .map(|f| Row {
                name: ctx.name(f.player),
                side: f.side,
                kit: f.kit,
                hits: f.hits,
                outs: f.outs,
                down: f.down,
            })
            .collect();
        let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        let mut lines = common::sidebar(
            self.mode,
            self.needed,
            self.round,
            &self.wins,
            &names,
            &rows,
            viewer,
        );
        if self.duel {
            lines.push(String::new());
            for fighter in &self.fighters {
                let won = self.duels_won_by(ctx, fighter.player).to_string();
                let name: String = ctx.name(fighter.player).chars().take(12).collect();
                lines.push(common::lang("arena.sidebar.duels_won", &[&name, &won]));
            }
        }
        lines
    }
}

/// The mod: the kit's round of `Cages`, with the clicks of the frost and the ember handed to it.
struct Cage {
    kit: MiniGame<Cages>,
    usable: [ItemId; 2],
}

impl Gameplay for Cage {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Cages> as Gameplay>::init(reg);
        let usable = [item(common::FROST_ITEM), item(common::EMBER_ITEM)];
        for used in usable {
            reg.on_use_item(used);
        }
        Cage { kit, usable }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let playing = self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing && self.usable.contains(&event.item) {
            self.kit
                .game_mut()
                .use_item(&mut ModHost, event.player, event.item);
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

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        Gameplay::queue_result(&mut self.kit, player, outcome);
    }

    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(Cage);
