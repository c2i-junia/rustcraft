//! Each transition of the round, with a fake server.

use std::collections::HashMap;

use rustcraft_modapi::bots::{HabitantLook, Style as BotStyle};
use rustcraft_modapi::client::{
    lang, lang_line, CameraOrbit, CameraShot, CameraSubject, HudEntry, Replay, RoundHud,
    RoundIntro, RoundResults, RoundSeries, Verdict, WaitingOption, WaitingPlayer, WaitingRoom,
    WatchedPlayer,
};
use rustcraft_modapi::network::{GameResult, Phase as NetworkPhase, QueueOutcome, RoundStat};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::{GameMode, ItemId, LangText, PlayerId, Registry, Vec3};
use serde::{Deserialize, Serialize};

use crate::{
    rule, sidebar, Ctx, Game, GameOption, Host, MiniGame, Phase, Role, Settings, Standing, COLOURS,
    GO_TICKS, LOBBY_RETRY_TICKS, READY_COUNTDOWN_SECS, REPLAYED, SERIES_RESULTS_SECS,
};

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

const WAITING: (f32, f32, f32) = (0.0, 64.0, 0.0);
const SPECTATORS: (f32, f32, f32) = (0.0, 80.0, 0.0);
const ARENA: (f32, f32, f32) = (10.0, 64.0, 0.0);
/// The ticks of the intro, and of the results, by default.
const INTRO: u64 = 5 * 20;
const ENDING: u64 = 15 * 20;

/// A server that remembers what the kit asked of it.
#[derive(Default)]
struct FakeHost {
    online: Vec<PlayerId>,
    positions: HashMap<PlayerId, (f32, f32, f32)>,
    spawns: HashMap<PlayerId, Option<(f32, f32, f32)>>,
    modes: HashMap<PlayerId, GameMode>,
    phases: Vec<NetworkPhase>,
    /// The most players told with each phase.
    max_players: Vec<u32>,
    reports: Vec<Vec<GameResult>>,
    /// The stats sent with each report.
    stats: Vec<Vec<RoundStat>>,
    lobby: Vec<PlayerId>,
    /// What `to_lobby` answers.
    lobby_answer: Option<String>,
    titles: Vec<(PlayerId, String, String)>,
    told: Vec<(PlayerId, String)>,
    sidebars: Vec<(PlayerId, String, Vec<String>)>,
    rooms: Vec<(PlayerId, Option<WaitingRoom>)>,
    /// The options sent with each waiting room.
    options: Vec<(PlayerId, Vec<WaitingOption>)>,
    series: Vec<(PlayerId, Option<RoundSeries>)>,
    /// The lines of the language files written in the chat.
    told_lang: Vec<(PlayerId, LangText)>,
    intros: Vec<(PlayerId, Option<RoundIntro>)>,
    huds: Vec<(PlayerId, Option<RoundHud>)>,
    results: Vec<(PlayerId, Option<RoundResults>)>,
    spectating: Vec<(PlayerId, Option<Vec<WatchedPlayer>>)>,
    shots: Vec<(PlayerId, Option<CameraShot>)>,
    /// The replays played to each player (`set_replay`).
    replays_sent: Vec<(PlayerId, Option<Replay>)>,
    /// What of the ceremony was sent, in order: `shot` and `results`.
    sent: Vec<&'static str>,
    cleared: Vec<PlayerId>,
    /// The loadout each player was last lent (`lock_accessories`), and how many times.
    lent: HashMap<PlayerId, (Vec<ItemId>, u32)>,
    /// What `bench` answers.
    bench: bool,
    teams: HashMap<PlayerId, Option<String>>,
    /// The group of the network of each player in one (`party`).
    parties: HashMap<PlayerId, String>,
    /// The time of each ghost near any point, in milliseconds.
    ghost_times: HashMap<u64, u32>,
    /// The effects given, and the players whose effects were taken away.
    effects: Vec<(PlayerId, Effect, u8)>,
    effects_cleared: Vec<PlayerId>,
    /// The players recorded, with the ticks they keep; the ghosts made, by player, and the
    /// samples each holds; the ghosts let go; the playbacks, at their speed, and those stopped.
    recording: HashMap<PlayerId, u32>,
    ghosts_made: Vec<(PlayerId, u64)>,
    ghost_lengths: HashMap<u64, u32>,
    forgotten: Vec<u64>,
    playbacks: Vec<(Vec<PlayerId>, u64, i32, u32, f32)>,
    stopped: Vec<u64>,
    /// The playbacks played as replays (`play_replay`), not as ghosts.
    replays: Vec<u64>,
    /// The items each player holds, by item, set by `set_slot` and taken by `take_item` and
    /// `clear_inventory`; the slots set, and the cooldowns set.
    items: HashMap<(PlayerId, ItemId), u32>,
    slots: Vec<(PlayerId, u8, ItemId)>,
    cooldowns: Vec<(PlayerId, ItemId, u32)>,
    action_bars: Vec<(PlayerId, LangText)>,
    /// The bots added (from `FIRST_BOT`), those taken away, and the last orders of each.
    bots: Vec<PlayerId>,
    bots_removed: Vec<PlayerId>,
    orders: HashMap<PlayerId, rustcraft_modapi::bots::Orders>,
    /// Whether the bots are habitants here, and the clock of the world outside.
    habitants: bool,
    unix_ms: u64,
    /// The names of the habitants, and their looks; the names the server says are taken; why
    /// it refuses any habitant, if it does.
    names: HashMap<PlayerId, String>,
    looks: HashMap<PlayerId, HabitantLook>,
    taken: Vec<String>,
    habitant_error: Option<String>,
    /// The hub's policy: whether the admins turned the habitants off, the personas it excludes;
    /// and each report the kit made to it.
    habitants_off: bool,
    excluded: Vec<u32>,
    habitant_reports: Vec<Vec<u32>>,
    /// The lines the bots said, and the skill of the last style each was given.
    said: Vec<(PlayerId, String)>,
    styles: HashMap<PlayerId, f32>,
}

/// The id of the first bot of the fake server.
const FIRST_BOT: PlayerId = 500;

impl FakeHost {
    fn titles_of(&self, player: PlayerId) -> Vec<&str> {
        self.titles
            .iter()
            .filter(|(id, _, _)| *id == player)
            .map(|(_, title, _)| title.as_str())
            .collect()
    }

    fn at(&self, player: PlayerId) -> (f32, f32, f32) {
        self.positions[&player]
    }

    /// The texts of the lang files told to `player`, in order.
    fn told_lang_to(&self, player: PlayerId) -> Vec<LangText> {
        self.told_lang
            .iter()
            .filter(|(id, _)| *id == player)
            .map(|(_, text)| text.clone())
            .collect()
    }

    #[allow(dead_code)]
    fn told_to(&self, player: PlayerId) -> Vec<&str> {
        self.told
            .iter()
            .filter(|(id, _)| *id == player)
            .map(|(_, line)| line.as_str())
            .collect()
    }

    /// The waiting room last sent to `player`, and how many were sent to it.
    fn room_of(&self, player: PlayerId) -> (Option<&WaitingRoom>, usize) {
        let sent: Vec<_> = self.rooms.iter().filter(|(id, _)| *id == player).collect();
        (sent.last().and_then(|(_, room)| room.as_ref()), sent.len())
    }

    /// What was last sent to `player` of a view, and how many times.
    fn last_of<T>(sent: &[(PlayerId, Option<T>)], player: PlayerId) -> (Option<&T>, usize) {
        let sent: Vec<_> = sent.iter().filter(|(id, _)| *id == player).collect();
        (sent.last().and_then(|(_, view)| view.as_ref()), sent.len())
    }

    fn intro_of(&self, player: PlayerId) -> (Option<&RoundIntro>, usize) {
        Self::last_of(&self.intros, player)
    }

    fn hud_of(&self, player: PlayerId) -> (Option<&RoundHud>, usize) {
        Self::last_of(&self.huds, player)
    }

    fn results_of(&self, player: PlayerId) -> (Option<&RoundResults>, usize) {
        Self::last_of(&self.results, player)
    }

    /// The ids of the players `player` was last told it may follow, and how many times it was
    /// told.
    fn watching_of(&self, player: PlayerId) -> (Option<Vec<PlayerId>>, usize) {
        let (last, count) = Self::last_of(&self.spectating, player);
        let ids = last.map(|players| players.iter().map(|watched| watched.id).collect());
        (ids, count)
    }

    fn shot_of(&self, player: PlayerId) -> (Option<&CameraShot>, usize) {
        Self::last_of(&self.shots, player)
    }

    fn replay_of(&self, player: PlayerId) -> (Option<&Replay>, usize) {
        Self::last_of(&self.replays_sent, player)
    }

    fn series_of(&self, player: PlayerId) -> (Option<&RoundSeries>, usize) {
        Self::last_of(&self.series, player)
    }

    /// The options last sent to `player` with its waiting room, as `(id, value)`.
    fn options_of(&self, player: PlayerId) -> Vec<(&str, &str)> {
        let sent = self.options.iter().rev().find(|(id, _)| *id == player);
        sent.map(|(_, options)| {
            let options = options.iter();
            options.map(|o| (o.id.as_str(), o.value.as_str())).collect()
        })
        .unwrap_or_default()
    }

    fn last_phase(&self) -> NetworkPhase {
        *self.phases.last().expect("a phase was told")
    }
}

impl Host for FakeHost {
    fn connected(&self) -> Vec<PlayerId> {
        self.online.clone()
    }

    fn name(&self, player: PlayerId) -> Option<String> {
        Some(
            self.names
                .get(&player)
                .cloned()
                .unwrap_or_else(|| format!("P{player}")),
        )
    }

    fn account(&self, player: PlayerId) -> Option<String> {
        // player 99 plays without an account
        (player != 99).then(|| format!("acc-{player}"))
    }

    fn party(&self, player: PlayerId) -> Option<String> {
        self.parties.get(&player).cloned()
    }

    fn position(&self, player: PlayerId) -> Option<Vec3> {
        self.positions.get(&player).map(|&(x, y, z)| v(x, y, z))
    }

    fn teleport(&mut self, player: PlayerId, to: Vec3) -> bool {
        self.positions.insert(player, (to.x, to.y, to.z));
        true
    }

    fn set_health(&mut self, _: PlayerId, _: u32) {}

    fn set_hunger(&mut self, _: PlayerId, _: u32) {}

    fn clear_inventory(&mut self, player: PlayerId) {
        self.cleared.push(player);
        self.items.retain(|(id, _), _| *id != player);
    }

    fn set_slot(&mut self, player: PlayerId, slot: u8, item: ItemId, count: u32) -> bool {
        self.slots.push((player, slot, item));
        *self.items.entry((player, item)).or_default() += count;
        true
    }

    fn count_item(&self, player: PlayerId, item: ItemId) -> u32 {
        self.items.get(&(player, item)).copied().unwrap_or(0)
    }

    fn take_item(&mut self, player: PlayerId, item: ItemId, count: u32) -> u32 {
        let held = self.items.entry((player, item)).or_default();
        let taken = count.min(*held);
        *held -= taken;
        taken
    }

    fn set_cooldown(&mut self, player: PlayerId, item: ItemId, ticks: u32) {
        self.cooldowns.push((player, item, ticks));
    }

    fn action_bar_lang(&mut self, player: PlayerId, text: &LangText) {
        self.action_bars.push((player, text.clone()));
    }

    fn lock_accessories(&mut self, player: PlayerId, loadout: &[ItemId]) -> bool {
        let lent = self.lent.entry(player).or_default();
        *lent = (loadout.to_vec(), lent.1 + 1);
        true
    }

    fn set_game_mode(&mut self, player: PlayerId, mode: GameMode) {
        self.modes.insert(player, mode);
    }

    fn set_spawn(&mut self, player: PlayerId, at: Option<Vec3>) {
        self.spawns.insert(player, at.map(|at| (at.x, at.y, at.z)));
    }

    fn set_team(&mut self, player: PlayerId, team: Option<&str>) {
        self.teams.insert(player, team.map(str::to_owned));
    }

    fn give_item(&mut self, _: PlayerId, _: ItemId, _: u32) {}

    fn tell(&mut self, player: PlayerId, message: &str) {
        self.told.push((player, message.to_string()));
    }

    fn show_title(&mut self, player: PlayerId, title: &str, subtitle: &str) {
        self.titles
            .push((player, title.to_string(), subtitle.to_string()));
    }

    fn action_bar(&mut self, _: PlayerId, _: &str) {}

    fn set_sidebar(&mut self, player: PlayerId, title: &str, lines: &[String]) {
        self.sidebars
            .push((player, title.to_string(), lines.to_vec()));
    }

    fn set_waiting_room(&mut self, player: PlayerId, room: Option<&WaitingRoom>) {
        self.rooms.push((player, room.cloned()));
    }

    fn set_waiting_room_options(
        &mut self,
        player: PlayerId,
        room: Option<&WaitingRoom>,
        options: &[WaitingOption],
    ) {
        self.set_waiting_room(player, room);
        if room.is_some() {
            self.options.push((player, options.to_vec()));
        }
    }

    fn set_round_series(&mut self, player: PlayerId, series: Option<&RoundSeries>) {
        self.series.push((player, series.cloned()));
        self.sent.push("series");
    }

    fn tell_lang(&mut self, player: PlayerId, text: &LangText) {
        self.told_lang.push((player, text.clone()));
    }

    fn set_round_intro(&mut self, player: PlayerId, intro: Option<&RoundIntro>) {
        self.intros.push((player, intro.cloned()));
    }

    fn set_round_hud(&mut self, player: PlayerId, hud: Option<&RoundHud>) {
        self.huds.push((player, hud.cloned()));
    }

    fn set_round_results(&mut self, player: PlayerId, results: Option<&RoundResults>) {
        self.results.push((player, results.cloned()));
        self.sent.push("results");
    }

    fn record_last(&mut self, player: PlayerId, ticks: u32) -> bool {
        self.recording.insert(player, ticks);
        true
    }

    fn record_stop(&mut self, player: PlayerId) -> Option<u64> {
        let ticks = self.recording.remove(&player)?;
        let ghost = 500 + self.ghosts_made.len() as u64;
        self.ghosts_made.push((player, ghost));
        // the player recorded first holds a little less
        let length = if player == 1 { ticks - 10 } else { ticks };
        self.ghost_lengths.insert(ghost, length);
        Some(ghost)
    }

    fn ghost_ticks(&self, ghost: u64) -> Option<u32> {
        self.ghost_lengths.get(&ghost).copied()
    }

    fn forget_ghost(&mut self, ghost: u64) {
        self.forgotten.push(ghost);
    }

