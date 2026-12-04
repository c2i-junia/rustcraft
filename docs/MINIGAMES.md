# Writing a mini-game

A game of the official network (`floor`, `course`, `arena`, `replica`, `wall`, `firebrand`, `front`,
`pass`, `rail`, `trapline`, `descent`, `bedwars`) is a network pack: a
folder of `data/network/<game>/` whose `mod/` builds a `gameplay.wasm` (and a `worldgen.wasm` for
its map), which a server loads with `--network-pack <game>` (`docs/MODS.md`). Its gameplay is written with
the kit of the mini-games, `crates/minigame-kit/` (`rustcraft-minigame-kit`): the game says what
happens in its round, and the kit runs the rest, from the waiting room to the way back to the
lobby.

## The round

| Phase | What the kit does | Hub phase |
|---|---|---|
| Waiting | Each arrival is healed, fed, emptied, put in the idle mode (Adventure) at `waiting_spawn`, which it respawns at. Once `min_players` are there a countdown of `countdown_secs` runs (titles at 10 and from 5 to 1); it stops (title "not enough players") when a departure leaves too few, and drops to `full_countdown_secs` once `max_players` are there. A participant's `/start` says it is ready, a second one takes it back; everyone is told. Once every participant connected is ready, and they are at least one per team, and two when `min_players` is two or more (one for a game that can be played alone), the countdown drops to 3 s (`READY_COUNTDOWN_SECS`), even with fewer than `min_players`. An arrival, never ready, puts back the usual rules from the start; a departure counts the votes again. An arrival past `max_players` is sent back to the lobby. | `waiting`, told again at each arrival and departure |
| Intro | The votes are cleared. The teams are dealt in turn, in the order of arrival, and told to the server; the game is reset (`Game::reset`) and the participants are put back at `waiting_spawn`, still in the idle mode, for `intro_secs` (5 s): the intro card shows the game's name (`display_name`), its goal (`intro_goal`) and up to three rules (`intro_rules`), and the rule of the whim of the week when it plays in the game ("Whims of the week"), then over its last 3 s the countdown, 3, 2, 1. A participant who leaves now is gone; with none left, the instance waits again. `intro_secs: 0` skips it: the round starts at once. | `playing` |
| Playing | The votes are cleared. The teams are dealt in turn, in the order of arrival, and told to the server (`Host::set_team`, `players::set_team`), whose players of a team do not hurt each other; everyone is healed, fed and emptied, then `Game::on_start` places them. Each tick calls `Game::on_tick`. A death calls `Game::on_death` (by default the player is out). A player who is out, or who arrives now, is a spectator: emptied, in the idle mode, at `spectator_spawn`, which it respawns at. A participant who leaves is out. The round ends when `Game::is_over` says so (asked after each hook), or when no participant is left. | `playing` |
| Ending | `Game::results` gives the standings (a participant it leaves out is put last); they go to the hub once per round (`network::report`, accounts kept for those who left; a player without an account is left out). The results show to each player for `ending_secs` (15 s), with the podium in the chat and in the side panel, and each player is told the shards the hub credited (`report_result`). `/again` chooses to play again, a second one takes it back; `/lobby` leaves. Once every player still there chose, the results close at once. | `ending` |
| Closed | Those who chose to play again stay: the round's number grows, the instance waits again (phase Waiting, hub phase `waiting`), they are participants ready at `waiting_spawn`, and `Game::reset` is called. The others are sent back to the lobby (`network::to_lobby`), asked again every 5 s for a player the hub could not place. When no one chose, everyone goes, and whoever comes is sent back at once. | `ending`, or `waiting` when some stay |

`/lobby`, for every player, sends its author back to the lobby at any time. `/start`, for every
player, is the vote of the waiting; in another phase, or from a spectator, it answers an error.
`/again`, for every player, is the choice of the results; in another phase it answers an error.

The side panel of each player follows the phase: the players, those ready and the countdown while
waiting,
`Game::sidebar` during the round (by default the time, the players left, each team's, and
"Spectating" for a spectator), the first three and the player's place on the podium. It is cut to
15 lines of 40 characters and sent only when it changed. While waiting, each participant is also
sent its waiting room (`Host::set_waiting_room`, `client::set_waiting_room`): the game's name,
the players and whether each is ready, whether it is, and the seconds of the countdown once it
runs; the client shows it in place of the side panel, with a Ready button (`/start`, also a key,
G by default) and a Back to lobby one (`/lobby`, also a key, L by default, which works on the
results too), and the pause menu has both. It is sent only
when it changed, and taken away when the round starts.

**The options of the rules.** The waiting room also shows the options of the rules
(`Host::set_waiting_room_options`, `client::set_waiting_room_options`), each with its value now,
under the players: Match, which every game has (`minigame.option.match`: a single game, the best
of 3 or the best of 5), then the game's own (`Game::options`, `GameOption`s: an id, a label and
choices, each a key of the language files, and a default). A click on one, or
`/option <id> [choice]`, from any participant gives it its next choice (or that one): everyone is
told who changed what (`minigame.option.changed`), and the votes are taken back, the rules having
changed under them. The options are locked once the intro begins (`/option` answers an error);
a spectator cannot change them. They are kept for the next game after Play again, and a game
reads them with `ctx.option(id)` (the id of the choice), in `on_start`. In a Game Night each game
is a single one with its usual rules: the server refuses `/option` (`game_night.no_options`).

**A series.** With Match at the best of 3 or 5, the kit plays a series of games (`Series`), the
same players in each: the first side (a team, or a player without teams) to win more than half
of them takes it. Its sides are made at the intro of the first game, each player keeping its team
in the next ones. After each game its standings go to the hub as usual (the shards and the
experience of each game: the hub knows no series), and the side of every player marked as won
scores a win; a game nobody won counts for no side, and is played again, up to twice `best_of`
games, past which the most wins take the series (all tied: a draw). While the series goes on,
the results are short (the shots of the camera, then `SERIES_RESULTS_SECS`, 5 s), without Play
again (`/again` answers an error), and the next game begins by itself: the map put back
(`Game::reset`), the intro, the round, with no vote. A player who leaves, or goes back to the
lobby, ends the series at once: the sides still there take it (a game running ends as the game
says, with the player out), and the results become the last ones. The series shows to every
player from the intro of its first game to the end of its last results (`Host::set_round_series`,
`client::set_round_series`): under the bar at the top, "Best of 3 · game 2" and each side's wins
in its colour, and on the results, whose verdict, once it is over, is the series' (Victory for its
winners, Draw, Defeat), the line then naming who took it ("Best of 3 · Ann takes the series").
Each game of a series is a round of its own for the hub: the server counts a new one when the
phase goes from Ending to Playing, as it does when it goes back to Waiting.

**The ceremony.** Each connected player is also sent, only when it changed, what goes with the
phase, all three taken away after it:

| What | When | Host, SDK | What the client shows |
|---|---|---|---|
| The intro card (`RoundIntro`) | Intro, then the first second of the round (`GO_TICKS`) | `Host::set_round_intro`, `client::set_round_intro` | a card in the middle of the screen, 44 % of the window wide and 560 px at most, with the name, the goal and the rules one under the other (each after the icon of the item it names), then the countdown under it, struck like a hammer, higher each beat, and the start alone |
| The bar at the top (`RoundHud`) | Playing | `Host::set_round_hud`, `client::set_round_hud` | the clock (red when `urgent`), up to 6 scores, each in its colour (the viewer's lit, those out greyed), and the objective |
| The results (`RoundResults`) | Ending, Closed | `Host::set_round_results`, `client::set_round_results` | the verdict and the name, the standings with each one's score and stat (`Game::result_line`), the shards credited, the seconds left, Play again (`/again`, with how many chose it) and Back to lobby (`/lobby`, or the key L), the cursor free |
| The shots of the camera (`CameraShot`) | Intro (the game's, `Game::intro_shot`), then the first `winners_secs` of Ending (a turn about the winners) | `Host::set_camera_shot`, `client::set_camera_shot` | the camera away from the player's eyes, the screen in black bands with the line of the shot, the jump key to skip it; the results wait for it |

**Watching.** During the round, each connected player not in play (`Game::in_play`: by default
a participant out, or a spectator) is sent the players in play it may follow
(`Host::set_spectating`, `client::set_spectating`, each with its name and colour), again when
they change, and taken away once it plays again or the round ends. Its camera follows the first
of them, turning about it with the mouse; a left click goes to the next, a right click to the one
before, through a free camera that the movement keys fly and the player's own eyes, its body
standing still meanwhile, and a line at the bottom of its screen names whom it follows. A game
whose players wait out a part of the round says they are not in play meanwhile: The Cage and
Firebrand those out of the current round in the gallery, The Wall those out, The Maze its
finishers, Trapline a runner done with its run (the trapper plays from its catwalk), The Descent
a fallen player waiting in the cairn, Bed Wars a player waiting 4 s in the gallery to come back.

**Staging.** While the intro card shows, the camera of every connected player leaves its eyes for
the game's shot (`Game::intro_shot`): by default half a turn about the stage
(`Settings::stage`, the middle of the play area, and `stage_radius`, how far its sides are), from
a quarter past its sides and above them; The Maze flies from checkpoint to checkpoint of the
month's layout (those near the box alone, whose ground the players have), Trapline along its
corridor; none leaves the players their eyes. At the end, a winner connected is turned about for
`winners_secs` (3 s; 0 for none), its name under it, before the results show: they take the
rest of `ending_secs`, whose countdown counts the whole of it. The screen is in bands meanwhile;
the jump key skips a shot, the results at once. The body stays where it is and still moves.
A game may replay the decisive moment first (`Settings::replay_secs`, 0 by default; 3 in The
Cage, Collapse and The Wall): the kit records the last seconds of every participant in play
(`Host::record_last`), keeps them at each death, and at the end plays them again to everyone at
half speed (`Host::play_replay`, `REPLAY_SPEED`), the camera turning about them, the bodies of
the players hidden, under `minigame.shot.replay`: the last death with the one who died and its
killer first when it came at most 2 s before the end (`MOMENT_FRESH_TICKS`), else the last
seconds with the winners first (in Collapse and The Wall the last fall, which ends the round),
every one ending with the others. The turn about the winners follows it. A replay is a video of
what happened, not ghosts: each player is drawn as itself, opaque in its skin with its name, what
it held in each hand and its armour, sneaking, walking, its arm striking at each blow and each use,
flashing red at each hurt and thrown by the knock back, and the blocks around it are drawn as they
were, breaking and laid as they did (the floors of Collapse, the walls of The Wall, the bridges of
The Pass), though the game cleared them since; once it ends, everyone sees the world as it is
again. The bodies of a replay collide with nothing and nothing aims at them; the mobs and the
arrows in flight are not replayed. A game that records its players itself keeps it 0: The Maze
and Trapline (their ghosts of a best run stay ghosts), and The Pass, which replays each goal
itself (`ghosts::play_replay`). Replica keeps it 0, as its rounds are decided by the copies
scored, not by a moment of the players, and The Descent too, as its moments are fights against
mobs that a replay does not show.

`Game::hud` makes the bar: by default the clock of the round, each participant when they are 6 or
fewer (else how many are left), and with teams how many are left of each. A player's colour is
`Ctx::colour_of` (the kit's `COLOURS`, in the order of arrival, or of its team); its texts may be
keys of `data/lang/*.ron`, as the labels, stats, goal and rules (`rule(icon, key)`).

**The end of the server.** A mod cannot stop its server: once everyone is back in the lobby the
instance is empty, in phase `ending`, and the hub stops it after its idle timeout
(`hub/src/realms/monitor.rs`, 10 minutes), as a hosted world. The hub sends no one to it
meanwhile, but it holds a place of `--network-max-running` until then.

## A game

The worked example is Collapse (once Breaking Ground), `data/network/floor/`: its `common` holds
the map, the spawns and the rules of play (tested natively), its `worldgen` lays the map in a void
world, its `gameplay` is the `Game`, and `server/tests/floor_pack.rs` plays whole games of it with
a hub of the tests. The sketch below is its first core, one round of crumbling floors; the game
itself (below, "Collapse") plays three rounds, each with a hazard and a modifier.

A game where a death only ends a round is The Cage, `data/network/arena/`
(`server/tests/arena_pack.rs`): its `on_death` puts the player out of the round and brings it back
at once where it respawns (`Host::respawn`, `players::respawn`), and its `on_respawn` sends it to
the gallery with nothing in hand, to watch the end of the round. The shield's chestplate is worn
(`Host::equip`, `players::equip`); a host that cannot respawn or equip (the default methods of
`Host` return false) leaves the respawn to the click and the chestplate in the inventory.

```rust
use rustcraft_minigame_kit::{Ctx, Game, MiniGame, Settings, Standing};
use rustcraft_modapi::prelude::*;

const SPAWN: Vec3 = Vec3 { x: 0.5, y: 65.0, z: 0.5 };
const FLOOR: Vec3 = Vec3 { x: 0.5, y: 40.0, z: 0.5 };

#[derive(Serialize, Deserialize)]
struct Floor {
    shovel: ItemId,
}

impl Game for Floor {
    fn setup(reg: &mut Registry) -> Self {
        rules::set("pvp", false);
        rules::set("hunger", false);
        let _ = reg; // reg.on_blocks(), reg.command(...) when the game needs them
        Floor { shovel: item("iron_shovel") }
    }

    fn settings(&self) -> Settings {
        Settings::new("Collapse", 2, 12, SPAWN)
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        for player in ctx.alive() {
            ctx.host.teleport(player, FLOOR);
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.give_item(player, self.shovel, 1);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        for player in ctx.alive() {
            if ctx.host.position(player).is_some_and(|at| at.y < 10.0) {
                ctx.eliminate(player);
            }
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.alive().len() <= 1
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        ctx.survival_standings()
    }
}

rustcraft_modapi::gameplay!(MiniGame<Floor>);
```

`mod/Cargo.toml` adds the kit beside the SDK:

```toml
[workspace.dependencies]
rustcraft-modapi = { path = "../../../../crates/modapi" }
rustcraft-minigame-kit = { path = "../../../../crates/minigame-kit" }
serde = { version = "1", features = ["derive"] }
```

`MiniGame<G>` implements `Gameplay`: its `init` registers `on_players`, `on_network`, a tick each
tick, `/lobby` and `/start`, then calls `Game::setup`, where the game registers what else it needs
(`on_blocks`, its commands) and sets the world's rules. A game that needs a hook the kit does not
pass on writes its own `Gameplay` around a `MiniGame<G>` field and calls its methods
(`player_joined`, `tick`...) with `&mut ModHost`.

### The trait

| Item | When | Default |
|---|---|---|
| `setup(reg)` | once, in `init` | required |
| `settings()` | once, when the kit is made and after a reload | required |
| `options()` | likewise: the options of the rules chosen in the waiting room, after Match (above, "The options of the rules") | none |
| `on_start(ctx)` | the round starts: teams made, players reset at the waiting spawn | required |
| `on_tick(ctx)` | each tick of the round | nothing |
| `on_death(ctx, player, killer)` | a participant not out died | `ctx.eliminate(player)` |
| `on_respawn(ctx, player)` | a participant not out respawned | nothing |
| `on_leave(ctx, player)` | a participant left during the round (already out) | nothing |
| `is_over(ctx)` | after each hook of the round | required |
| `results(ctx)` | once, when the round is over | required |
| `sidebar(ctx, viewer)` | each tick of the round, per player | time, alive, teams |
| `hud(ctx, viewer)` | each tick of the round, per player: the bar at the top (`None`: none) | `hud::default_hud`: clock, players or teams |
| `in_play(ctx, player)` | each tick of the round, per connected player: whether a camera may follow it; a player not in play watches (below, "Watching") | `ctx.is_alive(player)` |
| `intro_shot(ctx)` | as the intro opens: the subject of its shot of the camera (`CameraSubject`; `None`: none), held for `intro_secs` (above, "Staging") | half a turn about `Settings::stage` |
| `result_line(ctx, standing)` | the results, per row: its score and stat | the time, else the score (`hud::default_result_line`); `hud::survival_line` gives the seconds survived |
| `verdict(ctx, viewer)` | the results, per player: the verdict its screen shows | `None`: Victory for a winner, Draw when nobody won, else Defeat; a team against the world (The Descent) says Defeat when the world won |
| `stats(ctx, standing)` | the results, per player: the stats the hub's trophies and challenges read (Progression), as `("walls", 12)`, sent with the results | none |
| `reset(ctx)` | before the intro of each round, and when the instance waits again after Play again: put back what a round changed (Collapse's floors, the scores) | nothing |
| `on_block_broken`, `on_block_placed` | with `reg.on_blocks()` | nothing |
| `on_ghost_saved(ctx, course, account, saved)`, `on_ghost_loaded(ctx, request, ghost)` | the hub's answer to `Host::save_ghost`, `Host::load_ghost` (below) | nothing |
| `command(ctx, name, args, player)` | a command registered in `setup` | an error |

`Settings::new(title, min, max, spawn)` (the title, the game's name, may be a key of the language
files, as `replica.name`: the client translates the titles of the side panel and of the waiting
room) gives a countdown of 20 s (5 s once full, 3 s once
everyone is ready), an intro of 5 s, results of 15 s, no teams, and waiting and watching at `spawn` in Adventure; its fields change the rest
(`teams: vec!["Red".into(), "Blue".into()]`, `spectator_spawn`, `idle_mode`, `intro_secs`,
`ending_secs`, `stage` and `stage_radius`, the place the intro's shot turns about, `winners_secs`,
`replay_secs`). `display_name` (by default the title), `intro_goal` and `intro_rules` are the
card's, keys of `data/lang/*.ron` or plain text; each pack sets its own in English and French.

### The context

`Ctx` holds the server, `ctx.host` (the trait `Host`: teleport, health, hunger, inventory, game
mode, spawn, items, armour worn (`equip`), respawn of a dead player (`respawn`), chat, titles,
action bar...), and the roster: `alive()`, `is_alive(p)`,
`participants()`, `spectators()`, `connected()`, `team_of(p)`, `team(t)`, `name(p)`,
`member(p)` (account, role, team, when it was out), `elapsed_ticks()`, `elapsed_ms()` (for a
`time_ms`), `phase()`, `settings()`, and `option(id)`, the choice of an option of the rules. `eliminate(p)` puts a participant out: a spectator at once,
or when it respawns if it is dead. `tell_all` and `title_all` reach every connected player.

`Host` has the second batch of the mod API too (`docs/MODS.md`), each a method that does nothing
(or returns false or 0) on a host that does not have it: `launch`, `add_effect`,
`clear_effects`, `set_cooldown`, `set_build_zones`, `teleport_facing`, `set_slot`,
`select_slot`, `look`, `play_sound_for`, `fill`, `copy`, and the texts of the language files
`tell_lang`, `show_title_lang`, `action_bar_lang`. A game that hands out items of its own
registers them in its `Gameplay::init` (`reg.on_use_item`) and gets their clicks in `use_item`:
the kit does not pass them to `Game`.

**Ghosts.** The ghosts of the races (`docs/MODS.md`, "Ghosts") are `Host` methods too, that do
nothing on a host without them: `record_start(p)`, `record_last(p, ticks)` (its last ticks
alone), `record_stop(p)` (the ghost of the run), `play_ghost(viewers, ghost, start_tick, colour)`
(`ctx.colour_of(owner)` tints it as its owner's place), `play_ghost_at_speed(.., speed)`,
`play_replay(.., speed)` (the player drawn as itself, for a replay; by default as a ghost),
`ghost_ticks(ghost)`, `stop_ghost(playback)`, `forget_ghost(ghost)`, `ghost_time_near(ghost, at)`,
and on the hub `save_ghost(ghost, course, account, time_ms)` and `load_ghost(course, account)`
(`None` for the course's record), answered in `on_ghost_saved` and `on_ghost_loaded`.
`ghost::gap(player_ms, ghost_ms)` words a gap to the tenth, "+1.2 s" behind, "-0.4 s" ahead;
`gap_markup` colours it for the side panel or the action bar (red, green, white level), and
`gap_at(host, ghost, at, player_ms)` is the gap of a player at `at` to the ghost's time there.

**A boss in an arena.** `boss` (`crates/minigame-kit/src/boss.rs`) puts a fight against a boss
on the saved maps and the boss bar of the mod API (`docs/MODS.md`, "Saved maps"), through the
`Host` methods `place_map`, `reset_map`, `map_mark`, `map_bounds`, `map_pending`,
`set_boss_bar`, `spawn_mob`, `remove_mob` and `mob_health`, which do nothing (or fail, or
return `None`) on a host without them. Both are kept in the game's state:

- `Arena::new(map, at, turns)` is the map `maps/<map>.ron` of the pack with its lowest corner at
  `at`, turned by `turns` quarter turns. `lay(host)` places it the first time and puts it back
  as it was saved after, writing only the cells that changed (it may be called in `setup` with
  `&mut ModHost`, the players then waiting in it, and in `reset` before each round);
  `is_laid(host)` is whether every chunk of its box has it; `mark(host, name)` the feet of a
  player or a mob in a marked cell, turned with it; `bounds` and `contains(host, at)` its box.
- `BossFight::spawn(host, kind, at, title, colour)` makes the boss appear and follows it
  (`follow(mob, title, colour)` follows a mob already there, `summon(host, at, title, colour)`
  summons the Ember Mother, `mobs::summon_boss`); `title` is a `LangText`, `colour`
  a `BarColour` (`Braise`, `Givre` or `Neutral`), and the music of the bosses plays while its bar
  shows unless `with_music(false)`. `update(host, viewers)`, each tick, shows the bar to
  `viewers` (all the players, or one), its gauge the boss's health, takes it from those no longer
  among them, and returns `BossState::Alive { health, max }` or, once the boss is dead or gone,
  `BossState::Beaten`, the bar taken from everyone. `hide(host)` takes the bar away, and
  `end(host)` removes the boss too, for a round that ends without it beaten.

```rust
fn setup(_: &mut Registry) -> Self {
    let mut arena = Arena::new("arena", BlockPos { x: -6, y: 63, z: -6 }, 0);
    arena.lay(&mut ModHost).ok();
    Fight { arena, fight: None, beaten: false }
}

fn on_start(&mut self, ctx: &mut Ctx) {
    let lair = self.arena.mark(ctx.host, "boss").unwrap();
    let title = LangText { key: "mob.Stumpling".into(), args: vec![] };
    self.fight = BossFight::spawn(ctx.host, mob("stumpling"), lair, title, BarColour::Braise);
}

fn on_tick(&mut self, ctx: &mut Ctx) {
    if let (false, Some(fight)) = (self.beaten, &mut self.fight) {
        self.beaten = fight.update(ctx.host, &ctx.participants()) == BossState::Beaten;
    }
}

fn reset(&mut self, ctx: &mut Ctx) {
    self.arena.lay(ctx.host).ok();
    if let Some(mut fight) = self.fight.take() { fight.end(ctx.host); }
}
```

The pack of the tests `server/tests/fixtures/packs/bossroom/` is this game whole, in a room
saved with `/savemap` (`server/tests/bossroom_pack.rs`).

Two rankings are ready: `survival_standings()` (those not out share the first place and win,
then the last out first; the score is the seconds survived) and `team_standings(&scores)` (the
players of the best team share the first place; each takes its team's score). A game with its
own ranking returns its `Standing { player, placement, won, score, time_ms }` list.

The texts the kit shows as titles are keys of `data/lang/*.ron` (`minigame.*`); its chat lines
and its side panel are in English, as the server's other messages.

## The Maze

The Maze (`data/network/course/`, Le Dédale in French, 1 to 16 players; the pack keeps its id
`course`) is the second example, a race rather than a survival: the game ranks its players
itself, and nobody is out but at the gates of a race of three or more.

| Item | What it is |
|---|---|
| `common::Course::new(layout)` | the course of one of `LAYOUTS` (12) layouts: a gold start (5 by 5, x 10, y 64), three light blue checkpoints (3 by 3) every 40 blocks, each a block higher, and a gold finish (5 by 5, y 68). Each of the four sections has two lines from one checkpoint to the next: the **normal** one, platforms of 3 (and some single blocks later) of the section's colour (green, yellow, orange, red), short gaps, winding 4 to 13 blocks aside in waves; and the **expert** one, single purple blocks (`purple_concrete`), the longest gaps, straight ahead. A seed of the layout draws them, again until each line leads to its checkpoint |
| `Maze`, `STRIP`, `WAITING_SPAWN` | the glass box at the spawn of the void world, and the twelve layouts side by side, 40 blocks apart along z (layout `n` around `z = 40 n`, January's beside the box); the worldgen lays them all, a region each, so that only the chunks a player comes near are made. Everyone waits in the box whatever the layout, and those out or come late watch from it: a client enters the game once the chunks around where it spawned came, so a box hundreds of blocks away would hold it on its loading card; the start of the round takes the players to the month's layout |
| `layout_at(unix_secs)` | the layout of the month: January's is 0. The gameplay picks it by the server's clock when the server starts: the worldgen has no clock |
| `jump_reach`, `can_jump` | the physics of a sprinting jump (`shared::players::constants`): its native tests check every jump of both lines of every layout against it, with room to spare, and that the expert line is the harder (longer gaps, single blocks) and the faster |
| `line_ms`, `Medals`, `Medal` | the time of a sprint along a line (each hop the distance between the centres at a sprint, or its time in the air if longer), and the medals of a layout from it: ember (the maker's time) 1.15 times the expert lines', gold 1.45 times, silver 1.4 times the normal lines', bronze twice, each rounded up to half a second |
| `gate_places(players)` | the gates of a race of three or more, the three checkpoints: once that many passed one, those still behind are out; one at least is out at the first, and the last leaves two for the end (3 players: 2, 2, 2; 16: 11, 6, 2) |
| `checkpoint_at(feet)`, `Platform::zone_holds` | the zone of a checkpoint: over its blocks (and the body over their edge), up to 3 blocks high |
| `fall_y(checkpoint)`, `fallen` | 4 blocks under the lowest platform of either line from the last checkpoint to the next: the player goes back to `respawn(checkpoint)` |
| `ranking`, `sidebar`, `action_bar` | the live ranking (the farthest checkpoint, then the soonest reached; a finisher by its time), the side panel (the time left, the medals' times, the next gate's places left, the players) and the clock over the hotbar, with the medal at the finish |

The rules are off (no fight, hunger, mob, drops, fall damage), everyone plays in adventure, and a
death eliminates no one (`on_death` does nothing: the player respawns at its last checkpoint, its
spawn). A finisher stays free on the finish, its medal in a title (`course.medal.*`), the chat
and its result line (`course.results.*`, "time, gold medal"). A gate that shuts puts out those
behind it (`Ctx::eliminate`): they watch from the box at the spawn. The round ends when every player not out
finished, or after `TIME_LIMIT_SECS` (5 minutes). Its standings give each finisher its time
(`time_ms`), `won` to the best time, and `score` the checkpoints reached; a player who did not
finish has no `time_ms`. The hub's catalogue (`hub/network.example.toml`) rewards them:
`participation` 2, `finish` 5 (a `time_ms` given), `best_time` 10 (the shortest `time_ms` of the
round). `server/tests/course_pack.rs` plays a round on the month's layout, read from the start
the round gives the players: a player teleported from checkpoint to checkpoint, its falls, the time limit, its
ghost, the results sent once and the way back to the lobby; and a race of three whose last is
shut out at the first gate.

Each run is a ghost. The round records every participant from its start; a finisher's run is kept
when it is the player's best (the one before let go) and sent to the hub, under the course of its
layout (`maze1-00` to `maze1-11`: a run of one layout is no ghost on another), and a run not
finished is let go at the end. At the start, a player with no best yet asks the hub for its own,
for the next start. At each start, every participant races the fastest best of another
participant (two players race each other's ghost), else its own, played to it alone from the
round's first tick and tinted with its owner's colour, and reads at each checkpoint (and the
finish) its gap to it in the chat line ("Checkpoint 2/3 at 0:41.2 (+1.2 s)").

## Replica

Replica (`data/network/replica/`, 1 to 8 players) is a game of building, scored by the game
itself, so that two players make a duel: five rounds, each with a model of coloured wool to copy.

| Item of `common` | What it is |
|---|---|
| `Plot`, `cell`, `region()` | a row of plots over the void south of the waiting box, the first two either side of `x = 0`: a floor of 9 by 9 with a grey pad of 5 by 5 to build on, sunk a block so that a jump reaches the top layer, and north of it, over a gap, the pad its model stands on |
| `MODELS`, `ROUND_MODELS`, `pick` | twenty models of up to 5 by 5 by 4 blocks, from the Flower (7) to the Castle (39), each named in the language files (`Model::key`, `replica.model.<name>`); each round draws one of its four, harder at each round, from the world's seed and the tick of the start, and no two rounds share one. Their native tests check that each fits, shows every block and can be built from the pad up |
| `compare`, `Tally`, `points` | the copy against its model, cell by cell over 5 layers: the accuracy is its correct blocks over the blocks of the model and those it has too many; a perfect copy earns 2 points a second left |
| `sidebar`, `action_bar`, `feedback` | the round and its model, the time, each player's accuracy and score; the clock over the hotbar, or what the last block did (`+1 correct`, `Wrong colour`...) |

A round shows the model for 5 s (adventure, title `replica.look` over the model's name), then
gives each player, in survival, the wool of the model and one more of each colour, for 15 s and
1.5 s a block (`replica.build`). A perfect copy ends its player's round at once (`replica.perfect`),
and leaves the others `HURRY_SECS` (15 s) at most (`replica.hurry`); the round ends when time is up
or every copy is perfect, is scored for 5 s, and the plots are cleared for the next. The best total
after the fifth wins (`won`, `score` the total); alone, a game is practice and wins nothing. Nobody
is out: a fall or a death takes back to the plot.

Nobody is ever stuck (`Replica::unstick`, at every tick): a player whose feet are on or in a model
(`common::pad_under`, `Pad::Model`), on a copy that is not its own, or on its own once its round
is over (its copy perfect, or the scores showing), is taken back onto its plot at once; and a
player walled in, whatever walls it (`common::walled_in`: walking and jumping onto steps of a
block, it reaches no edge to drop from and nothing 5 blocks away; pillaring up is not counted),
for `WALLED_SECS` (2 s), looked at every half second, is too. Each hears `replica.unstuck` over
its hotbar. A hollow model such as the Castle's courtyard, or the Well's middle under its roof,
can then never hold anyone, and neither can a copy built around its builder.

The kit protects no block: the game takes away a block put anywhere but on its player's pad, while
it builds, and gives it back; puts back a block broken elsewhere (the map, the models, the others'
copies); and, the rule `item_drops` off, gives back the wool broken on the pad.

Its ceremony: the card's goal and rules (`replica.intro.*`: the wool to copy, the bonus of a
perfect copy, the five models), a bar of the time left to look or to build (red from 10 s) and of
each player's total, the best first (`replica.hud.objective`), and its points in the results
(`replica.results.points`). `Game::reset` clears the copies and the models of every plot
(`world::fill`), so that a game played again starts on empty pads.
`server/tests/replica_pack.rs` plays a game of two: a perfect copy, half a copy, a block on the
other's pad and a broken model, the hurry, the scores, the next round and the results; a game
alone, started by `/start`; a game alone played again, on its plots cleared; and a player fallen
into a hollow model, onto another's copy and into a ring of wool, each time taken back onto her
plot, while her own pad and her plot keep her.

## The Wall

The Wall (`data/network/wall/`, 1 to 8 players) is a game of dodging: walls of blocks with holes
sweep a platform over the void, one wave after another, faster and faster, and a player a wall
catches is pushed ahead of it, off the end.

| Item of `common` | What it is |
|---|---|
| `platform`, `half_width`, `start`, `cell`, `region()` | the platform (`FLOOR_Y` 64, 15 long on z), 9 wide for two, 13 for three or four, 17 for more (the worldgen lays the widest, the game narrows it at the start), the players' places across its middle, and the glass gallery east of it where they wait and those out watch |
| `Pattern`, `Wall` | a wall is a slice of blocks 4 high across the platform (Braise `orange_concrete`, Givre `light_blue_concrete`), coming from off one end: doorways (`Doors`), a low gap over a trench the game digs along the platform (`Trench`), a high gap over a yellow step it lays (`Step`), small holes one block wide, a sliding door (`Moving`) and the Portcullis, whose door closes to the half under a Givre lintel past `PORTCULLIS_Z` |
| `wave`, `trap`, `level`, `step_ticks` | wave by wave: wide doors first, then narrow ones, then every kind, from either end; a named trap every fourth wave from the fifth (the Portcullis, the Double Blade: two walls `BLADE_GAP` apart, the Bellows: two walls from both ends), about every 30 to 60 s. A step every 6 ticks (3.3 blocks a second), one fewer every four levels down to 3; each round starts two levels harder |
| `contact`, `MARGIN` | what the walls do to a player's box (`PLAYER_HALF_WIDTH`, `PLAYER_HEIGHT`, as the server's): one that meets it pushes it ahead (`Push`), one that meets only its edge by up to `MARGIN` slides it into the hole (`Slide`), and a push into another wall crushes it (`Crushed`) |
| `Mode`, `Score`, `placements`, `decided`, `sidebar` | alone one endless round, scored by the walls passed (practice: no win); two, three rounds (two won take the game), ranked by the rounds won then the time survived; more, three rounds ranked by the time survived (`ROUND_CAP_SECS`, 120 s, ends a round nobody fell from) |

The engine cannot push a player: at each step the walls move a block, and the game teleports each
player whose box the new slice meets (`players::teleport`). The walls are laid by difference (the
blocks they leave turn to air, the new ones are set), the lane of a wave (trench, step) is laid
along the whole platform when it comes and taken away once it is gone, and a player it would bury
is lifted onto it. A player whose feet go under `FALL_Y` is out of the round, to the gallery
(`wall.out`, `wall.crushed`); before the walls come a fall only puts back at the place. Each wave
warns in the action bar (`wall.incoming`, `wall.low`, `wall.high`, `wall.small`, `wall.moving`,
`wall.trap.*`), each round counts down (`wall.round`, `wall.endless`) and ends with a title
(`wall.round_won`, `wall.round_lost`, `wall.round_draw`). Its 9 native tests check, among others,
that every wall of the first 40 waves of each round, for every count of players and 40 seeds, lets
a player's box through at every step of its way. Its ceremony: the card's goal and rules
(`wall.intro.*`: the hole, the step and the trench, the fall), a bar of the time on the platform
this round and of each player's score in its mode (the walls passed, the rounds won of two, the
time survived; `wall.hud.solo`, `duel`, `melee`), and in the results the walls passed, the rounds
won (`wall.results.walls`, `rounds`) or the time survived. Its own countdown of each round
(`READY_SECS`) follows the kit's intro. `Game::reset` takes the walls and the lane away and lays
the platform again at its widest, as the worldgen did. Before the turn about the winner, the
push off the platform that ended the last round plays again (`replay_secs` 3), the walls drawn
as they swept it. `server/tests/wall_pack.rs` plays a duel
(one in the doorway goes through, the other is pushed off and loses the round, two rounds and the
results), a game alone, and a game alone played again on the platform laid again.

## Collapse

Collapse (`data/network/floor/`, the pack id `floor` it had as Breaking Ground, 2 to 12 players)
is a game of standing: three floors of snow over the void, the snow under a player's feet
crumbles a second after it steps on it, and the last one up wins the round. Three rounds, each
with one of three hazards and a modifier.

| Item of `common` | What it is |
|---|---|
| `FLOORS`, `radius_for`, `start_positions`, `cell`, `region()` | three disks of snow at y 50, 38 and 26 in a glass box (the worldgen lays them 29 wide; the game lays each round's, 17 wide for two, 23 for three to five, 29 for more), the players spread on a ring of the top floor |
| `Mode`, `collapse_ticks` | two players, a duel of rounds of 90 s at most; more, a free-for-all of rounds of 120 s at most. Either way the top floor falls whole a third of the way in and the second two thirds in, red `COLLAPSE_WARN_SECS` (5 s) before |
| `Hazard`, `hazards` | a hazard a round, the three in a random order (or the same one in all three, by the option Hazards of the waiting room, `floor.option.hazards`: one of each, red floor, walls or embers only): `Colours` (3 by 3 patches near a player turn yellow, orange, red and fall), `Walls` (walls of Braise orange or Givre cyan, 3 high, sweep a floor with a gap of 3 to find: the game pushes ahead whom they meet, `Sweep::push`) and `Embers` (magma falls onto a red mark near a player, burns 6 health and blows it away, and digs a hole), faster at 30 and 60 s |
| `Modifier`, `modifier`, `rocket` | a modifier a round, never twice in a row: low gravity (jump boost 2) or rocket shovels (a golden shovel whose right click launches up and toward the block aimed at, `players::launch`, recharging 3 s). A fog was planned; the engine has no effect that blinds, so there is none |
| `Score`, `placements`, `won`, `sidebar` | a point a second up and `WIN_BONUS` (30) to the last one up; ranked by the points then the time up. The side panel: the round and its time left, the hazard and the modifier in colour, who stands and each player's points and floor |

A round puts every player at its place in adventure, titles the round with its modifier
(`floor.round`, `floor.modifier.*`) and tells its hazard in the action bar (`floor.hazard.*`); 3 s
later the go gives the shovel in survival, and the hazard starts once the snow does, 5 s after.
A player who falls below the last floor is out, to the box (`floor.fell`, or `floor.burnt` for a
death), with the time it held. The round ends at one up or none (a draw) or at its time, with a title (`floor.round_won`, `floor.round_lost`,
`floor.round_draw`) and its points (`floor.points`); the floors are cleared and laid again for the
next one, 5 s later (`Floor::lay_floors`, the one place a round is reset; `reset`, on Play
again, lays them whole as the worldgen did). Before the turn about the winner, the last fall
plays again (`replay_secs` 3), over the floors as they were before the game cleared them. The
intro card gives the goal and three rules
(`floor.intro.*`), the bar at the top the time left of the round (red over its last 10 s) and
each player's points so far, and the results each player's points (`floor.results.points`). A
player left alone, the others gone, wins the game at once. The kit does not pass
`use_item` on: the gameplay is a `Collapse` around the `MiniGame<Floor>`, which takes the rocket
shovel's clicks and forwards every other hook. Its 12 native tests check the map, the duel's
floors, the walls' gaps and pushes, the embers' falls, the modifiers and the scoring;
`server/tests/floor_pack.rs` plays a game of three (falls and a death, three rounds, the
results and the way back to the lobby), the vote of two that skips the countdown, and a duel of
three rounds: the modifier of each, the top floor's collapse, the points of the time up and the
replay of the last fall over the floor as it was; a game played again on the floors laid again;
and a best of 3 with the walls in every round, its second game begun by itself, each game
reported.

## Firebrand

Firebrand (`data/network/firebrand/`, 2 to 4 players) is a duel of bows on a field split by a
line of void nobody can cross: a bow each and no arrow, two arrows on a pad at the centre, and one
hit is out.

| Item of `common` | What it is |
|---|---|
| `Mode`, `field`, `cell`, `region()` | two players, Braise (orange) against Givre (cyan) on the two halves of a disk; four, the same two sides of two; three, every archer for themselves on three sectors. The lines between them are bands of void 3 wide (`BAND` either side), and the gold pad (`PAD_LOADED_BLOCK`) at the centre is everyone's. The worldgen lays the field of two at its widest and a glass gallery south of it, where the players wait and those out watch |
| `keep_in_side`, `LINE_KEEP` | the game keeps a player on its side: feet past the line are put back on it (`firebrand.line`), so that two sides stay farther apart than a blow reaches (`PLAYER_HALF_WIDTH`, the server's reach) and only arrows hit |
| `start`, `start_radius` | each player on its side's bisector, facing the centre, 3 apart for teams; the field 21 wide for two, 23 for three, 25 for four |
| `radius_at`, `closing`, `in_ring` | after `GRACE_SECS` (15 s), the border closes in a ring every `SHRINK_EVERY_SECS` (8 s) down to `MIN_RADIUS` (5), the ring red `WARN_SECS` (3 s) before (`firebrand.border`) |
| `missing_arrows`, `round_winner`, `decided`, `placements`, `sidebar` | the two arrows in play (on the pad, held, or flying and stuck); a round won by the last side standing; the game won by the first side to `WINS_NEEDED` (3), or the most after `MAX_ROUNDS` (5); the side panel with the score of Braise and Givre, the round, the arrows on the pad and held, the border and its warning |

A round lays the field, puts each player at its start in adventure with a bow and 1 health
(`natural_regen` off, so any arrow kills), titles it (`firebrand.round`, `firebrand.you_braise`,
`firebrand.you_givre`, `firebrand.you_free`), and 3 s later loads the pad (`firebrand.arrows`). A
player with no arrow who steps on the loaded pad takes one; an arrow that misses sticks where it
lands and is picked up again by walking over it (the engine's arrows), and one lost for
`REDROP_SECS` (4 s, in the void or past the border) comes back to the pad
(`firebrand.arrow_back`). A hit is out (`firebrand.shot`, with the shooter's name; the shooter
hears `bow/hit_player` and reads `firebrand.hit`), as is a fall (`firebrand.fell`); the last side
standing wins the round (`firebrand.round_won`, `firebrand.round_lost`), and nobody hit after
`ROUND_CAP_SECS` (120 s) is a draw (`firebrand.round_draw`). The field goes to air between rounds
so that every arrow falls, and is laid again 5 s later (`Firebrand::lay_field`, the one place a
round is reset; `reset`, on Play again, lays the field of two whole as the worldgen did). The
intro card gives the goal and three rules (`firebrand.intro.*`), the bar at the top the time
of the round (red while the border closes in) and the rounds won of Braise and Givre (of each
archer for themselves at three), and the results the rounds won (`firebrand.results.rounds`).
Its 8 native tests check the map, the line's sides, the reach across it, the starts, the border
and the scoring; `server/tests/firebrand_pack.rs` plays a duel (the line, the pad, a shot that
ends the round and the score that advances, three rounds and the results), a round where the
border closes and a lost arrow comes back, and a game played again on the field laid again.

## The Front

The Front (`data/network/front/`, 2 to 8 players) is a game of ground: Braise against Givre on a
square over the void, each side starting with its half, and the side that holds more ground when
the time is up wins. Its balls paint; a hit only knocks back, so that a player can lose every
fight and still win the map.

| Item of `common` | What it is |
|---|---|
| `half_for`, `arena`, `pillar`, `cell`, `region()` | the ground at `FLOOR_Y` (64), `-half..half` on both axes: 24 across for two, 30 for three or four, 36 for more, its west half Braise (`orange_concrete`) and its east half Givre (`light_blue_concrete`), six pillars of basalt 2 by 2 to hide behind (one a quarter, two on the line between the sides), glass walls 3 high around it, and the glass gallery south of it where the players wait and the spectators watch. The map mirrors itself across the line. The worldgen lays the map of two; the game lays its players' at each round (`Fronts::lay_map`, with `world::fill`) |
| `Ground`, `Tile`, `splash`, `SPLASH` | each cell's side, and whether it counts double; a ball paints the cells of the other side within `SPLASH` (2.5) of where it lands, pillars left out; `percents` is each side's share of the ground, a cell taken in the last `DOUBLE_SECS` (30 s) counting for two (`yellow_concrete` for Braise, `white_concrete` for Givre) |
| `Ball`, `Body`, `Flight` | a ball leaves the eyes the way the player looks (`players::look`) at `BALL_SPEED` (1.1 blocks a tick) and falls by `GRAVITY` (0.04): about 10 blocks thrown level, 28 thrown 30 degrees up. Each tick it moves by steps of a quarter of a block: it hits the first player of the other side whose box it touches, or lands on the first cell of the map (the ground, a pillar, a wall); over the walls it is lost |
| `start`, `throw_ticks`, `in_peril`, `double`, `round_winner`, `decided`, `placements`, `sidebar` | the starts near each side's wall, facing the other; a throw every `THROW_TICKS` (8), faster in proportion for a side outnumbered; the side `PERIL_GAP` (10) points behind; the last 30 s; the round to the side with more ground (none at a tie); two players play the best of three rounds (`DUEL_WINS` 2), more one round; the side panel with the round, the shares, the time left, each player's cells painted and hits |

The mod is a `Front` around the `MiniGame<Fronts>`, which takes the right clicks of the balls
(`mother_ember` for Braise, `snowball` for Givre, `reg.on_use_item`) and forwards every other
hook. The kit deals the teams Braise and Givre in turn. A round lays the map whole and puts each
player at its start in adventure, its ball in hand; the first runs at once, after the kit's intro,
the next after a countdown of 3 s (`front.round`, `front.you_braise`, `front.you_givre`). A throw
recharges the ball (`players::set_cooldown`); in flight the ball shows as a block of `magma` or
`ice` in the cells it passes, away from the players, and lands with a sound of its side. A ball
that hits a player of the other side launches it along its way and up (`players::launch`,
`front.hit`, `front.hit_by`) and paints under its feet. Nothing hurts (no fight, hunger nor fall
damage); a fall off the map puts back at the start (`front.fell`). The ground under each player
gives it `Swiftness` on its colour and `Slowness` on the other's, given again each second while
it stays. A side that falls `PERIL_GAP` behind gets a title (`front.peril`, `front.peril.behind`
with the gap) and the other side's players read `front.peril.ahead`, once until the gap closes
under `PERIL_CLEAR_GAP` (5); the last 30 s open with a title to everyone (`front.double`). At 3
minutes the round goes to the side with more ground (`front.round_won`, `front.round_lost`,
`front.round_draw`, with the shares), and the next starts 5 s later. Its ceremony: the card's goal
and rules (`front.intro.*`: the throw, the ground's speed, the double), a bar of the time left (red
in the last 30 s) and of each side's share of the ground (`front.hud.duel`, `front.hud.teams`,
`front.hud.double`), and in the results the rounds won of a duel (`front.results.rounds`), or the
share of the ground of a team (`front.results.ground`). `Game::reset` lays the map of two whole,
as the worldgen did. Its 8 native tests check the map and its symmetry, the ground's count and
its double, the splashes, the flight of a ball (its reach, the pillars, the walls, the players of
each side), the starts and the scoring; `server/tests/front_pack.rs` plays a duel (a ball that
paints 21 cells, the speed and the slowness, a knock back, a fall, two rounds won on the ground,
the double, the results and the way back to the lobby) and a round of two teams of two on the
map of four, then played again on the map of two laid again.

## The Pass

The Pass (`data/network/pass/`, La Passe in French, 2 to 8 players) is the duel of the bridges:
Braise and Givre each hold a base across a corridor of void, with its goal at its back, and a side
scores by building to the other base and dropping into its goal.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `toward`, `u_of`, `x_of` | two bases of 11 by 9 (`BASE_NEAR` 12 to `BASE_FAR` 22 from the middle, 4 layers deep, the floor `orange_concrete` for Braise west, `light_blue_concrete` for Givre east, `polished_basalt` under it), their goal a hole of 3 by 3 at the back (`in_goal`) through every layer down to the void, ringed with `gold_block`; the gold keystone at the middle of the corridor; over each base the glass pen its players wait in; south of the corridor the glass gallery where the players wait and the spectators watch, near the origin. The map mirrors itself across `x = 0.5`: a base is laid in `u`, the distance from the keystone toward it. The worldgen lays all of it; the game never changes it but the corridor |
| `corridor`, `build_zones`, `can_build` | the corridor, `-11..=11` on x, 11 wide, 4 under the floor and 24 over it (`CORRIDOR_UP`: the towers go high, under the floors of the pens and of the gallery, raised over its top, so that no tower reaches over their walls nor a fall from one into them), where the players build: `players::set_build_zones` with six boxes, the keystone's cell left out. The bases, their goals and the pens take no block |
| `start`, `pen` | the starts of a point at the front of a base (four places 2 apart, facing the corridor), and the places over them in the pen |
| `check` | what the feet of a player mean: a block down into a goal's hole (which only its opening leads to, the shaft walled by the base) scores for its side when it is the other side's goal (`Scored`), and nothing when it is its own (`OwnGoal`); under `FALL_Y` it fell (`Fell`) |
| `decided`, `placements`, `won`, `replay_from`, `sidebar` | the first side to `GOALS_TO_WIN` (5) wins, or the side with more after `TIME_LIMIT_SECS` (10 minutes), a tie being a draw; the replay plays the last `REPLAY_SECS` (3) of the point; the side panel with the goals of each side, the time left and each player's goals and kills |

A point puts each player at its start in survival with an `iron_sword` (slot 0), a stack of its
side's wool (`orange_wool`, `light_blue_wool`, slot 1, selected), a `bow` (slot 2) and 3 `arrow`s
(slot 8), and records its way (`ghosts::record_start`). The fight is on (`pvp`, the kit's teams
keep a side from hurting itself), hunger, mobs, drops and fall damage off. A fall into the void or
a drop into one's own goal (`pass.fell`, `pass.own_goal`) puts the player in its pen for
`RESPAWN_SECS` (2 s) with nothing in hand, in adventure, then back at its start armed again; a
death does the same: `on_death` brings it back at once (`Host::respawn`) where it respawns, its
place in the pen, and counts a kill for a killer of the other side. A drop into the other goal
scores: everyone goes to its pen for `GOAL_SECS` (7 s), each sees the title `pass.goal` over
`pass.goal.score` (the scorer, the goals of each side), its side hears `ui/victory` and the other
`ui/refused`, and the last 3 s of the point play again to every player at half speed
(`REPLAY_SPEED`, 6 s), each player drawn as itself, with its sword or its wool in hand
(`ghosts::record_stop`, `ghosts::play_replay`), over the bridges as they were, built block by
block as they were, the camera turning about them, the scorer's first, under `pass.replay`
(`client::set_camera_shot`).
Then the replay goes, the corridor goes to air and its keystone is laid again (one `world::fill` of
7 337 cells and one of one), and the next point starts from the bases with `minigame.go`. Its
ceremony: the card's goal and rules (`pass.intro.*`: the wool in the corridor, the goals and the
first to 5, the pen), a bar of the time left (red in the last minute) and of the goals of Braise
and Givre (`pass.hud.objective`), and in the results the goals of the player's side
(`pass.results.goals`). `Game::reset` clears the corridor. Its 7 native tests check the map and
its symmetry, the goals and the falls, the corridor and its zones, the starts and the pens, the
scoring and the side panel; `server/tests/pass_pack.rs` plays a duel (an own goal and a fall that
only pen, a goal that pens both and replays each player to each, the bridge cleared and the
next point from the bases, five goals, the results and the way back to the lobby) and a game of
two teams of two (a kill and its pen, the time limit and its draw, then played again on the
corridor cleared).

## The Cage

The Cage (`data/network/arena/`, the pack keeps its id; La Cage in French, 2 to 8 players) is a
fight of knock back on a floor over the void: each hit a player takes throws it farther than the
last, a few within the rim, many over it.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `surface` | a floor of 17 by 17 (`HALF` 8) of `polished_stone` at `FLOOR_Y` (64) over the void, ringed by a rim of `polished_basalt` one block high with posts 4 high every 3 cells and at the corners; at each end a base (`|x| >= BASE_U` 6) of its side's concrete (`orange_concrete` Braise west, `light_blue_concrete` Givre east) with the five pedestals of the kits along its edge; the gold centre, 3 by 3 (`ZONE` 1); the glass gallery south, near the origin, where the players wait and those out watch. The map mirrors itself across `x = 0`; the worldgen lays it and the game never changes it |
| `Kit`, `KITS`, `pedestal_at`, `pedestal`, `kit_under` | the five kits and their pedestals: blade (`iron_block`: an `iron_sword`, swiftness for the round), bow (`oak_planks`: a `bow`, a `wooden_sword`, 16 `arrow`s), frost (`ice`: a `stone_sword`, a `snowball` whose right click slows those of another side in a cone 6 ahead for 3 s, every 6 s), ember (`copper_block`: a `stone_sword`, a `mother_ember` whose right click dashes its player 16 blocks a second ahead and 5 up and burns those of another side within 3 for 3 s, every 5 s), shield (`obsidian`: a `stone_sword`, a `shield`, an `iron_chestplate` worn, and blows that count two hits) |
| `Mode`, `base_of`, `start`, `melee_start` | two players a duel, the best of 7 rounds (4 to win); an even count from four two teams, first to 3 rounds; an odd count each for itself (two teams would be unfair), first to 3 rounds. The option Length of the waiting room (`arena.option.length`) makes any of them short: first to 2 rounds (`SHORT_WINS`, `decided_at`). A side chooses in the base of its parity (`base_of`); a melee then starts on a ring 5 out from the centre (`melee_start`) |
| `knock`, `percent`, `HIT_DAMAGE` | the knock back of a hit, away from the one who struck, level, and up: `4 + 2` blocks a second a hit taken this round (at most 30) and `5 + 0.8` up (at most 12); `percent`, 15 a hit, is what the bar shows. A hit is a fall of health of `HIT_DAMAGE` (2) or more in a tick |
| `Capture`, `feet_in_zone`, `outcome`, `decided` | the centre: a side alone in it fills its bar a tick at a time (wearing down another's hold twice as fast first), several hold it, none lets it wane; full after `CAPTURE_SECS` (8 s) it takes the round. Else the last side standing wins it; at `ROUND_SECS` (90 s) the side with more standing, then the one holding more of the centre, else a draw |
| `placements`, `won`, `sidebar` | the places by rounds won; the side panel with the round, the rounds won and each player's kit, knock back % and outs |

A round starts with everyone in its base, in adventure and with nothing in hand, for `CHOOSE_SECS`
(6 s): the kit of the pedestal a player stands on is its own (blade if none, kept from the last
round), with its hint in the action bar (`arena.kit.<kit>.hint`), and a player leaving its base is
put back. Then `minigame.go` with the kit's name: each player gets its kit, a melee's on the ring.
The fight is on (`pvp`; the kit's teams, `Host::set_team`, keep a team from hurting itself, none
in a melee), in adventure (no block broken or placed), hunger, mobs, drops and fall damage off.
The engine tells a mod no hit: each tick the game reads each player's health
(`players::health`), and a fall of 2 or more is a hit by the nearest player of another side
within 24 blocks (an arrow's included): its hits grow by the striker's kit's weight and
`players::launch` throws it by `knock`. The frost's and the ember's right clicks come through
`reg.on_use_item`, which the kit does not pass on: the mod is a `Cage` around the
`MiniGame<Cages>`, as The Front is. Feet under `FALL_Y` (58) or a death put the player out
(`arena.out`), credited to the last one who hit it or its killer (`arena.knocked`), in the gallery.
A round ends with a title to each (`arena.round_won`, `arena.round_lost`, `arena.round_draw`,
`arena.round_over` to the spectators, over `arena.by_capture` or `arena.by_knockout`) and starts
again `BETWEEN_SECS` (4 s) later, until a side has won enough or the rounds are all played. Its
ceremony: the card's goal and rules (`arena.intro.*`), a bar of the time left of the choice or the
fight, the rounds won by Braise and Givre and each player's knock back % (`arena.hud.choose`,
`arena.hud.objective`), the centre's bar in the action bar (`arena.capture`), and in the results the
rounds won by the player's side (`arena.results.rounds`). Its 7 native tests check the map and its
symmetry, the pedestals, the starts, the knock back, the capture, the outcomes and the side panel;
`server/tests/arena_pack.rs` plays a duel (the map, the choice of a kit and a player held in its
base, hits that throw farther each time, a blow too weak to count, the frost's cone, the centre
held 8 s and contested, falls, four rounds and the results, the way back to the lobby) and a melee
of three (the bases of their parity, the ring, the ember's dash, a kill and a fall, three rounds).

## Rail Rush

Rail Rush (`data/network/rail/`, 1 to 8 players) races minecarts over three circuits of rails in
the sky. It rides the engine's own minecarts and rails (`shared::world::rails`): the game lays
the rails, seats the riders and reads where they are; the engine rolls them, its powered rails
speed them up, and a minecart that leaves its rails falls. Its signature is the shortcut chosen
live: at each fork the rider looks toward the signal to take it, and it may close under them.

| Item of `common` | What it is |
|---|---|
| `Piece`, `PIECES`, `ForkSpec`, `circuit`, `Circuit` | each circuit as a list of pieces from its start, east along +x: straights, boosters (a powered rail over an `inverter` facing north, which powers it), curves, slopes and two forks, whose shortcut leaves the main line at a junction and joins it again at a merge. `circuit(index, lane)` lays them into rails, checkpoints (the start, a station `STATION_BACK` rails before each fork, each merge, the finish) and buffers, at `origin` (circuit `CIRCUIT_GAP` 200 apart on z, lanes `LANE_GAP` 18 apart) |
| `Cycle`, `Gate`, `Fork` | each shortcut opens and closes on its cycle from the go (`open`, `closed`, `offset` in seconds): its signal, two blocks beside the junction, is `lime_concrete` while open, `yellow_concrete` in the last `WARN_SECS` (2) before it closes, `red_concrete` while closed; closed, its gap (three rails and their `yellow_terracotta` beds) is gone |
| `takes_shortcut`, `locked`, `Circuit::fallen`, `Circuit::passes`, `Circuit::seat` | a rider takes the shortcut while it looks more than `LOOK_SIDE` toward the signal's side, until it is within `LOCK_REACH` of the junction; it fell `FALL_DEPTH` (8) under the lowest rail; a checkpoint is passed within `PASS_REACH`; a minecart is put at a checkpoint facing the way |
| `Cell`, `lane_cells`, `stand_cells`, `map`, `region`, `stand_spot` | the map the worldgen lays: the beds of the rails (`spruce_planks`, `orange_concrete` under a shortcut), the inverters, the signals, the gold start, the chequered finish, the buffers, and a glass stand per circuit over its lanes' start where the players wait and watch, the waiting spawn on the first one near the origin |
| `Mode`, `heats`, `duel_winner`, `duel_decided`, `prix_points`, `placements`, `sidebar` | alone, practice; two, a duel: each circuit in two heats, one rider then the other (the first alternates), the faster finisher takes the circuit, `DUEL_WINS` (2) circuits win; three or more, a grand prix: everyone at once on their own lane, `PRIX_POINTS` (10, 8, 6, 5, 4, 3, 2, 1) by place at the finish of each circuit; the side panel with the circuit, each rider's times and score |

The gameplay lays the rails of a circuit (`world::set_rail`) as their chunks load, the start a
powered rail with no signal (a brake) until the go. A heat seats its riders on new minecarts at
the start (`mobs::spawn`, `mobs::ride`), the others on the stand, and tells who rides
(`rail.turn.*`); after a countdown of 3 s the brakes become plain rails, the runs are recorded
(`ghosts::record_start`) and the ghosts start: in a duel the first rider's run to everyone while
the second rides, alone one's best run of the circuit (kept by the hub as the course
`rail1-<circuit>`, saved on a better time, loaded at the start). Each tick it reads each rider:
a sneak off the minecart seats it again (`rail.back`), a fall (`rail.fell`) or `STUCK_SECS` (6)
without moving (`rail.stuck`) puts it on a new minecart at its last station, and the switches
of its fork turn as it looks (the action bar tells `rail.fork.<side>.<open|closing|closed>`).
Each merge shows the run's time and its gap to the ghost; the finish shows the time
(`rail.finish`) and puts the rider on the stand. After `RUN_LIMIT_SECS` (75) a run ends without a
finish (`rail.dnf`). A circuit ends with its winner (`rail.circuit_won`, `rail.circuit_draw`) and
the next starts 5 s later. Its ceremony: the card's goal and rules (`rail.intro.*`: the boosters,
the forks, the gaps), a bar of the run's time (red in its last 10 s) with the circuit's name, and
in the results the circuits finished, the circuits won or the points (`rail.results.*`).
`Game::stats` reports `circuits_won` and `shortcuts`, which the trophies read. Nothing hurts (no
fight, hunger nor fall damage). Its 10 native tests roll a minecart's way through every rail and
every fork, check the shortcuts, the boosters' inverters, the lanes kept apart, the waiting spawn,
the look, the cycles and the scores; `server/tests/rail_pack.rs` plays a duel (the brake, a
sneak, the switches turning with the look, a fall through a closed gap, the gap closing and
opening, the ghost of the first rider, the results and the way back to the lobby) and a grand
prix of three played again, and rolls the engine's minecart over the first circuit the game laid:
about 18 s by the main line, 14.5 s through both shortcuts.

## Trapline

Trapline (`data/network/trapline/`, Traquenard in French, 2 to 8 players) is asymmetric: runners
cross a corridor of traps over the void while a trapper, on a catwalk above it, fires the traps
at them. Its signature is the duel of reads: the trapper fires a trap a moment before a runner
reaches its plate, the plate flashes the trap's colours, and the runner reads it and answers
(stop, jump, dash, ward, or the other lane), while the trapper baits those answers.

**Design.** The first version had the trapper walk from button to button along a gallery, each
button tied to one trap at one place, behind a short orange flash the runner could rarely read;
the runner had nothing to do but wait for a trap to spend itself, on a straight grey corridor.
The overhaul keeps the corridor and the asymmetry and gives both sides decisions:

- *The core loop.* A heat is one run of about 30 s: the runners leave the pen at the go, the
  trapper fires its deck at them, and the run ends at the finish or at the limit (60 s). Caught
  (burnt, fallen through a pit, thrown off by a gust), a runner starts again from the last
  checkpoint it passed: a catch costs the seconds back to it.
- *The trapper's decisions.* Any trap fits any of the 13 carved plates: the trapper aims at a
  plate from the catwalk and right-clicks a trap of its hotbar. Each trap costs embers (2 to 4;
  4 at the start, 10 at most, one back every 1.5 s) and recharges apart (3 to 6 s, the gauge of
  its item), so it cannot fire everything everywhere: where and when to spend is the game. The
  deck has five traps, each with its counter: the **pit** (the plate opens for 1.5 s: stop, or
  dash over it), the **flames** (it burns for 1.2 s: jump, nothing in the air burns), the
  **gust** (it throws out of the lane over the void: be off the plate when it strikes), the
  **gate** (a wall rises across it for 2.5 s and pushes back whoever is before it: be through
  first, or take the other lane), the **frost** (it freezes for 2 s and slows whoever walks on
  it: go around, or jump). Frost and the gate catch nobody but set up a **combo**: a catch within
  3 s of them gives the trapper 2 embers back, and a title.
- *Readable telegraphs.* A trap flashes on its plate for 0.8 s before it strikes, in a chequer
  of its own colours (the pit black and orange, the flames red and orange, the gust white and
  grey, the gate yellow and black, the frost light blue and white), with its sound; 0.8 s is more
  than a sprint takes to cross a plate, so a trap fired as the runner steps on it misses, and
  the trapper must anticipate. Both sides read the trapper's embers (in the bar at the top) and
  its deck (in the side panel: each trap ready, too dear, or recharging), so a runner knows when
  a pit cannot come.
- *The runner's agency.* A dash (the feather: a leap along the look, 3.5 s to recharge) and a
  ward (the ember charm, one a section, given back at each checkpoint: for 1.5 s a trap that
  strikes the runner carries it past its plate instead; the trapper is told, and waits it out).
  The Frost forks into two lanes over the void, their plates not side by side: the trapper must
  guess. Three crystals sit on ledges off the way, across a gap (the last a block up): each takes
  2 s off the run, for the risk of a fall. A checkpoint opens each section.
- *Pacing.* Short heats, the roles swapping each heat. The second half of the game is the second
  leg: the trapper holds 12 embers and they come back faster. A duel whose totals end within
  1.5 s goes to a sudden death: one more run each, the faster wins whatever the totals.
- *Scoring and comeback.* A duel adds up each player's two runs (a run not finished counts the
  limit and 0.1 s for each block short; the crystals come off): the lower total wins. The
  trapper slower on average than its runner gets its grudge, an ember more (to start with and at
  most) for each 2 s it trails by, four at most: the player behind traps harder. A hunt gives
  the finishers 5, 4, 3, 2, 1, then 1 each, and 1 more for a run nothing caught; the trapper 1 a
  catch, 1 more a combo, and 3 when nobody finishes.
- *The two-player structure.* Each player runs twice and traps twice, against the same corridor,
  deck and embers (but the grudge), so the totals compare runs made in the same conditions; the
  best run of the game runs beside the runners as a ghost tinted with its owner's colour, and
  each checkpoint tells the gap to it.
- *Spectacle.* Four themed sections, each opened by an arch: the Forge (basalt and magma), the
  Frost (slate and ice, the fork), the Hanging Gardens (moss and leaves, a ford of stepping
  stones), the Sanctum (limestone and gold) to the chequered finish under a gold arch; pillars
  with lights on the far side. The flames burn with real fire over magma, the gate is a wall of
  slate, the frost is ice; each trap has its sounds. The trapper's catwalk runs the whole length
  behind glass, a little ahead of and above the runners, so the corridor lies before it; it walks
  it with swiftness to keep up. The intro flies along the corridor; a runner done watches the
  others.

| Item of `common` | What it is |
|---|---|
| `SECTIONS`, `CHECKPOINTS`, `map`, `is_floor`, `region` | the map the worldgen lays: the glass pen at the west end (the waiting spawn, near the origin) and its gate at x 0, the corridor (x 0 to `LENGTH` 136, 3 wide, floor at `FLOOR_Y` 64) in four sections of their own blocks, the checkpoints at x 40, 80 and 120 (`lime_wool` under an arch), the fork of the Frost (`FORK_X`, lanes `LANE_LEFT` and `LANE_RIGHT` over the void), the ford of the Gardens (`FORD_STONES`), the pillars and their lanterns (`pillar_xs`, never where a gust throws), the chequered finish and its arch, and the catwalk (`GALLERY_Y` 70, z 8 and 9, a glass railing, a back wall of each section's block) |
| `PLATES`, `Plate`, `aim` | the 13 plates (`chiseled_stone`, four blocks long, the width of their lane): four in the Forge, two in each lane of the Frost, three in the Gardens, two in the Sanctum. `aim` is the plate a look from the catwalk meets (where it crosses the floor's top, within 48 blocks and 0.75 of a plate) |
| `Kind`, `DECK`, `phase`, `Phase`, `telegraph_block` | the deck: each trap's cost, recharge, time striking, item (`spruce_trapdoor`, `flint_and_steel`, `ejector`, `chiseled_slate`, `snowball`), colours, floor while it strikes, and sounds; a plate fired telegraphs for `TELEGRAPH_TICKS` (16) in flashes of 4 ticks, strikes, then rests |
| `credits`, `combo`, `checkpoint_at`, `checkpoint_feet`, `fallen`, `finished`, `SHARDS`, `takes_shard`, `dash` | a fall within 3 s of a pit or gust striking the plate is its catch, another fall only sends the runner back; a combo; the checkpoints; the crystals; the dash's velocity |
| `Mode`, `trapper_of`, `leg`, `regen_ticks`, `grudge`, `sudden_death`, `run_ms`, `duel_winner`, `finish_points`, `trapper_points`, `sidebar` | two players duel over four heats (the second traps first), a sudden death when close; three or more hunt, a heat each as the trapper, in their order; the legs and the embers (a hunt's come back faster with more runners); the grudge; the scores; the side panel |

The trapper's clicks reach the game through its own `Gameplay` around the kit's
(`reg.on_use_item` for the five traps, the feather and the charm). A click with a trap reads the
trapper's look (`players::look`) and fires the plate it aims at, unless it is busy
(`trapline.aim.busy`), the trapper is short of embers (`trapline.aim.poor`), or it aims at none
(`trapline.aim.off`); the item recharges (`players::set_cooldown`), and the action bar tells the
trapper whether it aims at a plate as it looks around (`trapline.aim.on` with its embers). A heat
puts the runners in the pen with the feather and the charm and the trapper at the west end of the
catwalk with the deck and swiftness (`trapline.heat` or `trapline.sudden_death`,
`trapline.you_run` with the trapper's name, `trapline.you_trap`), opens the pen after a countdown
of 3 s, records every run (`ghosts`) and plays the best of the game to the runners. A catch sends
the runner back (`trapline.trap.<kind>.caught`, and `trapline.got` or `trapline.combo` to the
trapper), a fall too (`trapline.fell`); a checkpoint gives the ward back and names the section
(`trapline.section.*`, `trapline.split` with the gap to the best run); a crystal tells
`trapline.shard`; a ward raised tells `trapline.ward` and `trapline.ward_up` to the trapper, and a
trap it carries the runner past `trapline.carried`; the finish ends the run (`trapline.finish`,
`trapline.clean` when nothing caught it), and so does the limit (`trapline.out_of_time`). The heat
ends when every runner is done (`trapline.heat_time` in a duel, `trapline.round_first` or
`trapline.round_swept` in a hunt, with `trapline.round_catches`), and the next starts 5 s later,
the plates and the crystals back. Nothing hurts but the catches (no fight, hunger nor fall
damage; everyone's health is kept full). Its ceremony: the card's goal and rules
(`trapline.intro.*`: the trapper's click, the flashing plates, the runner's feather and charm), a
bar with the run's time (red in its last 10 s), each player's total or points and the trapper's
embers (`trapline.hud.embers`) with an objective by role (`trapline.hud.run`,
`trapline.hud.trap`), and in the results the total of the runs, the run of the sudden death or
the points (`trapline.results.*`). `Game::stats` reports `catches` and `clean_runs`, which the
trophies read. The game's options (best of, variants) are constants of `common` until the
waiting room chooses them. Its 13 native tests check the plates on the floor and apart, the
corridor whole and open over the void, the catwalk out of reach and its aim at each plate, the
cycles and colours, the catches, the pen and the checkpoints, the crystals, the dash, the heats
and the embers, the scores and the side panel; `server/tests/trapline_pack.rs` plays a duel (the
map, the deck and the runner's items, the pit flashing then open under the runner and its
catch, a trap refused for its cost, frost then flames for a combo, flames jumped over, a gust's
throw and fall, a gate's push, a ward carrying the runner past a pit and given back at the
checkpoint, a crystal, a dash, the swap of the roles, two heats out of time, the results and the
way back to the lobby), a duel tied into a sudden death, and a hunt of four (a pit catching two
runners, the finishers and the trapper scored, each trapping in turn, played again).

## The Descent

The Descent (`data/network/descent/`, La Descente in French, 1 to 4 players) is the network's
co-op: a cordée goes down into the Abyss, level by level, under a shared ember that burns down.
Each level deeper pays more, a guardian keeps the way down, and its signature is the choice at
the bottom of each level: climb back with the loot, or risk it for one more level. Nothing
counts until the cordée climbs back: the ember out, or everyone down, and the loot is lost.

| Item of `common` | What it is |
|---|---|
| `camp`, `room`, `Map`, `LEVEL_DEFS` | the saved maps of `maps/`, built by `common` and checked equal to it (`UPDATE_MAPS=1` writes them): the camp (`CAMP_AT`, the waiting spawn on it, near the origin) and five rooms of 21 by 10 by 37 stacked under it every `LEVEL_STEP` (16) blocks, from the Rim's hollows (stone, Stumplings) through the Glass Galleries (Shardlings), the Drowned Nave (pools, Drowners), the Ember Forge (Slagcrawlers) to the Heart (magma, Cinderlings). Each has its blocks, its guardian (the Hollow King, the Thornwarden, the Obsidian Sentinel, each met twice but the Thornwarden, with an escort that grows with the cordée), its relics (`crystal_cluster`, worth 1 to 3 each level) and ember hearts (`ember_heart`), its hall's mobs, and its guardian's hoard (2 to 6) |
| `ENTRY`, `BOSS`, `THRESHOLD_Z`, `ROPE`, `WELL`, `BRAZIER`, `CAIRN`, `on_pad`, `past_threshold`, `reaches` | the places of a room from its corner: the entry (south), the hall, the threshold (pillars and a lintel) the guardian wakes at once a player crosses it, the arena north of it, the rope (`gold_block`, back to the camp) and the well (`obsidian`, the next level; a sealed altar on the last), the brazier (`copper_block` round a campfire) and the glass cairn beside it where the fallen wait |
| `EMBER_*`, `rekindle`, `revive_cost`, `hall_mobs`, `escort`, `sidebar` | the ember: 240 s at the start, 20 s more for each heart, 30 for each guardian beaten, 300 at most; a revive costs half the loot, rounded up; one hall mob more per player past the first, one escort more too, at most four; the side panel: the level and its depth, the ember, the loot, the revive's cost, each member up or fallen |

A run arms the cordée (an iron sword, a bow and arrows, an iron chestplate and helmet, in
Adventure; Strength I alone) and takes it down to the first level's entry. Walking near a relic
or a heart takes it (`descent.relic`, `descent.ember_found`), the block gone. Crossing the
threshold wakes the guardian (`descent.wakes`, with its name `descent.guardian.<level>`), a
`BossFight` of the kit (`mobs::spawn` lets a mod spawn a guardian, never the boss) with its bar;
outside a fight the bar is the ember (`descent.ember`), red under 30 s (`descent.ember_low`).
The guardian beaten, its hoard joins the loot (`descent.hoard`), the ember is rekindled, the
escort and the hall's mobs go, and the living are healed: the cordée chooses, everyone standing
on the rope or on the well for 3 s (`descent.choose`, `descent.choice`); a pad before its
guardian is beaten refuses (`descent.barred`). A player who falls (`descent.fell`) respawns in
the cairn with nothing in hand (`descent.down`); another standing on the brazier for 3 s revives
it for half the loot (`descent.reviving`, `descent.revived`), and it stands up armed beside the
brazier. The fallen go down a well with the cordée, and climb the rope with it: they win too.
The last one standing falling ends the run (`descent.wiped`), and so does the ember going out
(`descent.ember_out`). Its ceremony: the card's goal and rules (`descent.intro.*`: the loot, the
revive, the choice), a bar with the ember as its clock, the level, the loot and each member, an
objective by step (`descent.hud.*`), and in the results the loot banked or the level reached
(`descent.results.*`). The verdict (`Game::verdict`) is Victory for a cordée that climbed back,
Defeat otherwise. `Game::stats` reports `guardians`, `depth`, `banked` and `revives`, which the
trophies and the daily challenge `descent_guardians` read; the loot banked is the score, which
the catalogue's `score` reward turns into shards (1 each, at most 60). Nothing but the mobs hurts
(no fight between players, hunger nor fall damage; no drops, no natural spawning). Its 9 native
tests check the saved maps against `common`, the rooms under the camp, every pickup, pad and the
threshold reached from the entry, the cairn closed by the brazier, the ember, the loot, the
revives and the danger by size; `server/tests/descent_pack.rs` plays a run of two (the maps laid
as saved, the entry, two relics and a heart taken, a fall to the cairn and a revive at the
brazier for half the loot, the Hollow King and its escort at the threshold, the rope refused
while it stands, beaten, the climb, the results and their stats, played again), a run alone
down the well to the second level until the ember goes out, and a run lost by its last player
falling.

## Bed Wars

Bed Wars (`data/network/bedwars/`, Guerre des lits in French, 2 to 8 players) is the classic
PvP bed game, made first for the duel. Each team holds a base of basalt over the void and its
bed (two bedrolls of its colour): while the bed stands, a player of the team who dies (or falls)
waits 4 s in the glass gallery over the middle and comes back to its base; once it is broken, the
next death is a final kill, and the player watches from the gallery. Nothing joins the islands:
the players bridge with the blocks they buy. The last team standing wins.

**The map.** Four bases 26 blocks from the middle (west, east, north, south), each with its bed
behind the spawn, its forge (an iron pad that drops iron and gold) at the back, and its
shopkeeper (a `smith` mob) shut in a stall at its side, traded with over the counter; the
middle island (slate, four basalt posts to fight around) with the crystal generator at its
centre; four small islands of diamonds on the diagonals, 16 out each way. A bridge from a base's
edge to the middle is 12 blocks. A duel plays west against east, and the bases nobody holds are
taken away for the round (`world.fill`), laid again by `Arena::lay` before the next.

**Modes.** By the players at the start (`Mode`): 2, a duel; 3, three alone; 4, two against two;
5, three teams (2, 2, 1); 6, three teams of two; 7 and 8, four teams. The players are dealt in
blocks of their order of arrival, so that two who came together play together.

**Economy.** The forge of a base drops an iron every second and a gold every 8 s (faster with
its Forge upgrade: iron every 0.7, 0.55, 0.45 s, gold every 5.5, 4.25, 3.5 s; at Forge III a
crystal every 60 s too). The islands of diamonds drop one every 30 s (23 s at Diamonds II, 15 s
at III), the middle a crystal every 55 s (40 s, 28 s). A generator stops past its cap (iron 48,
gold 12, diamonds 4, crystals 3) until a player stands on its pad. The killer takes the iron,
gold, diamonds and crystals of its victim. Crystals (`crystal_shard`) are the rare currency.

| Time | Event |
|---|---|
| 2:30 | Diamonds II |
| 4:00 | Crystals II |
| 5:30 | Diamonds III |
| 7:00 | Crystals III |
| 9:00 | every bed still standing breaks: sudden death |
| 12:00 | the round ends: the teams standing first, then those put out last, then a bed standing, then the final kills |

**The shop.** A right click on a shopkeeper (`reg.on_use_mob`) opens the shop of the game
(`client::set_shop`, protocol 119): eight tabs of offers, each a card with its goods, its name,
a line (its tier, "kept when you die", "for the whole team"...), its cost green or red. A click
buys, as do the keys 1 to 9 on the tab shown; the first tab, Quick buy, holds the twelve wares a
duel buys most. Each purchase runs `/buy <id>` within 6 blocks of a shopkeeper; the shop then
shows its tiers risen.

| Tab | Wares (cost) |
|---|---|
| Blocks | wool of the team ×16 (4 iron, 0.24 s by hand), fired clay ×16 (12 iron, pickaxe), blast glass of the team ×4 (12 iron, a fireball spares it), copper plating ×12 (24 iron, 0.75 s with an iron pickaxe, 15 s by hand), ladders ×8 (4 iron), planks ×16 (4 gold, axe), obsidian ×4 (4 crystals, a diamond pickaxe only) |
| Melee | stone sword (10 iron), iron sword (7 gold), diamond sword (4 crystals): a sword bought takes the wooden one's place |
| Armour | bronze (24 iron), iron (12 gold), diamond (6 crystals) leggings and boots, kept through deaths (the helmet and chestplate stay leather) |
| Tools | pickaxe: wooden, iron (10 iron each), golden (3 gold), diamond (6 gold); axe: wooden, stone (10 iron each), iron (3 gold), diamond (6 gold). A death takes back a tier, never the first |
| Ranged | arrows ×8 (2 gold), bow (12 gold), bow of power (Power I, 20 gold) |
| Utility | healing potion (3 gold), swiftness potion (1 crystal), fireball (40 iron), bridge egg (1 crystal), rift pearl (4 crystals) |
| Upgrades (diamonds, for the team) | Sharpness I (4), Protection I/II/III (2, 4, 8), Haste I/II (2, 4: Efficiency on pickaxes and axes), Forge I/II/III (2, 4, 6), heal pool (1: Regeneration at the base), traps (1, 2, 3 by how many wait, 3 at most): Alarm (the team is told who came), Snare (Slowness II and Weakness for 8 s), Rally (the team runs and jumps faster for 8 s) |

The upgrades are enchantments put on the team's items by `players::enchant` after each purchase
and each respawn. A trap springs on the first enemy who comes within reach of the base, then
the next can spring 15 s later.

**Throws.** The mod takes the right clicks with three items (`reg.on_use_item`) and flies them
itself, cell by cell (`Flight`): the fireball (`mother_ember`) flies straight at 18 blocks a
second, shown as a magma block, and bursts on a block or a player: it breaks the wool, clay,
planks and ladders placed within 2.6 blocks (never glass, copper, obsidian, a bed or the map),
throws the players within 4 blocks away and up (`players::launch`, a fireball jump for its
thrower) and hurts them up to 4 (1 for its thrower). The bridge egg (`egg`) lays a path of the
team's wool under the feet's level along the look, 28 blocks at most, two a tick. The rift pearl
(`tide_pearl`) flies in an arc and brings its thrower where it lands, for 2 of health.

**Combat.** The engine's: recharged blows, criticals, sweeps, axes, knockback, bows, armour.
A player whose health falls with an enemy within 6 blocks was struck by the nearest: a death
in the next 8 s (a fall into the void too, below y 40) is that enemy's kill. Breaking a block
follows its hardness and the tool (`docs/CONTENT.md`); one's own bed cannot be broken, the
blocks the players place break for good (to the breaker's hand), every other block is put back,
and no block goes on a spawn, a generator's pad or a stall.

| Item of `common` | What it is |
|---|---|
| `BASES`, `Base`, `TEAMS` | the four bases and their frame (`at`, `local`), bed, spawn, forge, shopkeeper, reach of the traps; the teams (Braise, Givre, Moss, Amethyst) and their colours, wool, clay, glass, concrete, bed and lantern |
| `cell`, `map`, `marks`, `saved_map`, `build_zone`, `protected` | the map, built in code and kept as `maps/bedwars.ron` (a test checks the file is the code's, `UPDATE_MAP=1` writes it again); its marks name the middle, the gallery and each base's bed, spawn and shop; the box the players build in (10 under the islands to 16 over), the cells no block goes in |
| `Mode`, `TIMELINE`, `tiers`, `next_event`, generator ticks and caps | the modes, the timeline and the generators |
| `Ware`, `Tab`, `QUICK`, `Holding`, `Offer`, `Upgrades`, `Trap` | the shop: each ware's tab, goods, cost and tier for a buyer |
| `Flight`, `blast_push`, `blast_breaks`, `egg_cells` | the throws |
| `placements`, `sidebar` | the ranking of the teams and the side panel |

Its ceremony: the card's goal and rules (`bedwars.intro.*`), a camera about the middle, a bar
with the time to the next event as its clock (red in its last 30 s), its objective naming it
(`bedwars.hud.next.*`), and each team's bed and players (`bedwars.hud.*`); titles for the
events, a bed broken (`bedwars.bed.*`) and a death (`bedwars.dead`, the seconds to come back),
the chat for each kill and final kill, bed and team out (`bedwars.chat.*`), and the replay of the
last 3 s of the round (`replay_secs`). The results read kills / final kills / beds broken
(`bedwars.results.line`); `Game::stats` reports `kills`, `final_kills` and `beds`. Its 16 native
tests check the saved map, the bases, the islands apart, the symmetry, the gallery, the
protected cells, the blast, the modes, the timeline, the shop and its tiers, the flights, the
egg, the ranking and the side panel; `server/tests/bedwars_pack.rs` plays a duel (the map as
saved, the kit, the bases taken away, the forge's iron, purchases and their refusals, a bridge,
the spawn kept free, the map put back, one's own bed refused, a death and its iron to the
killer, the bed broken, the final kill, the results and stats, played again) and a game of two
against two (an upgrade, a trap sprung, a fireball, a bridge egg, a fall into the void, the
results).

## The hub: Le Brasier

The lobby (`data/network/lobby/`, `--network-pack lobby`) is the hub of the network, Le Brasier,
and not a game: its gameplay is a plain `Gameplay`, without the kit. Its map is a green island
floating in a golden late morning over a sea of clouds, the Heart, and a ring of nine islets, one
per mode, each a district of its mode, all laid by its worldgen over the void. Jump pads link the
Heart and each islet, and each islet and its two neighbours, both ways: no bridge, the pads are
the way. `mod/common` holds the map, and both mods read its constants, so the zones are where the
frames stand:

| Item of `common` | What it is |
|---|---|
| `SURFACE_Y` (64) | the top of the Heart, the block a new player of a void world stands on; each islet stands `Islet::rise` higher (6 to 16) |
| `SPAWN` (`[0.5, 65.0, 12.5]`), `SPAWN_YAW` | the feet of the arrivals, on the gold block of the plaza south of the crystal, facing it (north) and the islet of Replica beyond |
| `MORNING` (15700) | the time of day the lobby holds (`world::set_time_of_day` at its first tick, the day cycle off): a golden late morning |
| `VEIL_TOP`, `VEIL_BOTTOM`, `FALL_Y` | the sea of clouds under the islands (the worldgen's `veil`), and the height under which a player fell: back to `SPAWN` |
| `ISLETS`, `Islet` | the nine islets by their slot, every 40 degrees from the north through the west: `replica`, `floor` (Collapse), `course` (The Maze), `wall`, `pass`, `arena` (The Cage), `trapline`, `descent`, `bedwars`; each with its colour (`colour`, `rgb`), the style of its portal's film (`film`), the kind of its host and its height. Its game id is the hub catalogue's |
| `Islet::sill`, `zone_holds`, `portal_at(feet)`, `portal(game)` | the frame of each portal on the Heart's side of its islet (`FRAME_ALONG`): a round arch of white stone three blocks deep, its keystone of gold, round an opening of 7 by 9 trimmed in the mode's colour with a sunburst of gold and colour over it, a beacon of the mode's colour on each side and a glowing gem floating over the arch; its zone is the opening and the row just past it |
| `Islet::film_box`, `title_at`, `host_feet` | the box of the opening the portal's film fills, where the islet's title floats (36 blocks over its signature, readable from the spawn and over the Heart's horizon), and where its host stands, on gold between two lanterns of its colour, beside the plaza before the frame, clear of the pads |
| `pads()`, `Pad`, `pad_at(feet)`, `Pad::launch`, `launch_velocity` | the 36 jump pads: a gold block in a ring of the colour of where it sends, glowing corners; one on the Heart toward each islet (27 blocks from the centre, at the end of its path) and one back on each islet, one on each islet toward each neighbour; each throws its player (`players::launch`) to its landing on the other island, rising higher for the longer flights |
| `crystal_stage(rounds)`, `CRYSTAL_STAGES`, `crystal_cells(stage)`, `crystal_label_at` | the Heartcrystal at the centre, glowcrystal under a shell of ice and snow: 5 stages from the rounds of the week (0, 1, 10, 30, 80), 9 to 25 blocks tall, laid again cell by cell when the stage changes |
| `voie()`, `embers()`, `ember_at(feet)`, `EMBERS` | La Voie du Vertige: mossy stepping stones floating along the Heart's west cliffs, from the north-west round the west to the south, down under the edge and back up, with 12 embers (orange lanterns) to find |
| `place_near(feet)`, `Place`, `Place::label_at` | the board of the daily challenges and its Herald, the stand of the host of Game Night, the Hall of Records, the Workshop, the Fisher's Pontoon and the Trial Forge: their line shown near them (`lobby.place.*`) and their label over them (`lobby.label.*`); the pontoon and the forge are to come |
| `NIGHT_HOST`, `BOARD_HOST`, `WORKSHOP_HOST`, `HALL_HOST` | where the hosts of the Heart stand, and their kinds (`*_KIND`) |
| `maze_steps()` | the steps of the parkour of The Maze's islet, checked jump by jump; over them, platforms floating up into the sky |
| `MOTES` | the 20 motes of land floating between and round the islands, each with a tree, a crystal spire, an arch or a waterfall on it |
| `Column::at(x, z).cell(y)`, `cell(x, y, z)`, `Cell::name`, `region()` | the whole map, which the worldgen lays a column at a time (each `Cell` is a block by its name) and the native tests check; whatever would stand in a pad's flight is left out of it |

The Heart: the crystal on its dais at the centre, and high over it the monument seen from every
islet: two flat halos (gold rimmed with snow, then ice, studded with light, a lantern of each
islet's colour hanging from the first toward it) round the Star, a great gem of two points, snow
ribbed with gold above and ice below, lit at both tips; a plaza of white stone with rays of gold to the
nine paths, the paths of white stone and gold with lantern posts of each islet's colour, meadows
of grass and flowers with glowing crystals here and there, three great trees with lanterns under
their crowns, two ponds whose streams pour off the edge as waterfalls into the clouds, the board
and its Herald south-east of the spawn, the stage of Game Night south-west, the Workshop east, the
Hall of Records (a temple of white stone under a roof of glass) north-west, the Trial Forge
north-east and the Fisher's Pontoon out over the north-east edge. Under it a great cone of
limestone, moss and glowing crystal goes down into the clouds, vines hanging from its rim.
Motes of land float about, between the islets and beyond them.

Each islet is a district of its mode, behind its portal as the Heart sees it, a plaza before the
frame, two trees, a pond whose stream pours off its back as a waterfall into the clouds and vines
under its rim; its signature stands tall enough to be read from the spawn: Replica a giant of
blocks half built, scaffolds on its unfinished side, cubes of colour floating about it; Collapse
five floors of colour floating one over the other, crumbling, lit at their centres; The Maze a
parkour of lime and white steps winding up round a column, then platforms floating up into the
sky, for anyone to try; The Wall a giant wall of white and orange with holes of every shape, one a
figure to walk through; The Pass a pitch with its lines and goals and a giant glowing ball over it;
The Cage a ring of bars under a dome of arches crowned with light; Trapline a corridor with its
traps shown (plates, rams in the walls, a pit of crystals, lamps, a striped lintel, a swinging
blade) and a watchtower; The Descent a shaft into the island, a stair down its wall to a floor of
glowing crystal, four obelisks of purple glass and glowing rings rising over it; Bed Wars four
small islets floating high over it, a great bed and a generator on each, bridged to the middle one
with its diamonds.

Over the world, the lobby sets things only the clients draw (`scenery`, lot X's interface): the
title of each islet (`<game>.name`, in its colour, readable from 256 blocks) with its players
under it (`lobby.label.players`), the film of light of each portal in its style, and a thin film
over each pad with a small, low label naming where it sends (`lobby.pad.to`, half a block tall,
read from 24 blocks, gone as one walks onto the pad: the films of the pads lie flat and are
silent, only the portals hum); the names of the places
(`lobby.label.*`), and the crystal's with the rounds of the week (`lobby.label.heart_rounds`). Each
host is marked as something to use (`scenery::set_mob_interactable`, its hint `lobby.prompt.*`):
the lobby knows its hosts by their mob, spawns them again when they are gone, brings them back when
they wander off their stand, and sets all of it again when the mod reloads.

Every arrival is emptied, healed, fed, put in adventure at `SPAWN`, which it respawns at; the rules
are off but `natural_regen` (no fight, hunger, mob, fall damage, drops, day cycle nor weather).
Walking into a portal's zone, or `/play <game>` (a command for all), asks the hub a place
(`network::queue`), once at a time: another ask while the hub has not answered is refused. Each
`QueueOutcome` is told in the action bar (keys `lobby.queue.*` of `data/lang/*.ron`) and in the
chat (in English, with the hub's reason for `Failed`); the name of an islet near shows in the
action bar (`lobby.portal.<game>`). A right click on the host of an islet (`Registry::on_use_mob`
for its kind; two islets may share a kind, so the host is the mob clicked, or else the one of its
kind standing nearest) shows the card of the mode (the intro card, `client::set_round_intro`: its
goal, one of its rules, and what it is at 2 and at 6, `lobby.card.<game>.two`/`.six`) until the
player walks away, and its best in the chat (`lobby.card.best`, from the profile), with the rule of
the whim of the week when it plays in the mode and the double experience of the featured mode of
the season when it is this one; one on the host of Game Night starts one for the group
(`network::start_night`, as `/night`); one on the Herald opens the profile on the daily challenges
(`network::open_screen`, `profile`). An ember is found by passing by it, once per account
(`#<player>` for one with none), kept in the mod's state: since the lobby is ephemeral, the embers
last until it stops. The side panel shows the player's shards (the hub's coins), wins, rounds and
embers (`network::profile`, asked at the join) and the players of each game (`network::games`,
every 10 s, whose `rounds_week` also sets the crystal and its label; `/crystal <0-4|auto>`, for an
operator, holds a stage). The lobby calls no `set_phase`, which the hub refuses for a lobby: it
counts the players of a lobby itself. A new game gets an islet in `ISLETS` (its slot, colour, film,
host, height and signature), a plinth in `HALL_GAMES`, and its lang keys.

Its `common` is tested natively, as the Abyss's: `CARGO_TARGET_DIR=target/mods/network-lobby
cargo test --manifest-path data/network/lobby/mod/Cargo.toml -p common --target
x86_64-unknown-linux-gnu --release` (the spawn, the crystal, every portal, host and pad reached from
the spawn by walking and by the pads, the 36 flights both ways clear of every block, the parkour of
The Maze and the stair of The Descent, the jumps of La Voie du Vertige, the waterfalls of the
Heart and of each islet, the Star over the crystal, the motes and their crests, every block
of the content, the region); the pack in a real server by `server/tests/session.rs`
(`the_lobby_pack_...`, `each_host_of_the_lobby_...`, after `just build-mods lobby`: an ember, a pad,
a portal, the card of each host); its pictures by `client/src/e2e/hub.rs` (ignored: `UI_SNAPSHOTS=1
cargo test -p client e2e::hub -- --ignored`: the panorama from the spawn and up at the monument,
the whole map from above, each islet, a portal, a pad's flight, the Hall; it prints the frame
time from the spawn and from a portal with the 45 films shown and hidden).

## Groups

Friends play together in a group (a party), which the hub keeps (`hub/src/network/parties.rs`),
so that it outlives the moves of its members from a server of the network to another. Neither
the kit nor the packs see it: the server runs it (`server/src/network/party.rs`).

| Command, for every player of the network | What it does |
|---|---|
| `/party invite <name>` | invites a player on the network, for 60 s; the inviter leads the group the invite makes; in a group, only its leader invites |
| `/party accept [name]` | takes the invite of `name`, or the latest one; a player in another group leaves it |
| `/party leave` | leaves the group; when the leader leaves, the oldest member leads |
| `/party kick <name>` | the leader sends a member out |
| `/party`, `/party list` | the members, the leader and where each is |

A group has 8 members at most (`PARTY_MEMBERS`) and ends once one member is left; a member away
from the network for 5 minutes leaves it. Each server of the network tells the hub, every 2 s
(`POLL_EVERY`, `PUT /v1/network/parties`), the accounts connected to it, and hands each player
what the hub answers: the lines of what happened to its group (keys `party.*` of
`data/lang/*.ron`, an invite over the hotbar too), the transfer to where its leader took the
group, and, in a lobby, the panel of its group (`ServerToClientMessage::Party`), at the top left
of the screen under the effects, which a game takes away.

**The queue of a group.** When the leader walks into a portal or types `/play`, the lobby asks a
place as for a player alone (`network::queue`), and the hub places the group: the leader and
every member in a lobby, or in an instance that is not in a round (waiting, or showing its
results), go to the same instance, one that has room for them all, at once; the one where some
of them wait already first (a member who chose Play again). When none has room, a new one starts:
a group is never split. The leader's place is counted at once, the followers' are kept until they
arrive (or for 60 s), and their servers send them with their own connect tokens. A member in a
round stays where it is and is told (`party.follow.busy`), as the leader is of it
(`party.follow.left_busy`) and of a member not on the network (`party.follow.left_offline`). A
member who walks into a portal alone gets 409 `not_leader` from the hub: the lobby says no game
could be joined, and the server tells it over the hotbar to ask its leader or leave the group
(`party.queue.not_leader`).

Play again keeps the group together as it keeps the players who choose it (the instance waits
again with them); a member back to the lobby stays in the group, and the hub sends it to the
lobby where the most members of its group are (`POST /v1/network/lobby`).

## Game Night

A Game Night (La Soirée) is the tournament of a group, which its leader starts with one command,
`/night` (or `/soiree`), in a lobby; then it runs alone. The hub keeps it with the group
(`hub/src/network/nights.rs`, table `network_nights`), and moves it on each time a server of the
network tells who is connected (every 2 s, the poll of the groups): neither the kit nor the packs
see it.

| Stage | What happens | Ends |
|---|---|---|
| Moving | The hub places the group in an instance of the game (a waiting one with room for all, or a new one), each member by its move, the leader too, as the queue of a group does; a member in a round or offline stays behind | once placed; given up after 2 minutes |
| Playing | The group plays a round there | with the round's results (`POST /v1/network/results`); placed again when none of the group is there after 45 s, twice, then given up |
| Results | The round's own results show for 8 s | then the vote, or the finale after the fifth game |
| Vote | The standings and the vote for the next game among three, `/night vote <n>` or a click | after 25 s, 5 s after everyone voted, or at once when everyone online is ready (`/start`); a tie is drawn |
| Finale | The standings and the finale between the first two | after 15 s, or at once when everyone is ready |
| Podium | The winner of the finale wins the night, and wears its crown for 7 days | after 30 s, or when everyone is ready; then the night is over |

**The games.** The first is drawn among the games of the catalogue whose `min_players` and
`max_players` take the group's size (members online), Firebrand aside; each vote offers three of
them, those not played yet first. Five games are played, then the finale: Firebrand
(`firebrand`), or, while it is not in the catalogue, the first duel of `floor`, `wall`, `replica`,
or else any game for two. Only the two finalists go to the finale; the others wait in the lobby.
A game an admin turned off (`enabled = false`) is never drawn, voted on or played as the finale.

**The points.** The members of the group who played the round are ranked by their placements
among them (a tie shares its rank; strangers in the same instance are left out): 100 points for
the first, 50 for the last, those between spread evenly, times the multiplier of the game, ×1
for the first two, ×1.5 for the next two, ×2 for the fifth. A game given up gives nothing. The
two first of the standings play the finale (a tie for the second place is drawn); its best
placed finalist wins the night. A finale that cannot be played (a finalist offline, no duel)
crowns the first of the standings.

**What the players see.** The presence answers each member with the night as it sees it
(`PartyPlayer::night`), and its server sends it to the client (`ServerToClientMessage::GameNight`)
when it changed, each second while the standings show. The client shows the standings
(`client/src/ui/menus/game_night.rs`) in the style of the round's results, which they take the
place of: the members by points in their colours (the kit's `COLOURS`, the leader Braise), the
points of the last game, the vote's three buttons with their votes and what the next game is
worth, or the finale and its two players, or the podium, then the countdown and Ready. In a
night, the results of a round have no Play again, and `/again` is refused
(`game_night.no_again`); `/start` in the standings goes to the hub. The lines of what happens
(`game_night.*` of `data/lang/*.ron`) are the group's notices. The crown (`network_crowns`) shows
as ♛ before the winner's name in the chat and in the group's panel.

A member who drops leaves the night to the others; one who comes back, or joins the group, plays
on with no points yet; leadership passes as in a group. `/night stop` ends it (the leader).

## Progression

The players of the network progress, and nothing is bought: the hub counts it all from the
results of the rounds (`hub/src/network/progression.rs`, `hub/README.md`), the server hands it to
its clients (`server/src/network/progression.rs`), and the packs only report what they saw.

**The Braise level.** Each round gives experience: 20 for taking part, up to 20 for the placement
(all of it for the first, none for the last, among 2 players or more), 10 for a finish, 30 for a
win. A daily challenge done gives 60 and 10 shards, the duo challenge of the week 150 and 30
shards, a Game Night 75 to its players and 75 more to its winner. The curve is gentle
(`rustcraft_protocol::progression`): 100 experience to level 2, each level 25 more than the one
before, and 500 a level from level 17: level 10 is about 20 evenings of a few rounds.

**Shards** are the coins of the network, credited by the catalogue's rewards; the results show
them roll in, the profile their balance. They buy looks in the Workshop, below.

**Trophies.** Each game has three, bronze, silver and gold, the Game Night three, and the network
its own (a first round, six different games played, levels 10 and 25, a duo challenge done, 100
rounds). They are data in the hub, keyed by game, so that a new game adds its three there; most
read a stat of the round, which the game reports with `Game::stats` (`report-stats` of the mod
API, `docs/MODS.md`): Replica's `perfect` copies, The Wall's `walls`, Firebrand's `flawless`
win, Collapse's `rounds_won`, The Cage's `kills` (the players it put out), The Pass's `goals`
(its `kills` too), Bed Wars' `kills` (5 in a round for its silver; `final_kills` and `beds`
too, which its weekly challenge `bedwars_beds` counts); The Front's are its wins. The thresholds are a first guess, to tune.

**Challenges.** Each player has three of the day, drawn from a pool (play, win, play different
games, play a drawn game, a stat of a game), the same all day (UTC), and two members of a group
share one of the week (rounds together, different games together, each winning, both finishing
The Maze). They count the rounds since the day or the week began.

**What the players see.** The level shows before each name, `♦7`, on the name plates and in the
group's panel. The results of a round show the level and its bar filling from the experience
before the round to the one after, with a flourish and a sound at each level passed, where the
experience came from, and a toast for each trophy unlocked and challenge done; the shards count
up beside them. The profile (key J, or `/profile`, on the network only) shows the level, the
shards, the rounds and wins, the crown, the challenges, the track of the season, the trophies by
game and the records by game (`client/src/ui/menus/profile.rs`).

The Carnet des rivalités is in "The Hall of Records".

**Seasons** climb on the same experience: a free track of thirty tiers, and a featured mode each
week whose rounds give it twice, in "Seasons".

## The Workshop

The Workshop (L'Atelier) sells cosmetics for shards: looks only, nothing that changes a round,
and nothing drawn at random. Its catalogue is data shared by the hub, the server and the client
(`rustcraft_protocol::cosmetics::COSMETICS`): each cosmetic has an id (its name and description
are the keys `cosmetic.<id>` and `cosmetic.<id>.desc` of `data/lang/*.ron`), a kind, how it is
had (its price in shards, or the Braise level, the trophy or the tier of a season's track that
earns it), and two colours.

| Kind | What it is | The first catalogue |
|---|---|---|
| Trail | motes left behind a player who moves | Embers, Frost (150 shards), Ash (level 5), Gilded Steps (trophy `six_games`) |
| Aura | motes that wind round a player as they rise, and burst when it wins a round (first of the results) | Hearth, Rime (300), Crowned (trophy `night_won`) |
| Feather | the colour of the fletching of the arrows it shoots, with a faint trail while they fly | Ember, Frost (80), Gold (trophy `firebrand_win`) |
| Title | a word under its name, in its colour | Duelist (60), Keeper of the Flame (150), Spark (level 2), Architect (trophy `replica_perfect`), Reveler (trophy `night_played`), Legend (level 25) |

Season 1's track adds six earned at its tiers ("Seasons"): Stoker, Cinder Feathers, First Sparks,
Twin Flames, Aurora and First Flame.

A player wears one of each kind at most. The hub keeps what each account bought and wears
(`hub/src/network/workshop.rs`); those earned are owned as soon as their level or trophy is,
never stored. The **Style level** is 1 and one more for each cosmetic owned
(`cosmetics::style_level`): the profile shows it, with the title worn.

`/workshop` (for every player of the network) opens the screen (`client/src/ui/menus/workshop.rs`):
the shards and the Style at the top, a tab by kind, a card by cosmetic with its price, what earns
it, or that it is owned or worn. The cosmetic chosen is tried on the mannequin, a model in the
player's skin turning in its picture, its trail streaming off it, its aura rising, its feathers on
an arrow beside it; the button under it buys it (`/workshop buy <id>`), wears it (`equip <id>`) or
takes it off (`unequip <kind>`). The hub's answer shows the screen again, with the reason of a
refusal (too few shards...), told in the chat too. In the lobby, the Artisan (a shepherd) behind
the counter of the Workshop opens it on a right click (`network::open_screen`).

What each player wears comes to the servers with the presence of the groups, every 2 s
(`looks`), and at once to the player who changed it; each server sends its clients what its
players wear (`ServerToClientMessage::PlayerLooks`) when it changed. The clients draw it
(`client/src/player/cosmetics.rs`): the motes are small glowing cubes, the trail one every 0.3
block walked, the aura one every 0.1 s, a burst of 40 when the results of a round name its
wearer first; the server names the shooter of each arrow (`ServerMob::owner`), whose feathers
the arrow wears; the title is a second line of the name plate.

## The Hall of Records

The Hall of Records (Le Hall des Records), north-west of the Heart, shows who holds the
records of the network. The record of a game is its shortest time, or else its best score, or
else its most wins, read from the bests of every account (`network_stats`); the hub answers them
with the players crowned by a Game Night, the last crowned first, three at most
(`GET /v1/network/hall`, `hub/src/network/hall.rs`).

The lobby lays a plinth for each game in two rows (five and four) facing the aisle, and a plinth of gold
for the last crowned at its west end, and tells the server where they are
(`network::set_hall`, `common::hall_plinths`). The server asks the hub at once and every minute
after, and sends its clients the statues (`ServerToClientMessage::Figures`): each holder stands
still on its plinth in the skin of the game it wore in its last round (kept by the hub with its
results; an imported skin is too large, and its statue wears the default), a crown of gold on the
head of the crowned. The statue looked at, within 9 blocks, says its holder's name and record
over it (`client/src/player/figures.rs`). A plinth whose game has no record yet stays bare.

The Archivist (a librarian) at the entrance of the Hall opens the profile on its **Carnet des
rivalités** (`network::open_screen(p, "rivals")`), the fourth tab of the profile, which `/profile`
shows too. For each player met in a round, up to 8, those met most first: the rounds together,
those won (placed better) and lost (placed worse), the streak running (two or more), the **bête
noire** (the one lost to most, past what was won against it), and the bests of both in each game
both played. It is read from the results of the rounds played together (`network_results` of the
same run); nothing more is stored.

Replaying the ghosts of the records from the Hall is not built: the ghosts are runs of a course
of a game instance (`ghosts` of the mod API), and the lobby has no course to play them on.

## Whims of the week

Each week of UTC, from its Monday, one whim (Caprice de la semaine) changes the rules of the games
it plays in: new for almost nothing, and fun at two.

| Whim | Id | What it does | Its games |
|---|---|---|---|
| Pitch-Black Night (Nuit Noire) | `night` | the round is played at midnight, from its intro; the next round without it is played in the morning again | Collapse, The Maze, The Cage, Firebrand, The Front, The Pass, Bed Wars |
| Light Feet (Pieds Légers) | `swift` | every participant runs faster (Swiftness II) from the start, and again after each respawn | Collapse, The Cage, Replica, The Wall, Firebrand, The Front, The Pass, The Descent, Bed Wars |
| Great Leaps (Grands Bonds) | `leap` | every participant jumps higher (Jump Boost II), likewise | Collapse, The Cage, Replica, Firebrand, The Front, The Pass, The Descent, Bed Wars |

The Maze takes only the night: its records are times, which faster feet or higher jumps over its
walls would spoil. Replica builds by its colours, which the night hides; The Wall's holes come too
fast to see in the dark, and its walls would be jumped over. Rail Rush and Trapline take none:
their riders sit in minecarts and their runners race the clock, and both are read by the colours
of their signals and lights, which the night hides (great leaps would also clear Trapline's flames
and pits). The Descent's rooms are closed under its camp, where the night does not reach.

The hub names it (`hub/src/network/whims.rs`): the whims turn in the order of `WHIMS`, by the
number of the week, so every player sees the same one in the same week, and a whim names only the
games of the catalogue it plays in. An admin may force another whim on a week, or none, on the
web admin's Official server page (`[[whims]]` of the network's configuration); a server reads it
when it starts, so a whim changed mid-week reaches the instances started after it. It reaches the servers of the network in the config of their
realm (`RealmConfig::whim`, asked again every minute), and their mods with `network::whim()`
(`docs/MODS.md`).

The kit plays it (`rustcraft_minigame_kit::whim`): when the round begins, it takes the whim if it
plays in its game (`Host::whim`), adds its rule after the game's three on the intro card
(`whim.<id>.rule`), makes the night fall, gives each participant its effect at the start and
again at each respawn, and takes the effects away when the round ends. A game has nothing to do;
a whim the kit does not know plays nowhere, and a mod reloaded in a round forgets it until the
next. The lobby announces it: in the chat of every arrival (`lobby.whim`), by the board of the
Heart (`lobby.place.board_whim`), and on the card of each mode it plays in.

A new whim is an entry of `WHIMS`, its effect in `Whim` of the kit and its icon in `whim_rule` of
the lobby, and its keys `whim.<id>.name` and `whim.<id>.rule`. Tested by the hub's unit tests (the
turn of the weeks, the games of the catalogue) and its `network` tests (the config of the
network's realms), the kit's (`a_whim_of_the_week_...`, `a_night_of_the_week_...`), and
`server/tests/session.rs` (`..._whim_...`: the mods read the whim of the last config, the lobby
tells it).

## Playing with a friend

A short guide for two players, as the network plays at two.

**Getting there.** Log in to a hub account (the name button of the main menu), then open
Multiplayer: the *Official server* is the first card of the Servers tab. You arrive in Le
Brasier, on the gold block of the Heart. Your friend does the same. The jump pads take you to
the islets of the modes and back.

**Grouping up.** One of you types `/party invite <name>`, the other `/party accept`. The inviter
leads; the group's panel shows at the top left in the lobby. When the leader walks through a
portal (or types `/play <game>`), both go to the same game; in its waiting room, `/start` from
both of you skips the countdown. The results offer Play again, which keeps you together; back
in the lobby, you stay grouped.

**A Game Night.** The leader right-clicks the host of the stage by the spawn (or types `/night`): five games
drawn for two, a vote between three after each (`/night vote <n>` or a click), then a finale of
Firebrand between the first two, and the winner wears the crown for a week. `/night stop` ends it.

**The profile.** Press J (or type `/profile`) anywhere on the network: your level, shards, the
daily challenges and the duo challenge of the week you share with your friend, the trophies and
the records of each game, and the Season tab: the free track and the mode on the poster. A right click on the host of an islet shows its mode's card and your
best there.

**Each mode at two.**

| Mode | At two |
|---|---|
| Replica (Réplique) | Five models, each copied on your own pad against the clock; a perfect copy earns a bonus for the time left, the best total wins. |
| The Wall (Le Mur) | Side by side on a narrow platform as the walls sweep it; the last one standing takes the round, two rounds win. |
| Firebrand (Brûlot) | Braise against Givre across a line of void, one arrow at a time from the gold pad, one hit is out; first to 3 rounds. |
| Collapse (Effondrement) | Three rounds on floors of snow that crumble under your feet, each with a hazard and a modifier; a point a second up, 30 to the last one standing. |
| The Front (Le Front) | One against one, best of three rounds of 3 minutes: paint the ground with your ball, which only knocks the other back; the last 30 s count double. |
| The Maze (Le Dédale) | Both race the month's layout at once, each against the other's best ghost; the faster finisher wins. |
| The Pass (La Passe) | Build a bridge of wool across the void and drop into the other's goal, sword and bow in hand; first to 5 goals. |
| The Cage (La Cage) | A duel, best of 7 rounds: pick a kit on a pedestal, then knock the other off the floor, or hold the gold centre for 8 s. |
| Rail Rush | Each circuit in two heats: one rides while the other watches, then the other rides against the first one's ghost; the faster takes the circuit, two circuits win. |
| Trapline (Traquenard) | Four heats, the roles swapping each heat: one runs the corridor of traps with a dash and a ward, the other fires its deck at the plates from the catwalk; the lower total time wins, a sudden death when close. |
| The Descent (La Descente) | Together against the Abyss: go down level by level, revive each other at the brazier for half the loot, and climb back with it before the ember dies. |
| Bed Wars (Guerre des lits) | Base against base over the void: buy at your shopkeeper with the iron and gold of your forge, bridge to the other bed and break it, then finish them before they finish you. |

## Seasons

A season of the network lasts six weeks of UTC, from the Monday the hub is told: the network's
configuration (kept by the hub in versions, first read from `hub/network.example.toml` or its
`network.toml`, then planned on the web admin's Official server page) lists them in `[[seasons]]`, each
with its `number` and its `start`, a Monday written `"2026-12-07"`; one begins once the one
before is over. **Season 1** runs from Monday 7 December 2026 to Sunday 17 January 2027: the
Monday after it was built, so that its first week is whole and every player starts it together
(until then the profile says when it begins). A catalogue without seasons has none, and nothing
of them shows.

| Part | What it is |
|---|---|
| The free track | 30 tiers of 200 experience each (`rustcraft_protocol::season`), climbed by all the experience the rounds give while the season runs (their own, the featured mode's, the challenges'), nothing to buy. Each tier gives 10 shards, with the coins of the round that reached it; every fifth a cosmetic of the Workshop too, earned (below). About 6000 experience in all: some 18 evenings of a pair, three a week, before the featured mode's |
| The featured mode | each week one game of the catalogue is on the poster, and its rounds give their experience twice (a line `progress.xp.featured` as large as the round's own, before the challenges). The games take their turns in the catalogue's order, six a season: Season 1 puts Collapse, The Maze, The Cage, Replica, The Wall and Firebrand on the poster, Season 2 the next six, then round again, so that a small public plays the same mode together that week. A game an admin turned off gives its week to the next game on, and the other weeks keep theirs |

The cosmetics of Season 1's track, which a player owns as soon as it reaches their tier, for
good:

| Tier | Cosmetic |
|---|---|
| 5 | the title Stoker (Tisonnier) |
| 10 | Cinder Feathers (Plumes d'escarbille), smouldering fletching |
| 15 | the trail First Sparks (Premières étincelles), gold and ember |
| 20 | the aura Twin Flames (Flammes jumelles), ember and frost, for a pair |
| 25 | the trail Aurora (Aurore), frost and violet |
| 30 | the title First Flame (Première Flamme) |

The hub counts it (`hub/src/network/seasons.rs`): the experience of each account in each season
(`network_seasons`), added where `credit_round` adds the level's, which the round's progress
tells (`RoundProgress::season`); the profile tells the season as it stands (`SeasonStanding`:
the one running, else the last one over, else the next one). The week of the season running goes
to the servers of the network with the whim, in the config of their realm
(`RealmConfig::season`), and their mods read it with `network::season()` (`docs/MODS.md`). A
Game Night's own experience (`credit_night`) does not climb the track; its rounds do.

**What the players see.** The profile (key J) has a tab Season: the season and its week with
the days left (or the days before it begins), the mode on the poster, the tier and its bar, then
the track, a pip by tier lit once reached, every fifth gold, and the cards of its six cosmetics
(`client/src/ui/menus/profile.rs`). The results of a round show the doubled experience as a line
of where it came from, then the tier of the season and its bar, filling with the level's, and a
toast for each cosmetic of the track reached (`round_results.rs`); the shards of the tiers count
up with the round's. The lobby says which mode is on the poster: a line in the chat of every
arrival (`lobby.featured`), the board of the Heart (`lobby.place.board_featured` with the
whim, `board_season` without), and a fifth rule on the card of its islet
(`lobby.card.featured`).

**After the season.** The track freezes: the profile shows it over, as it ended, and the
cosmetics it gave stay; no round climbs it any more and no mode is on the poster, until the next
season begins.

A new season is an entry of `[[seasons]]`, and its six cosmetics in
`rustcraft_protocol::cosmetics` (`Unlock::Season`) with their keys `cosmetic.<id>`. Tested by the
protocol's unit tests (the tiers), the hub's (the weeks, the turn of the featured mode, the
catalogue) and its `network` tests (`a_season_...`: the doubled experience, the shards of the
tiers, the cosmetics, the config, a season over, none), the client's goldens (`profile_season`,
`round_results_season`) and `server/tests/session.rs` (`..._season_...`: the mods read the week,
the lobby tells the featured mode).

## State

The kit's state (`KitState`: phase, roster, standings, whether the results went, the votes of the
waiting and whether the countdown is theirs, the round's number, the choices of Play again, those
leaving, the shards credited, the options of the rules and the series) and the game's
value are saved together by `save-state`, as `postcard`: a reload of the mod (`just mod-dev`)
goes on with the round where it was. The game's value is its state: it must be `Serialize` and
`Deserialize`, and keep in it what it needs across ticks (scores, checkpoints). The players of an
`--ephemeral` server are not saved; only the reload of the mod keeps the round.

## Tests

The kit is tested natively, against a fake `Host`: `just check` runs
`cargo test --manifest-path crates/minigame-kit/Cargo.toml --target x86_64-unknown-linux-gnu --release`
(in `target/mods/minigame-kit`), as `src/tests.rs` does with each transition of a round. A game
can do the same: put its `Game` in a `MiniGame::new(game)`, and call `player_joined`, `tick`,
`player_died`... with a host of its own that records what it is asked. Only `ctx.host` is faked
there: a hook that calls an import of the SDK itself (`world::set_block`, `rules::set`) cannot
run natively, which is why Collapse keeps its rules of play in `common` and is played
whole in the server instead. In the server, a network pack is tested in `server/tests/` with the
built `.wasm` (`just build-mods <game>`), as `floor_pack.rs` does.