    fn play_ghost_at_speed(
        &mut self,
        viewers: &[PlayerId],
        ghost: u64,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<u64> {
        let playback = 900 + self.playbacks.len() as u64;
        self.playbacks
            .push((viewers.to_vec(), ghost, start_tick, color, speed));
        Some(playback)
    }

    fn play_replay(
        &mut self,
        viewers: &[PlayerId],
        ghost: u64,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<u64> {
        let playback = self.play_ghost_at_speed(viewers, ghost, start_tick, color, speed)?;
        self.replays.push(playback);
        Some(playback)
    }

    fn stop_ghost(&mut self, playback: u64) {
        self.stopped.push(playback);
    }

    fn set_camera_shot(&mut self, player: PlayerId, shot: Option<&CameraShot>) {
        self.shots.push((player, shot.cloned()));
        self.sent.push("shot");
    }

    fn set_replay(&mut self, player: PlayerId, replay: Option<&Replay>) {
        self.replays_sent.push((player, replay.cloned()));
        self.sent.push("replay");
    }

    fn set_spectating(&mut self, player: PlayerId, players: Option<&[WatchedPlayer]>) {
        self.spectating.push((player, players.map(<[_]>::to_vec)));
    }

    fn set_phase(&mut self, phase: NetworkPhase, max_players: u32) -> Result<(), String> {
        self.phases.push(phase);
        self.max_players.push(max_players);
        Ok(())
    }

    fn report(&mut self, results: &[GameResult]) -> Result<(), String> {
        self.reports.push(results.to_vec());
        Ok(())
    }

    fn report_stats(&mut self, results: &[GameResult], stats: &[RoundStat]) -> Result<(), String> {
        self.stats.push(stats.to_vec());
        self.report(results)
    }

    fn bench(&self) -> bool {
        self.bench
    }

    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String> {
        self.lobby.push(player);
        match &self.lobby_answer {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }

    fn log(&mut self, _: &str) {}

    fn spawn_bot(&mut self, _: &str, at: Vec3) -> Option<PlayerId> {
        let bot = FIRST_BOT + self.bots.len() as PlayerId;
        self.bots.push(bot);
        self.online.push(bot);
        self.positions.insert(bot, (at.x, at.y, at.z));
        Some(bot)
    }

    fn remove_bot(&mut self, bot: PlayerId) -> bool {
        self.bots_removed.push(bot);
        self.online.retain(|&id| id != bot);
        true
    }

    fn order_bot(&mut self, bot: PlayerId, orders: &rustcraft_modapi::bots::Orders) -> bool {
        self.orders.insert(bot, *orders);
        true
    }

    fn habitants(&self) -> bool {
        self.habitants
    }

    fn habitants_policy(&self) -> rustcraft_modapi::network::HabitantPolicy {
        rustcraft_modapi::network::HabitantPolicy {
            enabled: !self.habitants_off,
            population_factor: 1.0,
            excluded: self.excluded.clone(),
        }
    }

    fn report_habitants(&mut self, ids: &[u32]) {
        self.habitant_reports.push(ids.to_vec());
    }

    fn unix_time_ms(&self) -> u64 {
        self.unix_ms
    }

    fn spawn_habitant(
        &mut self,
        name: &str,
        at: Vec3,
        look: &HabitantLook,
        _: bool,
    ) -> Result<PlayerId, String> {
        if let Some(why) = &self.habitant_error {
            return Err(why.clone());
        }
        let taken = self.online.iter().filter_map(|&id| self.name(id));
        let taken: Vec<String> = taken.chain(self.taken.iter().cloned()).collect();
        if taken.iter().any(|taken| taken.eq_ignore_ascii_case(name)) {
            return Err("the name is taken".into());
        }
        let bot = self.spawn_bot(name, at).unwrap();
        self.names.insert(bot, name.to_string());
        self.looks.insert(bot, look.clone());
        Ok(bot)
    }

    fn say(&mut self, bot: PlayerId, text: &str) -> bool {
        self.said.push((bot, text.to_string()));
        true
    }

    fn set_style(&mut self, bot: PlayerId, style: &BotStyle) -> bool {
        self.styles.insert(bot, style.skill);
        true
    }

    fn style_of_skill(&self, skill: f32) -> Option<BotStyle> {
        Some(BotStyle {
            exact: false,
            skill,
            reaction_ms: 260.0,
            aim_error: 3.75,
            overshoot: 0.1,
            settle_ms: 185.0,
            turn_speed: 600.0,
            shake: 0.2,
            fidget: 0.5,
            respawn_min_ms: 1000,
            respawn_max_ms: 3500,
        })
    }

    fn ghost_time_near(&self, ghost: u64, _: Vec3) -> Option<u32> {
        self.ghost_times.get(&ghost).copied()
    }

    fn add_effect(&mut self, player: PlayerId, kind: Effect, level: u8, _: u32) {
        self.effects.push((player, kind, level));
    }

    fn clear_effects(&mut self, player: PlayerId) {
        self.effects_cleared.push(player);
    }
}

/// The last one standing wins; with teams, the standings are fixed: red 3, blue 1. It takes 2
/// players, or `min_players` when set.
#[derive(Default, Serialize, Deserialize)]
struct Last {
    started: u32,
    /// The intros begun (`Game::on_intro`), and the rounds started before each.
    intros: Vec<u32>,
    ticks: u64,
    teams: bool,
    min_players: Option<u32>,
    deaths: Vec<(PlayerId, Option<PlayerId>)>,
    /// How many times the players chose to play again, and who waited then.
    resets: Vec<Vec<PlayerId>>,
    /// The intro, in seconds, when set.
    intro_secs: Option<u32>,
    /// No one wins.
    draw: bool,
    /// The world won: a defeat for those who played (`Game::verdict`).
    lost: bool,
    /// The ghosts that came (the request and the ghost), and the courses of those saved.
    ghosts: Vec<(u64, Option<u64>)>,
    saved: Vec<String>,
    /// The players waiting in the gallery, out of play though not out (`Game::in_play`).
    gallery: Vec<PlayerId>,
    /// The last seconds replayed at the end, when set.
    replay_secs: Option<u32>,
    /// Whether it has an option of its own, Pace, and the Pace of each round it started.
    paced: bool,
    paces: Vec<String>,
    /// The accessories it lends, when set (`Settings::loadout`).
    loadout: Option<Vec<ItemId>>,
    /// The compass of return, when set (`Settings::return_compass`).
    compass: Option<ItemId>,
    /// Whether it plays with bots, and the ticks it gave each bot its orders.
    bots: bool,
    bot_ticks: HashMap<PlayerId, u32>,
    /// Played in single rounds only: no Match (`Game::has_series`).
    single: bool,
    /// Whether it has an option of its own, Size: a round of 4 (`big`, the default) or of 2.
    sized: bool,
    /// Whether it lays a map of its own at each intro, which its goal names (`last.goal.<n>`, the
    /// intros so far), and colours its players itself (`0x0000<id>`).
    mapped: bool,
}

impl Game for Last {
    fn setup(_: &mut Registry) -> Self {
        unreachable!("the tests make it themselves")
    }

    fn settings(&self) -> Settings {
        let (x, y, z) = WAITING;
        let min = self.min_players.unwrap_or(2);
        let mut settings = Settings::new("Last one standing", min, 4, v(x, y, z));
        let (x, y, z) = SPECTATORS;
        settings.spectator_spawn = v(x, y, z);
        if self.teams {
            settings.teams = vec!["Red".to_string(), "Blue".to_string()];
        }
        settings.display_name = "last.name".to_string();
        settings.intro_goal = "last.goal".to_string();
        settings.intro_rules = vec![
            rule("iron_sword", "last.rule.fight"),
            rule("", "last.rule.last"),
        ];
        if let Some(secs) = self.intro_secs {
            settings.intro_secs = secs;
        }
        if let Some(secs) = self.replay_secs {
            settings.replay_secs = secs;
        }
        settings.loadout.clone_from(&self.loadout);
        settings.return_compass = self.compass;
        settings
    }

    fn options(&self) -> Vec<GameOption> {
        if self.sized {
            let sizes = [("big", "last.size.big"), ("small", "last.size.small")];
            return vec![GameOption::new("size", "last.option.size", &sizes)];
        }
        if !self.paced {
            return Vec::new();
        }
        let pace = GameOption::new(
            "pace",
            "last.option.pace",
            &[("slow", "last.pace.slow"), ("fast", "last.pace.fast")],
        );
        vec![pace.with_default("fast")]
    }

    fn has_series(&self) -> bool {
        !self.single
    }

    fn settings_with(&self, mut settings: Settings, choices: &[(String, String)]) -> Settings {
        if crate::options::choice(choices, "size") == "small" {
            settings.max_players = 2;
        }
        if self.mapped {
            settings.intro_goal = format!("last.goal.{}", self.intros.len());
        }
        settings
    }

    fn colour(&self, _: &Ctx, player: PlayerId) -> Option<u32> {
        self.mapped.then_some(player as u32)
    }

    fn reset(&mut self, ctx: &mut Ctx) {
        self.resets.push(ctx.participants());
    }

    fn on_intro(&mut self, _: &mut Ctx) {
        self.intros.push(self.started);
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.started += 1;
        self.paces.push(ctx.option("pace").to_string());
        let (x, y, z) = ARENA;
        for player in ctx.alive() {
            ctx.host.teleport(player, v(x, y, z));
        }
    }

    fn on_tick(&mut self, _: &mut Ctx) {
        self.ticks += 1;
    }

    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        self.deaths.push((player, killer));
        ctx.eliminate(player);
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.alive().len() <= 1
    }

    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && !self.gallery.contains(&player)
    }

    fn on_ghost_loaded(
        &mut self,
        _: &mut Ctx,
        request: u64,
        ghost: Result<Option<rustcraft_modapi::network::LoadedGhost>, String>,
    ) {
        self.ghosts
            .push((request, ghost.unwrap().map(|ghost| ghost.ghost)));
    }

    fn on_ghost_saved(
        &mut self,
        _: &mut Ctx,
        course: &str,
        _: &str,
        _: Result<rustcraft_modapi::network::SavedGhost, String>,
    ) {
        self.saved.push(course.to_string());
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let mut standings = if self.teams {
            ctx.team_standings(&[3, 1])
        } else {
            ctx.survival_standings()
        };
        if self.draw {
            for standing in &mut standings {
                standing.won = false;
            }
        }
        standings
    }

    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        (self.lost
            && ctx
                .member(viewer)
                .is_some_and(|m| m.role == Role::Participant))
        .then_some(Verdict::Defeat)
    }

    fn has_bots(&self) -> bool {
        self.bots
    }

    /// Each bot walks to the arena.
    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        *self.bot_ticks.entry(bot).or_default() += 1;
        let (x, y, z) = ARENA;
        let orders = rustcraft_modapi::bots::Orders {
            goal: Some(v(x, y, z)),
            ..rustcraft_modapi::bots::standing()
        };
        ctx.host.order_bot(bot, &orders);
    }

    /// The placement, as a stat the hub would read.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        vec![("place".to_string(), i64::from(standing.placement))]
    }
}

struct Round {
    kit: MiniGame<Last>,
    host: FakeHost,
    now: u64,
}

impl Round {
    fn new(game: Last) -> Self {
        Self {
            kit: MiniGame::new(game),
            host: FakeHost::default(),
            now: 1000,
        }
    }

    fn join(&mut self, player: PlayerId) {
        self.host.online.push(player);
        self.kit.player_joined(&mut self.host, player);
    }

    fn leave(&mut self, player: PlayerId) {
        self.host.online.retain(|&id| id != player);
        self.kit.player_left(&mut self.host, player);
    }

    fn ticks(&mut self, count: u64) {
        for _ in 0..count {
            self.now += 1;
            self.kit.tick(&mut self.host, self.now);
        }
    }

    /// `player` runs `/start`.
    fn vote(&mut self, player: PlayerId) -> Result<String, String> {
        self.kit.command(&mut self.host, "start", &[], player)
    }

    fn countdown(&self) -> Option<u64> {
        match self.kit.phase() {
            Phase::Waiting { countdown } => countdown,
            phase => panic!("not waiting: {phase:?}"),
        }
    }

    /// Joins `players` and runs the countdown and the intro out.
    fn playing(players: &[PlayerId], game: Last) -> Self {
        let mut round = Self::new(game);
        for &player in players {
            round.join(player);
        }
        for _ in 0..20 * 20 {
            if round.kit.phase() == (Phase::Intro { left: INTRO }) {
                break;
            }
            round.ticks(1);
        }
        assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
        round.ticks(INTRO);
        assert_eq!(round.kit.phase(), Phase::Playing);
        round
    }
}

#[test]
fn a_lone_player_waits_without_a_countdown() {
    let mut round = Round::new(Last::default());
    round.join(1);
    assert_eq!(round.countdown(), None);
    assert_eq!(round.host.last_phase(), NetworkPhase::Waiting);
    assert_eq!(round.host.at(1), WAITING);
    assert_eq!(round.host.spawns[&1], Some(WAITING));
    assert_eq!(round.host.modes[&1], GameMode::Adventure);
    round.ticks(1000);
    assert_eq!(round.countdown(), None);
}

#[test]
fn enough_players_start_the_countdown() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    assert_eq!(round.countdown(), Some(20 * 20));
    // the hub was told each time the players changed
    assert_eq!(round.host.phases.len(), 2);
    round.ticks(20);
    assert_eq!(round.countdown(), Some(19 * 20));
}

#[test]
fn a_departure_during_the_countdown_stops_it() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(100);
    round.leave(2);
    assert_eq!(round.countdown(), None);
    assert!(round.host.titles_of(1).contains(&"minigame.cancelled"));
    assert_eq!(round.kit.state().roster.members.len(), 1);
    assert_eq!(round.host.last_phase(), NetworkPhase::Waiting);
    // it never starts alone
    round.ticks(1000);
    assert_eq!(round.countdown(), None);
    // and a new arrival starts it from the beginning
    round.join(3);
    assert_eq!(round.countdown(), Some(20 * 20));
}

#[test]
fn a_full_round_shortens_the_countdown() {
    let mut round = Round::new(Last::default());
    for player in 1..=4 {
        round.join(player);
    }
    assert_eq!(round.countdown(), Some(5 * 20));
}

#[test]
fn an_arrival_past_the_maximum_goes_back_to_the_lobby() {
    let mut round = Round::new(Last::default());
    for player in 1..=5 {
        round.join(player);
    }
    assert_eq!(round.host.lobby, vec![5]);
    assert_eq!(
        round.kit.state().roster.get(5).unwrap().role,
        Role::Spectator
    );
}

#[test]
fn the_countdown_counts_down_then_the_round_starts() {
    let round = Round::playing(&[1, 2], Last::default());
    assert_eq!(round.kit.game().started, 1);
    assert_eq!(round.host.last_phase(), NetworkPhase::Playing);
    // the intro has the 3, 2, 1 and the start
    let titles = round.host.titles_of(1);
    assert_eq!(titles, ["10"]);
    assert_eq!(round.host.at(1), ARENA);
    assert_eq!(round.host.at(2), ARENA);
}

#[test]
fn the_round_ticks_the_game() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.ticks(40);
    assert_eq!(round.kit.game().ticks, 40);
    assert_eq!(round.kit.state().roster.elapsed, 40);
}

#[test]
fn a_game_with_a_loadout_lends_it_at_each_arrival_and_start_and_one_without_none() {
    const KNEE_PADS: ItemId = 301;
    const SLIDE_GREAVES: ItemId = 302;
    let loadout = vec![KNEE_PADS, SLIDE_GREAVES];
    let game = Last {
        loadout: Some(loadout.clone()),
        ..Last::default()
    };
    let mut round = Round::new(game);
    round.join(1);
    assert_eq!(round.host.lent[&1], (loadout.clone(), 1), "lent at once");
    round.join(2);
    let mut round = Round::playing(
        &[1, 2],
        Last {
            loadout: Some(loadout.clone()),
            ..Last::default()
        },
    );
    assert_eq!(round.host.lent[&1].0, loadout);
    assert!(round.host.lent[&1].1 >= 2, "lent again at the start");
    // a spectator keeps it locked too
    round.join(3);
    assert_eq!(round.host.lent[&3].0, loadout);

    let round = Round::playing(&[1, 2], Last::default());
    assert!(round.host.lent.is_empty(), "their own, unlocked");
}

#[test]
fn the_compass_of_return_stays_in_the_last_slot_and_takes_back_to_the_start() {
    const COMPASS: ItemId = 77;
    let game = Last {
        compass: Some(COMPASS),
        ..Last::default()
    };
    let mut round = Round::playing(&[1, 2, 3], game);
    for player in [1, 2, 3] {
        assert_eq!(round.host.count_item(player, COMPASS), 1, "one each");
        assert!(round
            .host
            .slots
            .contains(&(player, crate::RETURN_COMPASS_SLOT, COMPASS)));
        assert!(round
            .host
            .told_lang
            .iter()
            .any(|(id, text)| *id == player && text.key == "minigame.compass.help"));
    }
    let click = |player: PlayerId, item: ItemId| rustcraft_modapi::ItemUseEvent {
        player,
        item,
        target: None,
        against: None,
    };

    // Stuck somewhere: the compass takes back to the start, the waiting spawn by default
    round.host.positions.insert(1, (50.0, 30.0, 50.0));
    round.kit.use_item(&mut round.host, click(1, COMPASS));
    assert_eq!(round.host.at(1), WAITING);
    assert_eq!(
        round.host.cooldowns,
        vec![(1, COMPASS, crate::RETURN_COMPASS_COOLDOWN_TICKS as u32)]
    );
    // Not again before its cooldown, and another item does nothing
    round.host.positions.insert(1, (50.0, 30.0, 50.0));
    round.ticks(20);
    round.kit.use_item(&mut round.host, click(1, COMPASS));
    round.kit.use_item(&mut round.host, click(1, 5));
    assert_eq!(round.host.at(1), (50.0, 30.0, 50.0));
    assert_eq!(
        round.host.action_bars.last().unwrap().1.key,
        "minigame.compass.wait"
    );
    round.ticks(crate::RETURN_COMPASS_COOLDOWN_TICKS);
    round.kit.use_item(&mut round.host, click(1, COMPASS));
    assert_eq!(round.host.at(1), WAITING, "once it recharged");

    // An inventory emptied, or a compass dropped, gets it back at the next tick; a spare picked
    // up is taken
    round.host.clear_inventory(2);
    round.host.take_item(3, COMPASS, 1);
    round.host.items.insert((1, COMPASS), 2);
    round.ticks(1);
    for player in [1, 2, 3] {
        assert_eq!(round.host.count_item(player, COMPASS), 1);
    }

    // A player out has none and cannot use one
    round.kit.player_died(&mut round.host, 3, None);
    round.kit.player_respawned(&mut round.host, 3);
    round.ticks(1);
    assert_eq!(round.host.count_item(3, COMPASS), 0);
    round.kit.use_item(&mut round.host, click(3, COMPASS));
    assert_eq!(round.host.at(3), SPECTATORS);

    // The results take them away
    round.kit.player_died(&mut round.host, 2, None);
    round.ticks(1);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    assert_eq!(round.host.count_item(1, COMPASS), 0);
}

#[test]
fn a_game_without_the_compass_of_return_gives_none() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.ticks(20);
    assert!(round.host.slots.is_empty());
}

#[test]
fn a_late_arrival_watches() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.join(3);
    let member = round.kit.state().roster.get(3).unwrap();
    assert_eq!(member.role, Role::Spectator);
    assert_eq!(round.host.at(3), SPECTATORS);
    assert_eq!(round.host.spawns[&3], Some(SPECTATORS));
    assert!(round.host.titles_of(3).contains(&"minigame.spectating"));
    assert_eq!(round.kit.phase(), Phase::Playing);
}

#[test]
fn a_death_puts_out_and_the_respawn_watches() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.kit.player_died(&mut round.host, 1, Some(2));
    assert_eq!(round.kit.game().deaths, vec![(1, Some(2))]);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert!(!round.kit.state().roster.get(1).unwrap().alive());
    assert_eq!(round.host.spawns[&1], Some(SPECTATORS));
    // dead, it is not moved before it respawns
    assert_eq!(round.host.at(1), ARENA);
    round.kit.player_respawned(&mut round.host, 1);
    assert_eq!(round.host.at(1), SPECTATORS);
    assert_eq!(round.host.modes[&1], GameMode::Adventure);
}

#[test]
fn the_last_one_standing_wins_and_the_results_go_once() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.ticks(40);
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(40);
    round.kit.player_died(&mut round.host, 3, None);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    assert_eq!(round.host.last_phase(), NetworkPhase::Ending);
    assert_eq!(round.host.reports.len(), 1);
    let report: Vec<_> = round.host.reports[0]
        .iter()
        .map(|result| (result.account.as_str(), result.placement, result.won))
        .collect();
    assert_eq!(
        report,
        vec![("acc-2", 1, true), ("acc-3", 2, false), ("acc-1", 3, false)]
    );
    // with what the game counted of each player's round
    let stats: Vec<_> = round.host.stats[0]
        .iter()
        .map(|stat| (stat.account.as_str(), stat.name.as_str(), stat.value))
        .collect();
    assert_eq!(
        stats,
        [
            ("acc-2", "place", 1),
            ("acc-3", "place", 2),
            ("acc-1", "place", 3)
        ]
    );
    // deaths on the podium change nothing
    round.kit.player_died(&mut round.host, 2, None);
    round.ticks(5);
    assert_eq!(round.host.reports.len(), 1);
}

#[test]
fn the_podium_ends_in_the_lobby() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.join(3);
    round.kit.player_died(&mut round.host, 1, None);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.ticks(ENDING - 1);
    assert!(round.host.lobby.is_empty());
    round.ticks(1);
    assert_eq!(round.kit.phase(), Phase::Closed);
    assert_eq!(round.host.lobby, vec![1, 2, 3]);
    // whoever comes now is sent back at once
    round.join(4);
    assert_eq!(round.host.lobby, vec![1, 2, 3, 4]);
    assert_eq!(round.host.reports.len(), 1);
}

#[test]
fn a_departure_during_the_round_puts_out() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.ticks(20);
    round.leave(2);
    let member = round.kit.state().roster.get(2).unwrap();
    assert!(!member.connected && !member.alive());
    assert_eq!(round.kit.phase(), Phase::Playing);
    round.leave(3);
    // the results keep those who left, by their account
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    let accounts: Vec<_> = round.host.reports[0]
        .iter()
        .map(|result| result.account.as_str())
        .collect();
    assert_eq!(accounts, vec!["acc-1", "acc-3", "acc-2"]);
}

#[test]
fn a_round_whose_players_all_left_ends() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.leave(1);
    // over at once for the game: one left
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.leave(2);
    round.ticks(ENDING);
    assert_eq!(round.kit.phase(), Phase::Closed);
    assert!(round.host.lobby.is_empty());
}

#[test]
fn a_player_without_an_account_is_left_out_of_the_report() {
    let mut round = Round::playing(&[1, 99], Last::default());
    round.kit.player_died(&mut round.host, 1, None);
    let accounts: Vec<_> = round.host.reports[0]
        .iter()
        .map(|result| result.account.as_str())
        .collect();
    assert_eq!(accounts, vec!["acc-1"]);
    assert_eq!(round.kit.state().standings.len(), 2);
}

#[test]
fn a_failed_way_back_is_asked_again() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(ENDING);
    assert_eq!(round.host.lobby, vec![1, 2]);
    round.kit.queue_result(
        &mut round.host,
        1,
        &QueueOutcome::Failed("no lobby".to_string()),
    );
    round
        .kit
        .queue_result(&mut round.host, 2, &QueueOutcome::Sent);
    round.ticks(LOBBY_RETRY_TICKS - 1);
    assert_eq!(round.host.lobby, vec![1, 2]);
    round.ticks(1);
    assert_eq!(round.host.lobby, vec![1, 2, 1]);
    // an error at once is asked again too
    round.host.lobby_answer = Some("busy".to_string());
    round.kit.command(&mut round.host, "lobby", &[], 2).unwrap();
    round.ticks(LOBBY_RETRY_TICKS);
    assert_eq!(round.host.lobby, vec![1, 2, 1, 2, 2]);
}

#[test]
fn off_the_network_the_way_back_is_not_asked_again() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.host.lobby_answer = Some("unavailable".to_string());
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(ENDING + LOBBY_RETRY_TICKS * 3);
    assert_eq!(round.host.lobby, vec![1, 2]);
    assert!(round.kit.state().lobby_retries.is_empty());
}

#[test]
fn the_teams_are_dealt_in_turn_and_ranked_by_score() {
    let game = Last {
        teams: true,
        ..Last::default()
    };
    let mut round = Round::playing(&[1, 2, 3, 4], game);
    let teams: Vec<_> = (1..=4)
        .map(|player| round.kit.state().roster.get(player).unwrap().team)
        .collect();
    assert_eq!(teams, vec![Some(0), Some(1), Some(0), Some(1)]);
    // told to the server, which keeps a team from hurting itself
    let names = &round.kit.settings().teams;
    for (player, team) in (1..=4).zip(teams) {
        let name = team.map(|team| names[team].clone());
        assert_eq!(round.host.teams[&player], name, "{player}");
    }
    for player in [1, 2, 3] {
        round.kit.player_died(&mut round.host, player, None);
    }
    let report: Vec<_> = round.host.reports[0]
        .iter()
        .map(|result| {
            (
                result.account.as_str(),
                result.placement,
                result.won,
                result.score,
            )
        })
        .collect();
    assert_eq!(
        report,
        vec![
            ("acc-1", 1, true, 3),
            ("acc-3", 1, true, 3),
            ("acc-2", 2, false, 1),
            ("acc-4", 2, false, 1)
        ]
    );
}

#[test]
fn the_side_panel_follows_the_phases_and_is_sent_when_it_changes() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.ticks(1);
    let (_, title, lines) = round.host.sidebars.last().unwrap().clone();
    assert_eq!(title, "Last one standing");
    assert_eq!(
        lines[0],
        lang_line("minigame.sidebar.players_of", &["1", "4"])
    );
    round.ticks(50);
    // nothing changed: sent once
    assert_eq!(round.host.sidebars.len(), 1);
    round.join(2);
    round.ticks(1);
    let lines = &round.host.sidebars.last().unwrap().2;
    assert!(
        lines.contains(&lang_line("minigame.sidebar.starting_in", &["20"])),
        "{lines:?}"
    );
    round.ticks(20 * 20);
    let lines = &round.host.sidebars.last().unwrap().2;
    assert_eq!(
        lines,
        &[
            lang_line("minigame.sidebar.players", &["2"]),
            String::new(),
            lang_line("minigame.sidebar.get_ready", &[]),
        ]
    );
    round.ticks(INTRO);
    let lines = &round.host.sidebars.last().unwrap().2;
    assert!(
        lines[0].starts_with(&lang_line("minigame.sidebar.time", &["0:0"])),
        "{lines:?}"
    );
    assert_eq!(lines[1], lang_line("minigame.sidebar.alive", &["2"]));
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(1);
    let lines = &round.host.sidebars.last().unwrap().2;
    assert_eq!(lines[0], lang_line("minigame.over", &[]));
    assert_eq!(lines[2], "1. P2 (0)");
    for (_, title, lines) in &round.host.sidebars {
        assert!(title.chars().count() <= 40 && lines.len() <= 15);
    }
}

#[test]
fn a_line_of_the_side_panel_is_cut_to_what_it_reads_its_colour_tags_not_counted() {
    let plain = |line: &str| {
        let mut text = line.to_string();
        for tag in [
            "{ember}", "{gold}", "{frost}", "{green}", "{red}", "{grey}", "{white}", "{/}",
        ] {
            text = text.replace(tag, "");
        }
        text
    };
    let width = sidebar::MAX_CHARS;
    // a row coloured from end to end, as wide as the panel: nothing of it is lost
    let full = format!(
        "{{ember}}{}{{/}}{}",
        "a".repeat(width / 2),
        "b".repeat(width / 2)
    );
    assert_eq!(sidebar::clip(&full), full);
    // longer: cut to the width of what it reads, its last tag kept whole
    let long = format!(
        "{{frost}}{}{{/}}{}{{gold}}x",
        "a".repeat(width),
        "b".repeat(width)
    );
    let cut = sidebar::clip(&long);
    assert_eq!(plain(&cut), "a".repeat(width));
    assert!(cut.starts_with("{frost}"), "{cut}");
    // no tag is ever cut in half, whatever the width it falls at
    for at in 0..=width {
        let line = format!("{}{{white}}{}", "c".repeat(at), "d".repeat(width));
        let cut = sidebar::clip(&line);
        assert_eq!(plain(&cut).chars().count(), width, "{cut}");
        assert!(!cut.contains('{') || cut.contains("{white}"), "{cut}");
    }
    // braces that are no tag are text, counted as such
    let braces = "{0}".repeat(width);
    assert_eq!(sidebar::clip(&braces).chars().count(), width);
}

#[test]
fn the_state_survives_a_reload() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.ticks(30);
    round.kit.player_died(&mut round.host, 1, None);
    let bytes = round.kit.save();
    let mut reloaded = MiniGame::new(Last::default());
    reloaded.load(&bytes);
    assert_eq!(reloaded.state(), round.kit.state());
    assert_eq!(reloaded.game().ticks, 30);
    assert_eq!(reloaded.game().started, 1);
    // and the round goes on
    reloaded.player_died(&mut round.host, 2, None);
    assert!(matches!(reloaded.phase(), Phase::Ending { .. }));
}

#[test]
fn the_shards_are_told_to_their_players() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.kit.player_died(&mut round.host, 1, None);
    let credits = vec![rustcraft_modapi::network::Credit {
        account: "acc-2".to_string(),
        coins: 12,
    }];
    round.kit.report_result(&mut round.host, Ok(credits));
    assert!(round
        .host
        .told_lang
        .contains(&(2, lang("minigame.chat.shards", &["12"]))));
}

#[test]
fn the_ghosts_answers_reach_the_game_and_give_the_gap() {
    use rustcraft_modapi::network::{LoadedGhost, SavedGhost};
    let mut round = Round::playing(&[1, 2], Last::default());
    let ghost = LoadedGhost {
        ghost: 7,
        account: "acc-2".to_string(),
        name: "P2".to_string(),
        time_ms: 61_000,
    };
    round.kit.ghost_loaded(&mut round.host, 3, Ok(Some(ghost)));
    round.kit.ghost_loaded(&mut round.host, 4, Ok(None));
    let saved = SavedGhost {
        best: true,
        course_record: false,
    };
    round
        .kit
        .ghost_saved(&mut round.host, "main", "acc-1", Ok(saved));
    assert_eq!(round.kit.game().ghosts, vec![(3, Some(7)), (4, None)]);
    assert_eq!(round.kit.game().saved, vec!["main".to_string()]);

    round.host.ghost_times.insert(7, 20_000);
    let at = v(0.0, 64.0, 0.0);
    let gap = crate::ghost::gap_at(&round.host, 7, at, 21_250);
    assert_eq!(gap.as_deref(), Some("{red}+1.3 s{/}"));
    assert_eq!(crate::ghost::gap_at(&round.host, 8, at, 21_250), None);
}

/// The numbers of a game of teams: two teams, four players to start the usual countdown.
fn teams_of_four() -> Last {
    Last {
        teams: true,
        min_players: Some(4),
        ..Last::default()
    }
}

const READY_TICKS: u64 = READY_COUNTDOWN_SECS as u64 * 20;

#[test]
fn start_marks_its_author_ready_and_again_takes_it_back() {
    let mut round = Round::new(Last::default());
    for player in 1..=3 {
        round.join(player);
    }
    assert_eq!(round.vote(1), Ok(String::new()));
    assert_eq!(round.kit.state().ready, vec![1]);
    // everyone is told, its author with them
    for player in 1..=3 {
        assert!(
            round
                .host
                .told_lang_to(player)
                .contains(&lang("minigame.chat.ready", &["P1", "1", "3"])),
            "{player}"
        );
    }
    // one ready of three changes nothing to the countdown
    assert_eq!(round.countdown(), Some(20 * 20));
    assert_eq!(round.vote(1), Ok(String::new()));
    assert!(round.kit.state().ready.is_empty());
    assert!(round
        .host
        .told_lang_to(2)
        .contains(&lang("minigame.chat.not_ready", &["P1", "0", "3"])));
}

#[test]
fn everyone_ready_starts_the_round_in_three_seconds() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(20);
    assert_eq!(round.countdown(), Some(19 * 20));
    round.vote(1).unwrap();
    assert_eq!(round.countdown(), Some(19 * 20));
    round.vote(2).unwrap();
    assert_eq!(round.countdown(), Some(READY_TICKS));
    assert!(round
        .host
        .told_lang_to(1)
        .contains(&lang("minigame.chat.all_ready", &["3"])));
    round.ticks(READY_TICKS - 1);
    assert!(matches!(round.kit.phase(), Phase::Waiting { .. }));
    round.ticks(1);
    assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
    round.ticks(INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.kit.game().started, 1);
    // the votes are cleared at the start
    assert!(round.kit.state().ready.is_empty());
    assert!(!round.kit.state().voted);
}

#[test]
fn a_vote_never_lengthens_a_shorter_countdown() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(19 * 20);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    assert_eq!(round.countdown(), Some(20));
}

#[test]
fn everyone_ready_starts_a_round_of_teams_below_its_minimum() {
    let mut round = Round::new(teams_of_four());
    round.join(1);
    round.join(2);
    assert_eq!(round.countdown(), None);
    round.vote(1).unwrap();
    assert_eq!(round.countdown(), None);
    round.vote(2).unwrap();
    assert_eq!(round.countdown(), Some(READY_TICKS));
    round.ticks(READY_TICKS + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    // one in each team
    let teams: Vec<_> = [1, 2]
        .map(|player| round.kit.state().roster.get(player).unwrap().team)
        .to_vec();
    assert_eq!(teams, vec![Some(0), Some(1)]);
}

#[test]
fn the_members_of_a_group_play_in_one_team() {
    // whatever the order they came in: 1 and 2 would play apart, 1 and 3 together
    for late in 2..=4 {
        let mut round = Round::new(teams_of_four());
        round.host.parties.insert(1, "friends".to_string());
        round.host.parties.insert(late, "friends".to_string());
        for player in 1..=4 {
            round.join(player);
        }
        for player in 1..=4 {
            round.vote(player).unwrap();
        }
        round.ticks(READY_TICKS + INTRO);
        assert_eq!(round.kit.phase(), Phase::Playing);
        let team = |player| round.kit.state().roster.get(player).unwrap().team;
        assert!(team(1).is_some());
        assert_eq!(team(1), team(late), "1 and {late}");
        // the two others make the other team
        let others: Vec<_> = (2..=4).filter(|&p| p != late).map(team).collect();
        assert_eq!(others[0], others[1]);
        assert_ne!(others[0], team(1));
    }
}

#[test]
fn a_round_of_teams_takes_one_player_per_team_even_by_vote() {
    let mut round = Round::new(teams_of_four());
    round.join(1);
    round.vote(1).unwrap();
    assert_eq!(round.countdown(), None);
    round.ticks(100);
    assert_eq!(round.countdown(), None);
    // a game for two or more does not start alone
    let mut round = Round::new(Last::default());
    round.join(1);
    round.vote(1).unwrap();
    assert_eq!(round.countdown(), None);
    // a game that can be played alone does
    let mut round = Round::new(Last {
        min_players: Some(1),
        ..Last::default()
    });
    round.join(1);
    round.vote(1).unwrap();
    assert_eq!(round.countdown(), Some(READY_TICKS));
    round.ticks(READY_TICKS + INTRO);
    assert_eq!(round.kit.game().started, 1);
}

#[test]
fn on_the_bench_one_player_starts_any_game_alone() {
    for game in [Last::default(), teams_of_four()] {
        let mut round = Round::new(game);
        round.host.bench = true;
        round.join(1);
        round.vote(1).unwrap();
        assert_eq!(round.countdown(), Some(READY_TICKS));
        round.ticks(READY_TICKS + INTRO);
        assert_eq!(round.kit.game().started, 1);
    }
}

#[test]
fn an_arrival_not_ready_puts_back_the_usual_rules() {
    // below the minimum: the countdown stops
    let mut round = Round::new(teams_of_four());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    round.ticks(20);
    round.join(3);
    assert_eq!(round.countdown(), None);
    assert!(round.host.titles_of(1).contains(&"minigame.cancelled"));
    assert_eq!(round.kit.state().ready, vec![1, 2]);
    // once it is ready too, the vote's countdown starts again
    round.vote(3).unwrap();
    assert_eq!(round.countdown(), Some(READY_TICKS));
    // enough for the usual countdown: it starts from the beginning
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    round.ticks(20);
    round.join(3);
    assert_eq!(round.countdown(), Some(20 * 20));
    assert!(!round.kit.state().voted);
}

#[test]
fn a_departure_counts_the_votes_again() {
    let mut round = Round::new(Last::default());
    for player in 1..=3 {
        round.join(player);
    }
    round.vote(1).unwrap();
    round.vote(3).unwrap();
    // the one who left is no longer counted
    round.leave(3);
    assert_eq!(round.kit.state().ready, vec![1]);
    assert_eq!(round.countdown(), Some(20 * 20));
    // the one left not ready leaves: everyone is ready
    round.join(4);
    round.vote(4).unwrap();
    round.leave(2);
    assert_eq!(round.countdown(), Some(READY_TICKS));
}

#[test]
fn start_outside_the_waiting_is_refused() {
    let mut round = Round::new(Last::default());
    for player in 1..=5 {
        round.join(player);
    }
    // 5 came past the maximum: it watches, on its way to the lobby
    assert!(round.vote(5).is_err());
    assert!(round.kit.state().ready.is_empty());
    round.ticks(5 * 20);
    assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
    assert_eq!(
        round.vote(1),
        Err(sidebar::lang("minigame.command.started", &[]))
    );
    round.ticks(INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    for player in [1, 2, 3] {
        round.kit.player_died(&mut round.host, player, None);
    }
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    assert_eq!(
        round.vote(4),
        Err(sidebar::lang("minigame.command.over", &[]))
    );
}

#[test]
fn the_votes_survive_a_reload() {
    let mut round = Round::new(teams_of_four());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    let bytes = round.kit.save();
    let mut reloaded = MiniGame::new(teams_of_four());
    reloaded.load(&bytes);
    assert_eq!(reloaded.state(), round.kit.state());
    assert_eq!(reloaded.state().ready, vec![1, 2]);
    assert!(reloaded.state().voted);
    // and the vote's countdown goes on
    for now in 1..=READY_TICKS {
        reloaded.tick(&mut round.host, 2000 + now);
    }
    assert_eq!(reloaded.phase(), Phase::Intro { left: INTRO });
}

#[test]
fn the_waiting_room_is_sent_when_it_changes_and_taken_away_at_the_start() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.ticks(1);
    let (room, sent) = round.host.room_of(1);
    assert_eq!(
        room,
        Some(&WaitingRoom {
            title: "last.name".to_string(),
            players: vec![WaitingPlayer {
                name: "P1".to_string(),
                ready: false
            }],
            ready: false,
            countdown: None,
        })
    );
    assert_eq!(sent, 1);
    round.ticks(50);
    // nothing changed: sent once
    assert_eq!(round.host.room_of(1).1, 1);
    round.join(2);
    round.vote(2).unwrap();
    round.ticks(1);
    let mine = round.host.room_of(1).0.unwrap().clone();
    let theirs = round.host.room_of(2).0.unwrap().clone();
    assert_eq!(mine.countdown, Some(20));
    assert_eq!(
        mine.players.iter().map(|p| p.ready).collect::<Vec<_>>(),
        vec![false, true]
    );
    assert!(!mine.ready && theirs.ready);
    // a second later, the countdown changed
    round.ticks(20);
    assert_eq!(round.host.room_of(1).0.unwrap().countdown, Some(19));
    // the intro starts: taken away, once
    round.ticks(19 * 20);
    assert!(matches!(round.kit.phase(), Phase::Intro { .. }));
    assert_eq!(round.host.room_of(1).0, None);
    let sent = round.host.room_of(1).1;
    round.ticks(40);
    assert_eq!(round.host.room_of(1).1, sent);
    // a late arrival, a spectator, is never shown one
    round.join(3);
    round.ticks(1);
    assert_eq!(round.host.room_of(3).1, 0);
}

#[test]
fn the_side_panel_counts_the_votes() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.ticks(1);
    let lines = &round.host.sidebars.last().unwrap().2;
    assert_eq!(lines[1], lang_line("minigame.sidebar.ready", &["1", "2"]));
    assert!(
        lines.contains(&lang_line("minigame.sidebar.start_hint", &[])),
        "{lines:?}"
    );
}

/// Ends a round of `players` by the deaths of all but the last, who wins.
fn ended(players: &[PlayerId]) -> Round {
    let mut round = Round::playing(players, Last::default());
    round.ticks(40);
    for &player in &players[..players.len() - 1] {
        round.kit.player_died(&mut round.host, player, None);
    }
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.ticks(1);
    round
}

#[test]
fn the_intro_card_shows_then_counts_down_the_players_held_at_the_waiting_spawn() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(20 * 20);
    assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
    // the hub sends no one now
    assert_eq!(round.host.last_phase(), NetworkPhase::Playing);
    round.ticks(1);
    let card = round.host.intro_of(1).0.unwrap().clone();
    assert_eq!(
        card,
        RoundIntro {
            title: "last.name".to_string(),
            goal: "last.goal".to_string(),
            rules: vec![
                rule("iron_sword", "last.rule.fight"),
                rule("", "last.rule.last")
            ],
            countdown: None,
        }
    );
    // the teams are made and the players held where they waited, the game not started
    assert_eq!(round.host.at(1), WAITING);
    assert_eq!(round.host.modes[&1], GameMode::Adventure);
    assert_eq!(round.kit.game().started, 0);
    // the game was told of the intro as it began, before its start
    assert_eq!(round.kit.game().intros, [0]);
    // the beats of the last three seconds, each once
    let mut beats = Vec::new();
    for _ in 0..INTRO {
        round.ticks(1);
        let beat = round.host.intro_of(1).0.and_then(|card| card.countdown);
        if beats.last() != Some(&beat) {
            beats.push(beat);
        }
    }
    assert_eq!(beats, [None, Some(3), Some(2), Some(1), Some(0)]);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.kit.game().started, 1);
    assert_eq!(round.host.at(1), ARENA);
    // the start shows a second, then the card goes, once
    round.ticks(GO_TICKS);
    assert_eq!(round.host.intro_of(1).0, None);
    let sent = round.host.intro_of(1).1;
    assert_eq!(sent, 6, "the card, its four beats, then nothing");
    round.ticks(40);
    assert_eq!(round.host.intro_of(1).1, sent);
}

#[test]
fn the_intro_shows_what_the_game_laid_and_the_results_its_colours() {
    let mut round = Round::new(Last {
        mapped: true,
        ..Last::default()
    });
    round.join(1);
    round.join(2);
    round.ticks(20 * 20 + 1);
    let card = round.host.intro_of(1).0.unwrap().clone();
    assert_eq!(
        card.goal, "last.goal.1",
        "the settings asked again after on_intro"
    );
    round.ticks(INTRO + 40);
    assert_eq!(round.kit.phase(), Phase::Playing);
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(1);
    let results = round.host.results_of(2).0.unwrap().clone();
    let colours: Vec<u32> = results.rows.iter().map(|row| row.color).collect();
    assert_eq!(colours, [2, 1], "the game's colours, not the kit's");
}

#[test]
fn an_arrival_during_the_intro_watches_and_a_round_left_by_all_waits_again() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(20 * 20 + 10);
    round.join(3);
    assert_eq!(
        round.kit.state().roster.get(3).unwrap().role,
        Role::Spectator
    );
    assert_eq!(round.host.at(3), SPECTATORS);
    assert!(round.vote(1).is_err());
    round.leave(1);
    round.leave(2);
    round.ticks(INTRO);
    // no one left to play: the one there waits for the next round, as a participant
    assert_eq!(round.kit.phase(), Phase::Waiting { countdown: None });
    assert_eq!(round.kit.game().started, 0);
    assert_eq!(round.kit.state().roster.members.len(), 1);
    assert_eq!(
        round.kit.state().roster.get(3).unwrap().role,
        Role::Participant
    );
    assert_eq!(round.host.at(3), WAITING);
    assert_eq!(round.host.last_phase(), NetworkPhase::Waiting);
    assert!(round.host.reports.is_empty());
}

#[test]
fn without_an_intro_the_round_starts_at_once_with_its_titles() {
    let mut round = Round::new(Last {
        intro_secs: Some(0),
        ..Last::default()
    });
    round.join(1);
    round.join(2);
    round.ticks(20 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert!(
        round.kit.game().intros.is_empty(),
        "no intro, on_start alone"
    );
    let titles = round.host.titles_of(1);
    for second in ["10", "5", "4", "3", "2", "1", "minigame.go"] {
        assert!(titles.contains(&second), "{second} in {titles:?}");
    }
    round.ticks(40);
    assert_eq!(round.host.intro_of(1).1, 0);
}

#[test]
fn the_bar_shows_the_clock_and_the_players_and_is_sent_when_it_changes() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.ticks(1);
    let entry = |label: &str, color: u32, you: bool, out: bool| HudEntry {
        label: label.to_string(),
        value: String::new(),
        color,
        you,
        out,
    };
    assert_eq!(
        round.host.hud_of(2).0,
        Some(&RoundHud {
            clock: "0:00".to_string(),
            urgent: false,
            entries: vec![
                entry("P1", COLOURS[0], false, false),
                entry("P2", COLOURS[1], true, false),
                entry("P3", COLOURS[2], false, false),
            ],
            objective: String::new(),
        })
    );
    // the same second: sent once
    round.ticks(10);
    assert_eq!(round.host.hud_of(2).1, 1);
    round.ticks(10);
    assert_eq!(round.host.hud_of(2).0.unwrap().clock, "0:01");
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(1);
    assert!(round.host.hud_of(2).0.unwrap().entries[0].out);
    // a spectator sees it too, as no one's
    round.join(4);
    round.ticks(1);
    let hud = round.host.hud_of(4).0.unwrap();
    assert!(hud.entries.iter().all(|entry| !entry.you));
    // taken away with the round
    round.kit.player_died(&mut round.host, 3, None);
    round.ticks(1);
    assert_eq!(round.host.hud_of(2).0, None);
}

#[test]
fn the_bar_of_a_round_of_teams_counts_each_team() {
    let game = Last {
        teams: true,
        ..Last::default()
    };
    let mut round = Round::playing(&[1, 2, 3, 4], game);
    round.kit.player_died(&mut round.host, 2, None);
    round.ticks(1);
    let hud = round.host.hud_of(3).0.unwrap();
    let teams: Vec<_> = hud
        .entries
        .iter()
        .map(|entry| {
            (
                entry.label.as_str(),
                entry.value.as_str(),
                entry.color,
                entry.you,
            )
        })
        .collect();
    assert_eq!(
        teams,
        [
            ("Red", "2", COLOURS[0], true),
            ("Blue", "1", COLOURS[1], false)
        ]
    );
}

#[test]
fn the_results_show_each_player_its_verdict_and_its_shards() {
    let mut round = ended(&[1, 2]);
    let results = round.host.results_of(2).0.unwrap().clone();
    assert_eq!(results.title, "last.name");
    assert_eq!(results.verdict, Verdict::Victory);
    assert_eq!(round.host.results_of(1).0.unwrap().verdict, Verdict::Defeat);
    let rows: Vec<_> = results
        .rows
        .iter()
        .map(|row| {
            (
                row.placement,
                row.name.as_str(),
                row.score.as_str(),
                row.you,
            )
        })
        .collect();
    assert_eq!(rows, [(1, "P2", "2", true), (2, "P1", "2", false)]);
    assert_eq!(results.rows[0].stat, "minigame.results.score");
    assert_eq!(results.rows[0].color, COLOURS[1]);
    assert_eq!(
        (results.again, results.players, results.chosen),
        (0, 2, false)
    );
    assert_eq!(results.seconds, 15);
    assert_eq!(results.shards, None);
    // the shards come with the hub's answer
    let credits = vec![rustcraft_modapi::network::Credit {
        account: "acc-2".to_string(),
        coins: 12,
    }];
    round.kit.report_result(&mut round.host, Ok(credits));
    round.ticks(1);
    assert_eq!(round.host.results_of(2).0.unwrap().shards, Some(12));
    assert_eq!(round.host.results_of(1).0.unwrap().shards, None);
    // a late spectator played no part in it
    round.join(3);
    round.ticks(1);
    assert_eq!(round.host.results_of(3).0.unwrap().verdict, Verdict::Over);
}

#[test]
fn a_round_no_one_won_is_a_draw() {
    let mut round = Round::playing(
        &[1, 2],
        Last {
            draw: true,
            ..Last::default()
        },
    );
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(1);
    for player in [1, 2] {
        assert_eq!(
            round.host.results_of(player).0.unwrap().verdict,
            Verdict::Draw
        );
    }
}

#[test]
fn a_round_the_world_won_is_a_defeat_when_the_game_says_so() {
    let mut round = Round::playing(
        &[1, 2],
        Last {
            draw: true,
            lost: true,
            ..Last::default()
        },
    );
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(1);
    for player in [1, 2] {
        assert_eq!(
            round.host.results_of(player).0.unwrap().verdict,
            Verdict::Defeat
        );
    }
    // a late spectator still played no part in it
    round.join(3);
    round.ticks(1);
    assert_eq!(round.host.results_of(3).0.unwrap().verdict, Verdict::Over);
}

#[test]
fn play_again_keeps_those_who_chose_it_and_starts_a_second_round() {
    let mut round = ended(&[1, 2, 3]);
    // 1 and 3 choose to play again, 2 does not
    assert_eq!(
        round.kit.command(&mut round.host, "again", &[], 1),
        Ok(String::new())
    );
    assert!(round
        .host
        .told_lang_to(2)
        .contains(&lang("minigame.chat.wants_again", &["P1", "1", "3"])));
    round.kit.command(&mut round.host, "again", &[], 3).unwrap();
    round.ticks(1);
    let results = round.host.results_of(1).0.unwrap();
    assert_eq!(
        (results.again, results.players, results.chosen),
        (2, 3, true)
    );
    assert!(!round.host.results_of(2).0.unwrap().chosen);
    // the results showed two ticks already
    round.ticks(ENDING - 3);
    assert!(round.host.lobby.is_empty());
    round.ticks(1);
    // 2 went back to the lobby; 1 and 3 wait here, ready, the game's map put back
    assert_eq!(round.host.lobby, vec![2]);
    assert_eq!(round.kit.game().resets, vec![vec![1, 3]]);
    assert_eq!(round.kit.state().ready, vec![1, 3]);
    assert_eq!(round.kit.state().round, 1);
    assert_eq!(round.host.last_phase(), NetworkPhase::Waiting);
    assert_eq!(round.countdown(), Some(READY_TICKS));
    for player in [1, 3] {
        let member = round.kit.state().roster.get(player).unwrap();
        assert!(member.alive() && member.team.is_none());
        assert_eq!(round.host.at(player), WAITING);
        assert_eq!(round.host.spawns[&player], Some(WAITING));
        assert!(round
            .host
            .told_lang_to(player)
            .contains(&lang("minigame.chat.again", &["P1, P3"])));
    }
    assert_eq!(
        round.kit.state().roster.get(2).unwrap().role,
        Role::Spectator
    );
    // the results go, the waiting room comes
    round.ticks(1);
    assert_eq!(round.host.results_of(1).0, None);
    assert!(round.host.room_of(1).0.unwrap().ready);
    assert_eq!(round.host.room_of(2).0, None);
    round.leave(2);
    // the second round plays, and its results go to the hub too
    round.ticks(READY_TICKS + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.kit.game().started, 2);
    round.kit.player_died(&mut round.host, 3, None);
    assert_eq!(round.host.reports.len(), 2);
    let second: Vec<_> = round.host.reports[1]
        .iter()
        .map(|result| (result.account.as_str(), result.placement))
        .collect();
    assert_eq!(second, [("acc-1", 1), ("acc-3", 2)]);
}

#[test]
fn everyone_choosing_to_play_again_ends_the_results_at_once() {
    let mut round = ended(&[1, 2]);
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    round.ticks(1);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.kit.command(&mut round.host, "again", &[], 2).unwrap();
    round.ticks(1);
    assert_eq!(
        round.kit.phase(),
        Phase::Waiting {
            countdown: Some(READY_TICKS)
        }
    );
    assert!(round.host.lobby.is_empty());
}

#[test]
fn back_to_lobby_during_the_results_is_not_waited_for() {
    let mut round = ended(&[1, 2]);
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    round.kit.command(&mut round.host, "lobby", &[], 2).unwrap();
    round.ticks(1);
    // the one alone who wants to play again does, in a game that takes two: it waits
    assert_eq!(round.host.lobby, vec![2]);
    assert_eq!(round.kit.phase(), Phase::Waiting { countdown: None });
    assert_eq!(round.kit.state().ready, vec![1]);
}

#[test]
fn again_takes_back_the_choice_and_is_refused_outside_the_results() {
    let mut round = Round::new(Last::default());
    round.join(1);
    assert!(round.kit.command(&mut round.host, "again", &[], 1).is_err());
    let mut round = ended(&[1, 2]);
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    assert!(round.kit.state().again.is_empty());
    assert!(round
        .host
        .told_lang_to(2)
        .contains(&lang("minigame.chat.not_again", &["P1", "0", "2"])));
    // no one chose: everyone goes back to the lobby, as before
    round.ticks(ENDING);
    assert_eq!(round.kit.phase(), Phase::Closed);
    assert_eq!(round.host.lobby, vec![1, 2]);
}

#[test]
fn the_choices_survive_a_reload() {
    let mut round = ended(&[1, 2]);
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    let bytes = round.kit.save();
    let mut reloaded = MiniGame::new(Last::default());
    reloaded.load(&bytes);
    assert_eq!(reloaded.state(), round.kit.state());
    assert_eq!(reloaded.state().again, vec![1]);
}

#[test]
fn a_player_out_of_play_may_follow_those_in_play_until_the_round_ends() {
    let mut round = Round::playing(&[1, 2, 3], Last::default());
    round.ticks(1);
    // everyone plays: nobody watches, and nothing is sent to take away what was never shown
    for player in [1, 2, 3] {
        assert_eq!(round.host.watching_of(player), (None, 0));
    }

    // out, a player may follow the two still in play, with their names and colours
    round.kit.player_died(&mut round.host, 1, Some(2));
    round.ticks(1);
    assert_eq!(round.host.watching_of(1), (Some(vec![2, 3]), 1));
    let (players, _) = FakeHost::last_of(&round.host.spectating, 1);
    let second = &players.unwrap()[0];
    assert_eq!((second.name.as_str(), second.color), ("P2", COLOURS[1]));
    round.ticks(5);
    assert_eq!(round.host.watching_of(1).1, 1, "sent once while it holds");

    // a late arrival watches too, every player in play
    round.join(4);
    round.ticks(1);
    assert_eq!(round.host.watching_of(4), (Some(vec![2, 3]), 1));

    // a game that holds a player in its gallery says it is out of play: the others no longer
    // follow it, and it may follow the last one
    round.kit.game_mut().gallery.push(3);
    round.ticks(1);
    assert_eq!(round.host.watching_of(1), (Some(vec![2]), 2));
    assert_eq!(round.host.watching_of(3), (Some(vec![2]), 1));
    assert_eq!(round.host.watching_of(2), (None, 0));

    // the round ends: everyone gets its own eyes back, once
    round.kit.player_died(&mut round.host, 3, None);
    round.ticks(2);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    for (player, sent) in [(1, 3), (3, 2), (4, 3)] {
        assert_eq!(
            round.host.watching_of(player),
            (None, sent),
            "player {player}"
        );
    }
    assert_eq!(round.host.watching_of(2), (None, 0));
}

#[test]
fn the_camera_turns_about_the_stage_in_the_intro_then_about_the_winner_before_the_results() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    while round.kit.phase() != (Phase::Intro { left: INTRO }) {
        round.ticks(1);
    }
    // the intro: half a turn about the stage, the waiting spawn by default, for as long
    let (x, y, z) = WAITING;
    let orbit = CameraShot {
        subject: CameraSubject::Orbit(CameraOrbit {
            centre: v(x, y, z),
            radius: 20.0,
            height: 9.6,
        }),
        seconds: 5.0,
        caption: rustcraft_modapi::client::lang("", &[]),
    };
    for player in [1, 2] {
        assert_eq!(round.host.shot_of(player), (Some(&orbit), 1));
    }
    round.ticks(INTRO - 1);
    assert_eq!(round.host.shot_of(1).1, 1, "sent once");
    round.ticks(1);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(
        round.host.shot_of(1),
        (None, 2),
        "the eyes back for the round"
    );

    // the last one standing: the camera turns about it, sent before the results
    round.ticks(40);
    round.kit.player_died(&mut round.host, 1, None);
    round.host.sent.clear();
    round.ticks(1);
    assert_eq!(round.host.sent[..2], ["shot", "results"]);
    let shot = round.host.shot_of(1).0.unwrap().clone();
    assert_eq!(shot.subject, CameraSubject::Players(vec![2]));
    assert_eq!(shot.seconds, 3.0);
    assert_eq!(shot.caption.key, "minigame.shot.winner");
    assert_eq!(shot.caption.args, ["P2"]);
    assert_eq!(round.host.shot_of(2).0, Some(&shot));
    // the results count the whole of the ending, the shot's time in it
    assert_eq!(round.host.results_of(1).0.unwrap().seconds, 15);
    round.ticks(3 * 20 - 2);
    assert_eq!(round.host.shot_of(1).1, 3);
    round.ticks(1);
    assert_eq!(round.host.shot_of(1), (None, 4));
    assert!(round.host.results_of(1).0.is_some());

    // a round no one wins ends with no shot
    let mut round = Round::playing(
        &[1, 2],
        Last {
            draw: true,
            ..Last::default()
        },
    );
    round.kit.player_died(&mut round.host, 1, None);
    round.ticks(5);
    assert!(round.host.results_of(1).0.is_some());
    assert_eq!(round.host.shot_of(1).1, 2, "the intro's and its end");
}

impl Round {
    /// The replay `player` was last sent, which must play.
    fn replay(&self, player: PlayerId) -> Replay {
        self.host
            .replay_of(player)
            .0
            .expect("a replay plays")
            .clone()
    }

    /// `player` runs `/replayed`.
    fn replayed(&mut self, player: PlayerId) -> Result<String, String> {
        self.kit.command(&mut self.host, REPLAYED, &[], player)
    }

    /// The ticks of the round the replay plays at most, by the settings of the game.
    fn replay_reach(&self) -> u64 {
        u64::from(self.kit.settings().replay_secs) * 20
    }
}

#[test]
fn the_last_blow_plays_again_on_every_client_for_its_passes_then_the_winner() {
    let mut round = Round::playing(
        &[1, 2, 3],
        Last {
            replay_secs: Some(3),
            ..Last::default()
        },
    );
    round.ticks(100);
    round.kit.player_died(&mut round.host, 3, Some(2));
    round.ticks(100);
    let blow = round.now;
    round.kit.player_died(&mut round.host, 1, Some(2));
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.ticks(1);
    // every player is sent the same window: the moment of the last blow, the one who died
    // then its killer first, no camera shot meanwhile (each client moves its own camera)
    let replay = round.replay(1);
    for player in [2, 3] {
        assert_eq!(round.replay(player).start, replay.start);
        assert_eq!(round.replay(player).end, replay.end);
    }
    assert_eq!(replay.focus, [1, 2]);
    assert!(replay.end >= blow && replay.start < blow, "{replay:?}");
    assert!(replay.end - replay.start <= round.replay_reach() + 20);
    assert!(replay.passes > 1, "it plays more than once");
    assert!(replay.speed > 0.0 && replay.speed <= 1.0);
    assert_eq!((replay.votes, replay.voters), (0, 3));
    assert_eq!(round.host.shot_of(1).0, None);
    // it plays its passes, then the camera turns about the winner
    let pass = ((replay.end - replay.start) as f32 / replay.speed).ceil() as u64;
    round.ticks(pass * u64::from(replay.passes) - 2);
    assert!(round.host.replay_of(1).0.is_some(), "still playing");
    round.ticks(2);
    assert_eq!(round.host.replay_of(1).0, None);
    let shot = round.host.shot_of(1).0.unwrap().clone();
    assert_eq!(shot.subject, CameraSubject::Players(vec![2]));
}

#[test]
fn the_replay_stops_once_every_player_saw_enough() {
    let mut round = Round::playing(
        &[1, 2, 3],
        Last {
            replay_secs: Some(3),
            ..Last::default()
        },
    );
    round.ticks(100);
    round.kit.player_died(&mut round.host, 3, Some(2));
    round.kit.player_died(&mut round.host, 1, Some(2));
    round.ticks(1);
    let ending = match round.kit.phase() {
        Phase::Ending { left } => left,
        phase => panic!("{phase:?}"),
    };
    // the votes show to everyone, the voter's own among them; one may take its vote back
    round.replayed(1).unwrap();
    round.ticks(1);
    assert_eq!((round.replay(2).votes, round.replay(2).voters), (1, 3));
    assert!(round.replay(1).voted && !round.replay(2).voted);
    round.replayed(1).unwrap();
    round.ticks(1);
    assert_eq!(round.replay(2).votes, 0);
    for player in [1, 2] {
        round.replayed(player).unwrap();
    }
    round.ticks(1);
    assert!(round.host.replay_of(1).0.is_some(), "one still watches");
    round.replayed(3).unwrap();
    round.ticks(1);
    // over at once: the winner's turn, and the end as much shorter
    assert_eq!(round.host.replay_of(1).0, None);
    let shot = round.host.shot_of(1).0.unwrap().clone();
    assert_eq!(shot.subject, CameraSubject::Players(vec![2]));
    let left = match round.kit.phase() {
        Phase::Ending { left } => left,
        phase => panic!("{phase:?}"),
    };
    assert!(
        left + 10 < ending - 5,
        "the passes skipped are not waited for"
    );
    // once over, there is nothing to vote for
    assert!(round.replayed(1).is_err());
}

#[test]
fn a_round_that_ends_long_after_its_last_death_replays_its_last_seconds_the_winners_first() {
    let mut round = Round::playing(
        &[1, 2],
        Last {
            replay_secs: Some(2),
            ..Last::default()
        },
    );
    round.ticks(200);
    // player 1 leaves: out, the round over with no death; its last seconds play, the winner
    // first
    round.leave(1);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.ticks(1);
    let replay = round.replay(2);
    assert_eq!(replay.focus, [2]);
    assert_eq!(replay.end - replay.start, round.replay_reach());
    assert!(replay.end + 2 >= round.now);
    // without a replay, none is sent
    let mut round = Round::playing(&[1, 2], Last::default());
    round.ticks(200);
    round.leave(1);
    round.ticks(1);
    assert_eq!(round.host.replay_of(2), (None, 0));
}

#[test]
fn a_replay_never_reaches_back_before_its_round() {
    let mut round = Round::playing(
        &[1, 2],
        Last {
            replay_secs: Some(30),
            ..Last::default()
        },
    );
    round.ticks(10);
    let started = round.now - 10;
    round.kit.player_died(&mut round.host, 1, Some(2));
    round.ticks(1);
    let replay = round.replay(1);
    assert!(replay.start + 1 >= started, "{replay:?} from {started}");
}

impl Round {
    /// `player` runs `/option` with `args`.
    fn option(&mut self, player: PlayerId, args: &[&str]) -> Result<String, String> {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        self.kit.command(&mut self.host, "option", &args, player)
    }

    /// `player`, an operator, runs `/seats` with `choice`.
    fn seats(&mut self, player: PlayerId, choice: &str) -> Result<String, String> {
        self.kit
            .command(&mut self.host, crate::SEATS, &[choice.to_string()], player)
    }

    /// The players of a duel gather and choose `choice` of Match, then the intro runs out.
    fn series(choice: &str, game: Last) -> Self {
        let mut round = Self::new(game);
        round.join(1);
        round.join(2);
        round.option(1, &["match", choice]).unwrap();
        round.vote(1).unwrap();
        round.vote(2).unwrap();
        round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20);
        assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
        round.ticks(INTRO);
        assert_eq!(round.kit.phase(), Phase::Playing);
        round
    }

    /// The round that runs is won by `winner`: the other one of the duel dies.
    fn won_by(&mut self, winner: PlayerId) {
        self.ticks(20);
        let loser = 3 - winner;
        self.kit.player_died(&mut self.host, loser, Some(winner));
        assert!(matches!(self.kit.phase(), Phase::Ending { .. }));
    }

    /// The wins of each side of the series `player` was last shown, and whether it is over.
    fn score_of(&self, player: PlayerId) -> (Vec<u32>, u32, bool) {
        let series = self.host.series_of(player).0.expect("a series shows");
        let wins = series.sides.iter().map(|side| side.wins).collect();
        (wins, series.round, series.over)
    }

    /// Which sides of the series `player` was last shown took it.
    fn taken_by(&self, player: PlayerId) -> Vec<bool> {
        let series = self.host.series_of(player).0.expect("a series shows");
        series.sides.iter().map(|side| side.won).collect()
    }

    fn verdict_of(&self, player: PlayerId) -> Verdict {
        self.host
            .results_of(player)
            .0
            .expect("results show")
            .verdict
    }
}

/// The short results between two rounds of a series, with the turn about the winner: 3 s, then
/// 5 s.
const BETWEEN_ROUNDS: u64 = (3 + SERIES_RESULTS_SECS as u64) * 20;

#[test]
fn the_waiting_room_shows_the_options_and_a_click_changes_one_for_everyone() {
    let mut round = Round::new(Last {
        paced: true,
        ..Last::default()
    });
    round.join(1);
    round.join(2);
    round.ticks(1);
    // Match first, every game has it; then the game's own, at its default
    assert_eq!(
        round.host.options_of(2),
        [
            ("match", "minigame.option.match.single"),
            ("pace", "last.pace.fast")
        ]
    );
    // a click gives the next choice, and everyone is told who changed what
    assert_eq!(round.option(1, &["match"]), Ok(String::new()));
    round.ticks(1);
    assert_eq!(
        round.host.options_of(2)[0],
        ("match", "minigame.option.match.bo3")
    );
    // the other lines of the waiting room (the countdown) left aside
    let told: Vec<_> = round
        .host
        .told_lang
        .iter()
        .filter(|(_, t)| t.key.starts_with("minigame.option"))
        .map(|(p, t)| (*p, t))
        .collect();
    assert_eq!(told.len(), 2);
    for (player, text) in told {
        assert!(player == 1 || player == 2);
        assert_eq!(text.key, "minigame.option.changed");
        assert_eq!(
            text.args,
            ["P1", "minigame.option.match", "minigame.option.match.bo3"]
        );
    }
    // a choice by its name, and back to the first after the last
    round.option(2, &["match", "bo5"]).unwrap();
    round.option(2, &["match"]).unwrap();
    round.option(1, &["pace"]).unwrap();
    round.ticks(1);
    assert_eq!(
        round.host.options_of(1),
        [
            ("match", "minigame.option.match.single"),
            ("pace", "last.pace.slow")
        ]
    );
    // the same choice again changes nothing, and tells no one
    let told = round.host.told_lang.len();
    round.option(1, &["pace", "slow"]).unwrap();
    assert_eq!(round.host.told_lang.len(), told);
    assert!(round.option(1, &["pace", "warp"]).is_err());
    assert!(round.option(1, &["gravity"]).is_err());
    assert!(round.option(1, &[]).is_err());
    // the game reads the choice when its round starts
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20 + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.kit.game().paces, ["slow"]);
}

#[test]
fn changing_an_option_takes_back_every_vote() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    assert_eq!(
        round.countdown(),
        Some(u64::from(READY_COUNTDOWN_SECS) * 20)
    );
    round.option(2, &["match"]).unwrap();
    assert!(round.kit.state().ready.is_empty());
    // the usual countdown again: the rules changed under the votes
    assert_eq!(round.countdown(), Some(20 * 20));
    round.ticks(1);
    let room = round.host.room_of(1).0.unwrap();
    assert!(!room.ready);
    assert!(room.players.iter().all(|player| !player.ready));
}

#[test]
fn the_options_are_locked_once_the_intro_begins() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.vote(1).unwrap();
    round.vote(2).unwrap();
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20);
    assert!(matches!(round.kit.phase(), Phase::Intro { .. }));
    assert!(round.option(1, &["match"]).is_err());
    round.ticks(INTRO);
    assert!(round.option(1, &["match"]).is_err());
    // and a spectator never changes them
    let mut round = Round::new(Last::default());
    round.join(1);
    round.join(2);
    round.ticks(20 * 20);
    round.ticks(INTRO);
    round.join(3);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert!(round.option(3, &["match"]).is_err());
    assert_eq!(round.kit.state().options[0].1, "single");
}

#[test]
fn every_round_of_a_series_plays_its_replay() {
    let game = Last {
        replay_secs: Some(3),
        ..Last::default()
    };
    let mut round = Round::series("bo3", game);
    let mut windows = Vec::new();
    for _ in 0..2 {
        round.won_by(1);
        round.ticks(1);
        let replay = round.replay(2);
        assert_eq!(round.replay(1).start, replay.start);
        windows.push((replay.start, replay.end));
        // the replay, the winners and the results, then the next round
        while matches!(round.kit.phase(), Phase::Ending { .. }) {
            round.ticks(1);
        }
        assert_eq!(round.host.replay_of(2).0, None);
        round.ticks(INTRO);
    }
    assert!(
        windows[1].0 > windows[0].1,
        "a window of its own: {windows:?}"
    );
}

#[test]
fn a_single_round_has_no_series() {
    let mut round = Round::playing(&[1, 2], Last::default());
    round.won_by(1);
    round.ticks(ENDING);
    assert_eq!(round.kit.phase(), Phase::Closed);
    assert!(round.host.series.is_empty());
}

#[test]
fn a_game_without_series_offers_no_match_and_plays_single_rounds() {
    let single = || Last {
        single: true,
        paced: true,
        ..Last::default()
    };
    let mut round = Round::new(single());
    round.join(1);
    round.join(2);
    round.ticks(1);
    assert_eq!(round.host.options_of(1), [("pace", "last.pace.fast")]);
    assert!(round.option(1, &["match", "bo3"]).is_err());
    let mut round = Round::playing(&[1, 2], single());
    round.won_by(1);
    round.ticks(ENDING);
    assert_eq!(round.kit.phase(), Phase::Closed);
    assert!(round.host.series.is_empty());
}

#[test]
fn an_option_sets_the_players_a_round_takes_and_its_bots_follow() {
    let mut round = Round::new(Last {
        sized: true,
        bots: true,
        ..Last::default()
    });
    round.join(1);
    assert_eq!(
        round.host.max_players.last(),
        Some(&4),
        "the hub is told the most"
    );
    round.option(1, &["bots", "max"]).unwrap();
    round.ticks(1);
    assert_eq!(round.host.bots.len(), 3, "a round of four");
    // a round of two: its bots make room, and the hub is told at once, still waiting
    let told = round.host.phases.len();
    round.option(1, &["size", "small"]).unwrap();
    assert!(round.host.phases.len() > told);
    assert_eq!(round.host.phases.last(), Some(&NetworkPhase::Waiting));
    assert_eq!(round.host.max_players.last(), Some(&2));
    round.ticks(1);
    assert_eq!(round.kit.settings().max_players, 2);
    assert_eq!(round.kit.state().roster.members.len(), 2);
    round.join(2);
    assert!(
        round.host.lobby.is_empty(),
        "the player takes the bot's place"
    );
    round.join(3);
    assert_eq!(round.host.lobby, vec![3], "the round of two is full");
    // a reload keeps the round of two
    let mut reloaded = MiniGame::new(Last {
        sized: true,
        ..Last::default()
    });
    reloaded.load(&round.kit.save());
    assert_eq!(reloaded.settings().max_players, 2);
    // back to four; then three players waiting do not fit in a round of two
    round.option(1, &["size", "big"]).unwrap();
    assert_eq!(round.host.max_players.last(), Some(&4));
    round.join(4);
    assert_eq!(
        round.option(1, &["size", "small"]),
        Err(sidebar::lang(
            "minigame.command.too_many",
            &["last.size.small", "2"]
        ))
    );
    assert_eq!(round.kit.settings().max_players, 4);
    round.ticks(1);
    assert_eq!(round.host.options_of(1)[1], ("size", "last.size.big"));
}

#[test]
fn a_best_of_3_won_two_nil_plays_two_rounds_and_tells_the_series() {
    let mut round = Round::series("bo3", Last::default());
    assert_eq!(round.score_of(1), (vec![0, 0], 1, false));
    let series = round.host.series_of(2).0.unwrap();
    assert_eq!(series.best_of, 3);
    let sides: Vec<_> = series
        .sides
        .iter()
        .map(|side| (side.label.as_str(), side.color, side.you))
        .collect();
    assert_eq!(sides, [("P1", COLOURS[0], false), ("P2", COLOURS[1], true)]);
    round.won_by(1);
    // short results with the score, and no Play again
    assert_eq!(
        round.kit.phase(),
        Phase::Ending {
            left: BETWEEN_ROUNDS
        }
    );
    round.ticks(1);
    assert_eq!(round.score_of(2), (vec![1, 0], 1, false));
    assert_eq!(round.verdict_of(1), Verdict::Victory);
    assert_eq!(round.verdict_of(2), Verdict::Defeat);
    assert!(round.kit.command(&mut round.host, "again", &[], 2).is_err());
    // the series is sent before the results, which show it
    let at = round
        .host
        .sent
        .iter()
        .rposition(|&s| s == "series")
        .unwrap();
    assert_eq!(round.host.sent[at + 1..].first(), Some(&"results"));
    // each round goes to the hub
    assert_eq!(round.host.reports.len(), 1);
    // then the second round begins by itself, its intro first, with the same players
    round.ticks(BETWEEN_ROUNDS - 1);
    assert_eq!(round.kit.phase(), Phase::Intro { left: INTRO });
    assert_eq!(round.host.results_of(1).0, None);
    assert_eq!(round.host.at(1), WAITING);
    assert_eq!(round.kit.state().round, 1);
    assert_eq!(round.kit.game().resets.len(), 1);
    assert!(round.host.lobby.is_empty());
    assert_eq!(round.host.last_phase(), NetworkPhase::Playing);
    round.ticks(INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.kit.game().started, 2);
    assert_eq!(round.score_of(1), (vec![1, 0], 2, false));
    assert_eq!(round.taken_by(1), [false, false]);
    round.won_by(1);
    round.ticks(1);
    // over: the full results, the series won
    assert_eq!(round.score_of(1), (vec![2, 0], 2, true));
    assert_eq!(round.taken_by(2), [true, false]);
    assert_eq!(round.kit.state().ending_ticks, ENDING);
    assert_eq!(round.verdict_of(1), Verdict::Victory);
    assert_eq!(round.verdict_of(2), Verdict::Defeat);
    assert_eq!(round.host.reports.len(), 2);
    // Play again opens a new series with the same rules
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    round.kit.command(&mut round.host, "again", &[], 2).unwrap();
    round.ticks(1);
    assert!(matches!(round.kit.phase(), Phase::Waiting { .. }));
    assert_eq!(round.host.series_of(1), (None, 5));
    assert_eq!(round.kit.state().options[0].1, "bo3");
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20 + INTRO);
    assert_eq!(round.score_of(2), (vec![0, 0], 1, false));
}

#[test]
fn a_best_of_3_won_two_one_plays_three_rounds() {
    let mut round = Round::series("bo3", Last::default());
    for (winner, score) in [(2, [0, 1]), (1, [1, 1])] {
        round.won_by(winner);
        round.ticks(1);
        assert_eq!(round.score_of(1).0, score);
        round.ticks(BETWEEN_ROUNDS - 1 + INTRO);
        assert_eq!(round.kit.phase(), Phase::Playing);
    }
    assert_eq!(round.score_of(1), (vec![1, 1], 3, false));
    round.won_by(2);
    round.ticks(1);
    assert_eq!(round.score_of(1), (vec![1, 2], 3, true));
    assert_eq!(round.verdict_of(1), Verdict::Defeat);
    assert_eq!(round.verdict_of(2), Verdict::Victory);
    assert_eq!(round.host.reports.len(), 3);
    round.ticks(ENDING);
    assert_eq!(round.kit.phase(), Phase::Closed);
}

#[test]
fn a_round_nobody_won_is_played_again() {
    let mut round = Round::series(
        "bo3",
        Last {
            draw: true,
            ..Last::default()
        },
    );
    round.won_by(1);
    round.ticks(1);
    // a draw counts for no one: the series goes on
    assert_eq!(round.score_of(1), (vec![0, 0], 1, false));
    assert_eq!(round.verdict_of(1), Verdict::Draw);
    round.ticks(BETWEEN_ROUNDS);
    assert!(matches!(round.kit.phase(), Phase::Intro { .. }));
}

#[test]
fn a_player_who_leaves_ends_the_series_and_the_other_takes_it() {
    // between two rounds: the one still there wins the series, on full results
    let mut round = Round::series("bo3", Last::default());
    round.won_by(1);
    round.ticks(20);
    round.leave(1);
    round.ticks(1);
    assert_eq!(round.score_of(2), (vec![1, 0], 1, true));
    assert_eq!(
        round.taken_by(2),
        [false, true],
        "taken by the one still there"
    );
    assert_eq!(round.verdict_of(2), Verdict::Victory);
    let Phase::Ending { left } = round.kit.phase() else {
        panic!("the results show");
    };
    assert!(left >= ENDING - 2, "{left}");
    // and Play again is open to it
    round.kit.command(&mut round.host, "again", &[], 2).unwrap();
    // during a round: the one still there wins it, and the series
    let mut round = Round::series("bo5", Last::default());
    round.won_by(2);
    round.ticks(BETWEEN_ROUNDS + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    round.leave(2);
    round.ticks(1);
    assert_eq!(round.score_of(1), (vec![1, 1], 2, true));
    assert_eq!(round.verdict_of(1), Verdict::Victory);
    assert_eq!(round.kit.state().ending_ticks, ENDING);
    // going back to the lobby is leaving too
    let mut round = Round::series("bo3", Last::default());
    round.won_by(2);
    round.kit.command(&mut round.host, "lobby", &[], 2).unwrap();
    round.ticks(1);
    assert_eq!(round.score_of(1), (vec![0, 1], 1, true));
    assert_eq!(round.verdict_of(1), Verdict::Victory);
}

#[test]
fn a_series_of_teams_keeps_each_player_in_its_team() {
    let mut round = Round::new(Last {
        teams: true,
        ..Last::default()
    });
    for player in 1..=4 {
        round.join(player);
    }
    round.option(3, &["match", "bo3"]).unwrap();
    for player in 1..=4 {
        round.vote(player).unwrap();
    }
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20 + INTRO);
    let series = round.host.series_of(2).0.unwrap();
    let labels: Vec<_> = series
        .sides
        .iter()
        .map(|s| (s.label.as_str(), s.you))
        .collect();
    assert_eq!(labels, [("Red", false), ("Blue", true)]);
    // the game says red wins: players 1 and 3
    round.kit.player_died(&mut round.host, 2, None);
    round.kit.player_died(&mut round.host, 4, None);
    round.kit.player_died(&mut round.host, 3, None);
    round.ticks(1);
    assert_eq!(round.score_of(4).0, [1, 0]);
    // 1 leaves: its team plays on with 3, who stays red
    round.leave(1);
    round.ticks(BETWEEN_ROUNDS + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.host.teams[&3].as_deref(), Some("Red"));
    assert_eq!(round.host.teams[&2].as_deref(), Some("Blue"));
    assert_eq!(round.host.teams[&4].as_deref(), Some("Blue"));
}

/// A game with bots, waiting for `players`, its option Bots set to `choice` by the first.
fn with_bots(players: &[PlayerId], choice: &str) -> Round {
    let mut round = Round::new(Last {
        bots: true,
        ..Default::default()
    });
    for &player in players {
        round.join(player);
    }
    round.option(players[0], &["bots", choice]).unwrap();
    round.ticks(1);
    round
}

#[test]
fn only_a_game_with_bots_offers_them_and_fills_the_round_by_default() {
    let mut round = Round::new(Last::default());
    round.join(1);
    round.ticks(1);
    assert!(round.host.options_of(1).iter().all(|(id, _)| *id != "bots"));
    assert!(round.option(1, &["bots", "max"]).is_err());

    let mut round = Round::new(Last {
        bots: true,
        ..Default::default()
    });
    round.join(1);
    round.ticks(1);
    assert_eq!(
        round.host.options_of(1).last(),
        Some(&("bots", "minigame.option.bots.max"))
    );
    assert_eq!(round.host.bots.len(), 3, "a round of four");
    assert!(round.countdown().is_some());

    // none asked: none come, and a lone player waits
    let mut round = with_bots(&[1], "off");
    round.ticks(100);
    assert!(round.host.bots.is_empty());
    assert_eq!(round.countdown(), None);
}

#[test]
fn a_lone_player_plays_against_a_bot_that_is_always_ready_and_never_reported() {
    let mut round = with_bots(&[1], "min");
    // enough to start: two
    assert_eq!(round.host.bots, vec![FIRST_BOT]);
    let bot = FIRST_BOT;
    assert_eq!(round.host.at(bot), WAITING);
    assert_eq!(round.host.spawns[&bot], Some(WAITING));
    let (room, _) = round.host.room_of(1);
    let room = room.unwrap();
    assert_eq!(room.players.len(), 2);
    assert!(room.players[1].ready, "a bot is always ready");
    // the usual countdown runs, and the player's vote shortens it
    assert!(round.countdown().is_some());
    round.vote(1).unwrap();
    assert_eq!(
        round.countdown(),
        Some(u64::from(READY_COUNTDOWN_SECS) * 20)
    );
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20 + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert_eq!(round.host.at(bot), ARENA, "placed as a player");
    // the game moves its bot
    round.ticks(5);
    assert!(round.kit.game().bot_ticks[&bot] >= 5);
    assert!(round.host.orders[&bot].goal.is_some());

    // the bot falls: the player wins, alone on the hub's results
    round.kit.player_died(&mut round.host, bot, Some(1));
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    let reported: Vec<&str> = round.host.reports[0]
        .iter()
        .map(|result| result.account.as_str())
        .collect();
    assert_eq!(reported, vec!["acc-1"]);
    // out of play, it stands still
    round.ticks(1);
    assert_eq!(round.host.orders[&bot].goal, None);

    // the results over, the bot goes away, never to the lobby
    round.ticks(ENDING);
    assert_eq!(round.host.bots_removed, vec![bot]);
    assert_eq!(round.host.lobby, vec![1]);
}

#[test]
fn bots_fill_a_round_and_leave_their_place_to_players() {
    let mut round = with_bots(&[1], "max");
    assert_eq!(round.host.bots.len(), 3, "a round of four");
    round.join(2);
    assert_eq!(round.host.bots_removed.len(), 1, "a bot left its place");
    assert!(round.host.lobby.is_empty(), "the player is not turned back");
    round.ticks(1);
    let (room, _) = round.host.room_of(2);
    assert_eq!(room.unwrap().players.len(), 4);
    // fewer asked: bots go; none asked, none stay
    round.seats(1, "min").unwrap();
    round.ticks(1);
    assert_eq!(round.kit.state().roster.members.len(), 2);
    round.option(1, &["bots", "max"]).unwrap();
    round.ticks(1);
    assert_eq!(round.kit.state().roster.members.len(), 4);
    // the players gone, so are the bots
    round.leave(1);
    round.leave(2);
    round.ticks(1);
    assert!(round.kit.state().roster.members.is_empty());
    assert_eq!(round.host.online, Vec::<PlayerId>::new());
}

#[test]
fn bots_get_teams_and_a_round_left_by_its_last_player_ends() {
    let mut round = Round::new(Last {
        bots: true,
        teams: true,
        ..Default::default()
    });
    round.join(1);
    round.option(1, &["bots", "max"]).unwrap();
    round.ticks(1);
    round.vote(1).unwrap();
    round.ticks(u64::from(READY_COUNTDOWN_SECS) * 20 + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    let teams: Vec<Option<String>> = round
        .host
        .bots
        .iter()
        .map(|bot| round.host.teams[bot].clone())
        .collect();
    assert_eq!(
        teams.iter().filter(|t| t.as_deref() == Some("Red")).count(),
        1
    );
    assert_eq!(
        teams
            .iter()
            .filter(|t| t.as_deref() == Some("Blue"))
            .count(),
        2
    );
    round.leave(1);
    round.ticks(1);
    assert!(matches!(
        round.kit.phase(),
        Phase::Ending { .. } | Phase::Closed
    ));
    assert_eq!(round.host.bots_removed.len(), 3);
}

#[test]
fn the_hub_is_told_at_once_the_players_a_round_takes() {
    let mut round = Round::new(Last {
        sized: true,
        ..Last::default()
    });
    round.join(1);
    assert_eq!(round.host.max_players.last(), Some(&4));
    let told = round.host.phases.len();
    // no bot leaves: the kit itself tells the hub, which then sends no one past 2
    round.option(1, &["size", "small"]).unwrap();
    assert_eq!(round.host.phases.len(), told + 1);
    assert_eq!(round.host.phases.last(), Some(&NetworkPhase::Waiting));
    assert_eq!(round.host.max_players.last(), Some(&2));
    // a choice that keeps the most tells nothing
    round.option(1, &["size", "small"]).unwrap();
    assert_eq!(round.host.phases.len(), told + 1);
}

/// The ticks a waiting room with bots waits for people after a player came.
fn people_wait(round: &Round) -> u64 {
    u64::from(round.kit.settings().people_wait_secs) * 20
}

/// Ticks until the waiting room starts its round (the intro, or the round itself): the ticks it
/// took.
fn ticks_to_start(round: &mut Round) -> u64 {
    let limit = 10 * people_wait(round) + 60 * 20;
    for count in 0..limit {
        if !matches!(round.kit.phase(), Phase::Waiting { .. }) {
            return count;
        }
        round.ticks(1);
    }
    panic!("never started: {:?}", round.kit.phase());
}

#[test]
fn a_room_full_of_bots_does_not_start_before_the_wait_after_the_player_came() {
    // the kit's bots, always ready, and the habitants, who say they are ready in their time
    for habitants in [false, true] {
        let mut round = if habitants {
            with_habitants(2)
        } else {
            Round::new(Last {
                bots: true,
                ..Default::default()
            })
        };
        round.join(1);
        let joined = round.now;
        round.ticks(1);
        let max = round.kit.settings().max_players as usize;
        assert_eq!(round.kit.state().roster.members.len(), max, "full at once");
        let started = round.now - joined + ticks_to_start(&mut round);
        assert!(
            started >= people_wait(&round),
            "habitants {habitants}: started {started} ticks after the player"
        );
    }
}

#[test]
fn a_player_who_comes_during_the_wait_takes_a_bots_place_and_is_waited_for() {
    let mut round = with_bots(&[1], "max");
    let max = round.kit.settings().max_players as usize;
    // the round nearly about to start
    round.ticks(people_wait(&round) - 2);
    assert!(matches!(round.kit.phase(), Phase::Waiting { .. }));
    round.join(2);
    assert_eq!(round.host.bots_removed.len(), 1, "a bot left its place");
    assert!(round.host.lobby.is_empty(), "the player is not turned back");
    round.ticks(1);
    assert_eq!(
        round.kit.state().roster.members.len(),
        max,
        "no bot came back"
    );
    let started = 1 + ticks_to_start(&mut round);
    assert!(
        started >= people_wait(&round),
        "started {started} ticks after the second player"
    );
}

#[test]
fn every_player_ready_starts_a_room_of_bots_before_the_wait() {
    let mut round = with_bots(&[1, 2], "max");
    assert!(!round.host.bots.is_empty());
    // one player ready of two: the bots do not make up the vote
    round.vote(1).unwrap();
    assert!(round.countdown().unwrap() > u64::from(READY_COUNTDOWN_SECS) * 20);
    round.vote(2).unwrap();
    assert_eq!(
        round.countdown(),
        Some(u64::from(READY_COUNTDOWN_SECS) * 20)
    );
    let started = ticks_to_start(&mut round);
    assert!(started < people_wait(&round), "{started}");
}

/// 2026-12-08, 21:00 in Paris: an evening, many personas in a session.
const EVENING_MS: u64 = 1_796_760_000_000;

/// A game with bots on the official network, of `min` players at least: its bots are habitants.
fn with_habitants(min: u32) -> Round {
    let mut round = Round::new(Last {
        bots: true,
        min_players: Some(min),
        ..Default::default()
    });
    round.host.habitants = true;
    round.host.unix_ms = EVENING_MS;
    round
}

/// The habitants of the round, in the order they came.
fn habitants_of(round: &Round) -> Vec<PlayerId> {
    round
        .kit
        .state()
        .habitants
        .people
        .iter()
        .map(|habitant| habitant.id)
        .collect()
}

/// Ticks the waiting room until `count` habitants are there: the ticks each came at.
fn gather(round: &mut Round, count: usize) -> Vec<u64> {
    let mut came = Vec::new();
    for _ in 0..60 * 20 {
        round.ticks(1);
        while came.len() < habitants_of(round).len() {
            came.push(round.now);
        }
        if came.len() >= count {
            break;
        }
    }
    assert_eq!(habitants_of(round).len(), count, "came at {came:?}");
    came
}

#[test]
fn habitants_fill_the_round_at_once_as_personas_of_their_own_each_once() {
    let mut round = with_habitants(4);
    round.join(1);
    let joined = round.now;
    let max = round.kit.settings().max_players as usize;
    let came = gather(&mut round, max - 1);
    // all of them the tick after the player: the round is full at once
    assert!(came.iter().all(|&at| at == joined + 1), "{came:?}");
    assert_eq!(round.kit.state().roster.members.len(), max);
    let habitants = habitants_of(&round);
    let mut names = Vec::new();
    for &bot in &habitants {
        let name = round.host.names[&bot].clone();
        assert!(!name.starts_with("Bot"), "{name}");
        let persona = rustcraft_habitants::by_name(&name).expect("a persona");
        assert!(!names.contains(&name), "{name} twice");
        names.push(name);
        let look = &round.host.looks[&bot];
        assert_eq!(look.skin, u32::from(persona.skin));
        assert_eq!(look.level, persona.level_at(EVENING_MS / 1000));
        // a level set, as a person's, and shown to the games
        let skill = round.host.styles[&bot];
        assert!((0.02..=0.8).contains(&skill), "{skill}");
        let member = round.kit.state().roster.get(bot).unwrap();
        assert!(member.bot && member.account.is_none());
        assert!(member.temper.is_some());
    }
}

#[test]
fn a_habitant_named_as_a_player_or_refused_gives_way_to_another_then_to_a_bot() {
    let mut round = with_habitants(4);
    // the server finds every first choice taken: the kit tries another persona
    let online = rustcraft_habitants::online_now(
        EVENING_MS / 1000,
        &[],
        8,
        rustcraft_habitants::POPULATION_SEED,
    );
    round.host.taken = online
        .iter()
        .map(|&id| rustcraft_habitants::by_id(id).unwrap().name.clone())
        .collect();
    round.join(1);
    gather(&mut round, 3);
    for bot in habitants_of(&round) {
        let name = &round.host.names[&bot];
        assert!(!round.host.taken.contains(name), "{name}");
    }

    // a server that takes no habitant: the kit's own bots
    let mut round = with_habitants(4);
    round.host.habitant_error = Some("no more bots".into());
    round.join(1);
    round.ticks(40 * 20);
    assert!(habitants_of(&round).is_empty());
    assert_eq!(round.host.bots.len(), 3);
}

#[test]
fn the_level_of_a_habitant_follows_the_results_between_rounds() {
    let mut round = with_habitants(2);
    round.join(1);
    round.seats(1, "min").unwrap();
    round.ticks(20);
    let bot = habitants_of(&round)[0];
    let before = round.kit.state().habitants.people[0].tuner.offset;
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    let style = round.host.styles[&bot];
    // the player falls: the habitant won, the people were too weak for it
    round.kit.player_died(&mut round.host, 1, None);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    let after = round.kit.state().habitants.people[0].tuner.offset;
    assert!(after < before, "{after} after {before}");
    // its level is not changed in the middle of a round: only when the next begins
    assert_eq!(round.host.styles[&bot], style);
}

/// The personas of the habitants of the round, in order.
fn personas_of(round: &Round) -> Vec<u32> {
    let mut personas: Vec<u32> = round
        .kit
        .state()
        .habitants
        .people
        .iter()
        .map(|habitant| habitant.persona)
        .collect();
    personas.sort_unstable();
    personas
}

#[test]
fn habitants_are_told_to_the_hub_and_never_a_persona_it_excludes() {
    let mut round = with_habitants(4);
    // another server runs the first ones online, or an account took their names
    round.host.excluded = rustcraft_habitants::online_now(
        EVENING_MS / 1000,
        &[],
        30,
        rustcraft_habitants::POPULATION_SEED,
    );
    round.join(1);
    gather(&mut round, 3);
    let personas = personas_of(&round);
    for persona in &personas {
        assert!(!round.host.excluded.contains(persona), "{persona}");
    }
    // the arrivals, all at once, told once
    assert_eq!(round.host.habitant_reports, vec![personas.clone()]);
    round.ticks(20);
    assert_eq!(round.host.habitant_reports.len(), 1);

    // the hub now gives one of them to another server: it leaves, and another comes
    let given = personas[0];
    round.host.excluded.push(given);
    round.ticks(30 * 20);
    let now = personas_of(&round);
    assert!(!now.contains(&given), "{now:?}");
    assert!(round
        .host
        .habitant_reports
        .iter()
        .any(|report| !report.contains(&given) && report.len() == 2));
    assert_eq!(round.host.habitant_reports.last(), Some(&now));
}

#[test]
fn habitants_turned_off_leave_one_by_one_and_no_bot_takes_their_place() {
    let mut round = with_habitants(4);
    round.join(1);
    gather(&mut round, 3);
    let added = round.host.bots.len();
    round.host.habitants_off = true;
    let mut left_at = Vec::new();
    for _ in 0..30 * 20 {
        let before = habitants_of(&round).len();
        round.ticks(1);
        if habitants_of(&round).len() < before {
            left_at.push(round.now);
        }
    }
    assert!(habitants_of(&round).is_empty());
    // three departures, on three ticks, within seconds
    assert_eq!(left_at.len(), 3, "{left_at:?}");
    assert!(
        left_at.windows(2).all(|pair| pair[1] > pair[0]),
        "{left_at:?}"
    );
    // no bot of the kit instead, and the hub told none runs
    assert_eq!(round.host.bots.len(), added);
    assert_eq!(round.host.habitant_reports.last(), Some(&Vec::new()));
    assert!(matches!(round.kit.phase(), Phase::Waiting { .. }));
}

#[test]
fn habitants_turned_off_in_a_round_play_it_out_then_leave() {
    let mut round = with_habitants(2);
    round.join(1);
    round.seats(1, "min").unwrap();
    round.ticks(20);
    let bot = habitants_of(&round)[0];
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    round.host.habitants_off = true;
    round.ticks(5 * 20);
    // still in the round: none leaves in the middle of one
    assert_eq!(habitants_of(&round), vec![bot]);
    round.kit.player_died(&mut round.host, 1, None);
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    round.ticks(20 * 20);
    assert!(habitants_of(&round).is_empty());
    assert!(round.host.bots_removed.contains(&bot));
    assert_eq!(round.host.habitant_reports.last(), Some(&Vec::new()));
}

/// Ticks the results until the players wait again.
fn until_waiting(round: &mut Round) {
    for _ in 0..30 * 20 {
        round.ticks(1);
        if matches!(round.kit.phase(), Phase::Waiting { .. }) {
            return;
        }
    }
    panic!("still {:?}", round.kit.phase());
}

/// Changes the habitants of the round's state, as a save and a load would.
fn with_state(round: &mut Round, change: impl FnOnce(&mut crate::KitState)) {
    let bytes = round.kit.save();
    let (mut state, game): (crate::KitState, Last) =
        rustcraft_modapi::state::from_bytes(&bytes).unwrap();
    change(&mut state);
    round
        .kit
        .load(&rustcraft_modapi::state::to_bytes(&(&state, &game)));
}

#[test]
fn habitants_say_they_are_ready_in_their_time_and_one_leaves_its_place_to_a_player() {
    let mut round = with_habitants(4);
    round.join(1);
    gather(&mut round, 3);
    let habitants = habitants_of(&round);
    // the last come is not ready yet: a person takes its time
    let (room, _) = round.host.room_of(1);
    let last = room.unwrap().players.last().unwrap().clone();
    assert!(!last.ready, "{last:?}");
    round.ticks(30 * 20);
    let ready: Vec<String> = round
        .host
        .told_lang_to(1)
        .iter()
        .filter(|text| text.key == "minigame.chat.ready")
        .map(|text| text.args[0].clone())
        .collect();
    // the full room starts in a few seconds: some may not have said it yet
    assert!(!ready.is_empty(), "they said they are ready: {ready:?}");

    // a player comes to the full room: one habitant leaves, as a player
    let mut round = with_habitants(4);
    round.join(1);
    gather(&mut round, 3);
    let before = habitants_of(&round);
    round.join(2);
    assert_eq!(round.host.bots_removed, vec![before[2]]);
    assert_eq!(habitants_of(&round), before[..2].to_vec());
    // and none comes back to it
    round.ticks(4 * 20);
    assert_eq!(habitants_of(&round).len(), 2);
    assert!(habitants.iter().all(|bot| round.host.bots.contains(bot)));
}

#[test]
fn habitants_play_again_with_the_players_or_leave_after_their_losses() {
    let mut round = with_habitants(2);
    round.join(1);
    round.seats(1, "min").unwrap();
    gather(&mut round, 1);
    let bot = habitants_of(&round)[0];
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    round.kit.player_died(&mut round.host, 1, Some(bot));
    assert!(matches!(round.kit.phase(), Phase::Ending { .. }));
    // the habitant chooses to play again in its time, and the player too
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    until_waiting(&mut round);
    assert_eq!(habitants_of(&round), vec![bot], "the same habitant stays");
    let again: Vec<String> = round
        .host
        .told_lang_to(1)
        .iter()
        .filter(|text| text.key == "minigame.chat.wants_again")
        .map(|text| text.args[0].clone())
        .collect();
    assert_eq!(again.len(), 2, "{again:?}");
    assert!(round.host.bots_removed.is_empty());

    // a habitant that lost too often leaves between two rounds, and another comes later
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    // one who leaves after a few losses, and lost them
    let quitter = rustcraft_habitants::population()
        .iter()
        .find(|persona| persona.habits().leaves_after_losses.is_some())
        .unwrap();
    with_state(&mut round, |state| {
        state.habitants.people[0].persona = quitter.id;
        state.habitants.people[0].mood.losses_in_row = 9;
    });
    round.kit.player_died(&mut round.host, bot, Some(1));
    round.kit.command(&mut round.host, "again", &[], 1).unwrap();
    until_waiting(&mut round);
    assert_eq!(round.host.bots_removed, vec![bot], "it left");
    gather(&mut round, 1);
    assert_ne!(habitants_of(&round), vec![bot]);
}

#[test]
fn habitants_do_not_play_again_among_themselves() {
    let mut round = with_habitants(2);
    round.join(1);
    round.seats(1, "min").unwrap();
    gather(&mut round, 1);
    let bot = habitants_of(&round)[0];
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    round.kit.player_died(&mut round.host, 1, Some(bot));
    // the player goes back to the lobby: the habitant does not wait alone
    round.ticks(ENDING + 20);
    assert_eq!(round.host.bots_removed, vec![bot]);
    assert!(round.host.lobby.contains(&1));
}

#[test]
fn a_habitant_feels_the_round_and_the_games_see_it() {
    let mut round = with_habitants(2);
    round.join(1);
    round.seats(1, "min").unwrap();
    gather(&mut round, 1);
    let bot = habitants_of(&round)[0];
    round.vote(1).unwrap();
    round.ticks(60 * 20);
    assert_eq!(round.kit.phase(), Phase::Playing);
    let mood = |round: &Round| round.kit.state().habitants.people[0].mood;
    let temper = |round: &Round| round.kit.state().roster.get(bot).unwrap().temper.unwrap();
    let before = mood(&round);
    // the habitant kills the player
    round.kit.player_died(&mut round.host, 1, Some(bot));
    let after = mood(&round);
    assert!(
        after.confidence > before.confidence,
        "a kill gives confidence"
    );
    assert_eq!(
        temper(&round).confidence,
        after.confidence,
        "the games see it"
    );

    // a silly death tilts more than a fair one
    let mut fair = before;
    fair.on(rustcraft_habitants::MoodEvent::Died);
    let mut silly = before;
    silly.on(rustcraft_habitants::MoodEvent::DiedStupidly);
    assert!(silly.tilt > fair.tilt);
}

#[test]
fn a_weak_tilted_bot_hesitates_and_blunders_more_than_a_good_calm_one() {
    use crate::bot_ai::{blunders, hesitation, pick_target, Temper};
    let mut host = FakeHost::default();
    for (id, x) in [(1, 0.0), (2, 3.0), (3, 4.0), (10, 0.0), (11, 0.0)] {
        host.positions.insert(id, (x, 64.0, 0.0));
    }
    let member = |id: PlayerId, temper: Temper| crate::Member {
        id,
        name: format!("P{id}"),
        account: None,
        role: Role::Participant,
        team: None,
        connected: true,
        out: None,
        survived: 0,
        dead: false,
        bot: true,
        mind: Default::default(),
        temper: Some(temper),
    };
    let weak = Temper {
        skill: 0.15,
        caution: 0.2,
        confidence: 0.2,
        tilt: 0.8,
        fatigue: 0.5,
    };
    let good = Temper {
        skill: 0.9,
        caution: 0.3,
        confidence: 0.8,
        tilt: 0.0,
        fatigue: 0.0,
    };
    let mut roster = crate::Roster {
        members: vec![member(10, weak), member(11, good)],
        ..Default::default()
    };
    let settings = Last::default().settings();
    let (mut hesitant, mut wrong, mut astray) = ([0; 2], [0; 2], [0; 2]);
    for tick in 0..2000 {
        roster.elapsed = tick;
        let ctx = Ctx {
            host: &mut host,
            roster: &mut roster,
            settings: &settings,
            phase: Phase::Playing,
            now: tick,
            options: &[],
        };
        for (index, bot) in [10, 11].into_iter().enumerate() {
            hesitant[index] += usize::from(hesitation(&ctx, bot, 1).is_some());
            wrong[index] += usize::from(blunders(&ctx, bot, 2));
            let target = pick_target(&ctx, bot, v(0.0, 64.0, 0.0), [1, 2, 3], 3).unwrap();
            astray[index] += usize::from(target.0 != 1);
        }
    }
    assert!(hesitant[0] > 2 * hesitant[1], "{hesitant:?}");
    assert!(wrong[0] > 3 * wrong[1], "{wrong:?}");
    assert!(astray[0] > astray[1] && astray[1] > 0, "{astray:?}");
}

#[test]
fn a_bot_keeps_the_foe_it_chose_until_it_looks_again_or_loses_it() {
    use crate::bot_ai::{keep_target, BotMind, Temper, PICK_TICKS};
    let mut host = FakeHost::default();
    for (id, x) in [(1, 3.0), (2, 3.5), (3, 4.0), (10, 0.0)] {
        host.positions.insert(id, (x, 64.0, 0.0));
    }
    // as weak and tilted as can be: it errs about one draw in two
    let weak = Temper {
        skill: 0.0,
        caution: 0.5,
        confidence: 0.2,
        tilt: 1.0,
        fatigue: 1.0,
    };
    let mut roster = crate::Roster {
        members: vec![crate::Member {
            id: 10,
            name: "P10".into(),
            account: None,
            role: Role::Participant,
            team: None,
            connected: true,
            out: None,
            survived: 0,
            dead: false,
            bot: true,
            mind: Default::default(),
            temper: Some(weak),
        }],
        ..Default::default()
    };
    let settings = Last::default().settings();
    let mut mind = BotMind::default();
    let mut look = |tick: u64, mind: &mut BotMind, among: &[PlayerId]| {
        roster.elapsed = tick;
        let ctx = Ctx {
            host: &mut host,
            roster: &mut roster,
            settings: &settings,
            phase: Phase::Playing,
            now: tick,
            options: &[],
        };
        let from = v(0.0, 64.0, 0.0);
        keep_target(&ctx, 10, mind, from, among.iter().copied(), 3)
    };
    let chosen: Vec<_> = (0..2000)
        .map(|tick| look(tick, &mut mind, &[1, 2, 3]))
        .collect();
    for window in chosen.chunks(PICK_TICKS as usize) {
        assert!(window.iter().all(|&foe| foe == window[0]), "{window:?}");
    }
    assert!(chosen.iter().any(|&foe| foe != Some(1)), "it still errs");

    // the one it is after gone, it chooses again at once; none left, it is after no one
    let first = look(2000, &mut mind, &[1, 2, 3]).unwrap();
    let others: Vec<PlayerId> = [1, 2, 3].into_iter().filter(|&p| p != first).collect();
    let next = look(2001, &mut mind, &others).unwrap();
    assert!(others.contains(&next), "{next} of {others:?}");
    assert_eq!(look(2002, &mut mind, &[]), None);
    assert_eq!(mind.target, None);
}

/// The lines each habitant is about to say, by id.
fn queued(round: &Round) -> Vec<(PlayerId, usize)> {
    let people = &round.kit.state().habitants.people;
    people.iter().map(|h| (h.id, h.lines.len())).collect()
}

#[test]
fn one_habitant_at_most_answers_a_line_and_never_its_own() {
    let mut round = with_habitants(4);
    round.join(1);
    gather(&mut round, 3);
    let habitants = habitants_of(&round);
    let lines = [
        "salut",
        "gg",
        "slt tout le monde",
        "comment on fait pour sprint ?",
        "ez",
    ];
    for (turn, line) in lines.iter().cycle().take(40).enumerate() {
        round.ticks(40 * 20);
        let before = queued(&round);
        round.kit.chat(&mut round.host, 1, line);
        let after = queued(&round);
        let answering = before.iter().zip(&after).filter(|(b, a)| a.1 > b.1).count();
        assert!(answering <= 1, "turn {turn}: {before:?} → {after:?}");
    }
    assert!(!round.host.said.is_empty(), "someone answered once");
    // a habitant's own line, even naming itself, is not answered by itself
    let bot = habitants[0];
    let name = round.host.names[&bot].clone();
    for _ in 0..30 {
        round.ticks(40 * 20);
        let before = queued(&round);
        round
            .kit
            .chat(&mut round.host, bot, &format!("salut {name}"));
        let after = queued(&round);
        assert_eq!(before[0], after[0]);
    }
}

#[test]
fn a_habitant_asked_twice_whether_it_is_a_bot_answers_plainly() {
    let mut round = with_habitants(4);
    round.join(1);
    gather(&mut round, 3);
    let bot = habitants_of(&round)[1];
    let name = round.host.names[&bot].clone();
    round
        .kit
        .chat(&mut round.host, 1, &format!("{name} t'es un bot ?"));
    round.ticks(30 * 20);
    let first = round.host.said.len();
    round
        .kit
        .chat(&mut round.host, 1, &format!("{name} t'es un bot ?"));
    round.ticks(30 * 20);
    let answers: Vec<&str> = round.host.said[first..]
        .iter()
        .filter(|(by, _)| *by == bot)
        .map(|(_, text)| text.as_str())
        .collect();
    assert!(!answers.is_empty(), "it answers an insistence, always");
    // the plain answer of the bank: it is an AI player of the server
    let answer = answers.join(" ");
    assert!(answer.contains("IA") || answer.contains("AI"), "{answer}");
    for (_, text) in &round.host.said {
        assert!(!rustcraft_habitants::speech::claims_human(text), "{text}");
    }
}

#[test]
fn people_can_turn_the_habitants_off_and_start_alone_at_min_players() {
    let mut round = with_habitants(2);
    let min = round.kit.settings().min_players as PlayerId;
    for player in 1..=min {
        round.join(player);
    }
    round.ticks(1);
    // offered where the bots are habitants too
    assert!(round.host.options_of(1).iter().any(|(id, _)| *id == "bots"));
    assert!(!habitants_of(&round).is_empty());
    round.option(1, &["bots", "off"]).unwrap();
    round.ticks(1);
    assert!(habitants_of(&round).is_empty());
    assert!(round
        .host
        .bots
        .iter()
        .all(|bot| round.host.bots_removed.contains(bot)));
    // told to the whole room, as any option
    for player in 1..=min {
        assert!(round
            .host
            .told_lang_to(player)
            .iter()
            .any(|text| text.key == "minigame.option.changed"));
    }
    // the people alone, at min_players: the countdown runs and the round starts without bots
    assert!(round.countdown().is_some());
    let secs = u64::from(round.kit.settings().countdown_secs);
    round.ticks(secs * 20 + INTRO);
    assert_eq!(round.kit.phase(), Phase::Playing);
    assert!(round
        .kit
        .state()
        .roster
        .members
        .iter()
        .all(|member| !member.bot));
    assert!(habitants_of(&round).is_empty());
}

#[test]
fn a_bot_keeps_its_leanings_and_two_bots_differ() {
    use crate::bot_ai::leaning;
    assert_eq!(leaning(7, 1), leaning(7, 1));
    let first: Vec<f32> = (0..40).map(|bot| leaning(bot, 1)).collect();
    // spread over 0..1, and another salt another leaning
    assert!(first.iter().all(|l| (0.0..1.0).contains(l)));
    assert!(first.iter().any(|&l| l < 0.25) && first.iter().any(|&l| l > 0.75));
    let other: Vec<f32> = (0..40).map(|bot| leaning(bot, 2)).collect();
    assert_ne!(first, other);
}
