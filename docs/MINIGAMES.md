# Writing a mini-game

New to the kit? [Write your first mini-game](./tutorials/first-minigame.md) makes one step by
step; this page is the reference: the round, the trait, the context, the bots, and the rules of
each game of the network.

A game of the official network (`floor`, `course`, `arena`, `replica`, `wall`, `pass`, `descent`,
`bedwars`, `skyway`, `skyblock`, `orb`, `bombercraft`, `chambers`, `overload`, `weightless`, `vertigo`, `pit`, `redline`) is a network pack: a
folder of `games/<game>/` whose `mod/` builds a `gameplay.wasm` (and a `worldgen.wasm` for
its map), which a server loads with `--network-pack <game>` (`docs/MODS.md`). Its gameplay is written with
the kit of the mini-games, `crates/minigame-kit/` (`rustcraft-minigame-kit`): the game says what
happens in its round, and the kit runs the rest, from the waiting room to the way back to the
lobby.

## The round

| Phase | What the kit does | Hub phase |
|---|---|---|
| Waiting | Each arrival is healed, fed, emptied, put in the idle mode (Adventure) at `waiting_spawn`, which it respawns at. Once `min_players` are there a countdown of `countdown_secs` runs (titles at 10 and from 5 to 1); it stops (title "not enough players") when a departure leaves too few, and drops to `full_countdown_secs` once `max_players` are there. While bots are in the room it never runs out sooner than `people_wait_secs` (30 s) after the last player came, so that the friends following a player have time to come: the bots fill the room at once and never start a round alone, and a player who comes takes a bot's place and waits again. A participant's `/start` says it is ready, a second one takes it back; everyone is told. Once every player connected is ready (the bots are not asked), and they are at least one per team, and two when `min_players` is two or more (one for a game that can be played alone), the countdown drops to 3 s (`READY_COUNTDOWN_SECS`), even with fewer than `min_players`. An arrival, never ready, puts back the usual rules from the start; a departure counts the votes again. An arrival past `max_players` is sent back to the lobby. | `waiting`, told again at each arrival and departure |
| Intro | The votes are cleared. The teams are dealt in turn, in the order of arrival, the members of a group of the network (`/party`, `players::party`) together in one team (a group bigger than a team over the fewest teams), and told to the server; a game that makes its own teams asks the same of `Ctx::party_teams(players, usual)`, from the teams it deals itself (`crate::parties::deal`). The game is reset (`Game::reset`), told of the intro (`Game::on_intro`, to lay what its camera shows) and the participants are put back at `waiting_spawn`, still in the idle mode, for `intro_secs` (5 s): the intro card shows the game's name (`display_name`), its goal (`intro_goal`) and up to three rules (`intro_rules`), then over its last 3 s the countdown, 3, 2, 1. A participant who leaves now is gone; with none left, the instance waits again. `intro_secs: 0` skips it: the round starts at once. | `playing` |
| Playing | The votes are cleared. The teams are dealt in turn, in the order of arrival, and told to the server (`Host::set_team`, `players::set_team`), whose players of a team do not hurt each other; everyone is healed, fed and emptied, then `Game::on_start` places them. Each tick calls `Game::on_tick`. A death calls `Game::on_death` (by default the player is out). A player who is out, or who arrives now, is a spectator: emptied, in the idle mode, at `spectator_spawn`, which it respawns at. A participant who leaves is out. The round ends when `Game::is_over` says so (asked after each hook), or when no participant is left. | `playing` |
| Ending | `Game::results` gives the standings (a participant it leaves out is put last); they go to the hub once per round (`network::report`, accounts kept for those who left; a player without an account is left out). The results show to each player for `ending_secs` (15 s), with the podium in the chat and in the side panel, and each player is told the shards the hub credited (`report_result`). `/again` chooses to play again, a second one takes it back; `/lobby` leaves. Once every player still there chose, the results close at once. | `ending` |
| Closed | Those who chose to play again stay: the round's number grows, the instance waits again (phase Waiting, hub phase `waiting`), they are participants ready at `waiting_spawn`, and `Game::reset` is called. The others are sent back to the lobby (`network::to_lobby`), asked again every 5 s for a player the hub could not place. When no one chose, everyone goes, and whoever comes is sent back at once. | `ending`, or `waiting` when some stay |

`/lobby`, for every player, sends its author back to the lobby at any time. `/start`, for every
player, is the vote of the waiting; in another phase, or from a spectator, it answers an error.
`/again`, for every player, is the choice of the results; in another phase it answers an error.
The kit's answers are texts of the language files (`minigame.command.*`, made by
`client::lang_line`), which each client writes in its language; so are the packs' own.

The side panel of each player follows the phase: the players, those ready and the countdown while
waiting,
`Game::sidebar` during the round (by default the time, the players left, each team's, and
"Spectating" for a spectator), the first three and the player's place on the podium. A line is a
text of the language files with its arguments, `sidebar::lang("bedwars.sidebar.kills", &["3"])`
(the format of `client::lang_line`: `"\u{1F}key\u{1F}arg0..."`), which each client translates in
its language, an argument that is a key too translated as well (a team's name, `bedwars.team.braise`),
then cuts to 40 characters, its colour tags not counted; any other line is shown as it is. A
column stays aligned in every language when the text pads its parameter, `{1:<10}` (to 10
characters, on the right) or `{3:>4}` (on the left), once translated: the panels of the lobby and
of The Cage do so, each language giving its columns their widths. The kit
writes every line of its own panels so, and the packs of the network too (their `common`, which
has no kit, writes the same format with a `lang` of its own). The panel is cut to 15 lines, a plain
line to 40 characters, and sent only when it changed. The kit's lines of the chat are texts of the
language files as well (`Host::tell_lang`, `Ctx::tell_all_lang` for every connected player). While waiting, each participant is also
sent its waiting room (`Host::set_waiting_room`, `client::set_waiting_room`): the game's name,
the players and whether each is ready, whether it is, and the seconds of the countdown once it
runs; the client shows it in place of the side panel, with a Ready button (`/start`, also a key,
G by default) and a Back to lobby one (`/lobby`, also a key, L by default, which works on the
results too), and the pause menu has both (all the keys: "The keys of the screens", below). It is sent only
when it changed, and taken away when the round starts.

**The options of the rules.** The waiting room also shows the options of the rules
(`Host::set_waiting_room_options`, `client::set_waiting_room_options`), each with its value now,
under the players: Match, which every game has unless it says it has no series
(`minigame.option.match`: a single game, the best of 3 or the best of 5; `Game::has_series`
false, as Bed Wars, whose round lasts up to 13 minutes, leaves it out and plays single games
only), then the game's own (`Game::options`, `GameOption`s: an id, a label and choices, each a
key of the language files, and a default). An option may change the settings of the round
(`Game::settings_with`, given the choices, read with `options::choice`): Bed Wars takes 8
players at most one per team, 16 two or four per team, 12 three per team. The arrivals past
that maximum, the countdown, the bots and the side panel follow it, and a choice whose maximum
is below the players waiting (the bots aside, which make room) is refused
(`minigame.command.too_many`). The hub is told the
maximum with each phase (`network::set_phase_max`), at once when a choice changes it: its queue,
the moves of a Game Night and the joins of a friend send no more players there than the lower of
it and the catalogue's `max_players`, and a player or a group it leaves no room for goes to
another instance, or to a new one, which takes the catalogue's until a choice lowers it. A
player who gets in all the same (a choice made while on the way) is sent back to the lobby, as
any arrival past the maximum. A click on one, its key (Y, U, I, K and
H by default for the first five, in Controls), or `/option <id> [choice]`, from any participant
gives it its next choice (or that one): everyone is
told who changed what (`minigame.option.changed`), and the votes are taken back, the rules having
changed under them. The options are locked once the intro begins (`/option` answers an error);
a spectator cannot change them. They are kept for the next game after Play again, and a game
reads them with `ctx.option(id)` (the id of the choice), in `on_start`. In a Game Night each game
is a single one with its usual rules: the server refuses `/option` (`game_night.no_options`).

**The keys of the screens.** Every button the game shows on a server has a key, written on it
("[G] Ready"), so that nothing needs the chat or the mouse. The scheme, the same everywhere:

| Key | Does |
|---|---|
| G (Ready / main button, rebindable) | the main button of the screen: Ready or Not ready in the waiting room, Play again on the results, Ready between the games of a Game Night, the button of the cosmetic tried in the Workshop (buy, wear, take off), Respawn on the death screen |
| L (Back to lobby, rebindable) | Back to lobby, in the waiting room and on the results; on the death screen, the way out of the server (Disconnect) |
| Y, U, I, K, H (Rule option 1 to 5, rebindable) | the next choice of the first to the fifth option of the rules (Match and up to four of the game's own, `Game::options`: give a game no more, so that each has its key; the protocol takes 8, the last three by a click only) |
| 1 to 9, 0, -, = | the first twelve offers of the tab shown in a shop (`client::set_shop`), the first twelve cosmetics of the tab in the Workshop, the options of the vote of a Game Night (1 to 3); past the twelfth, Tab or the arrows then Enter |
| Left, Right | the tab before or after, in a shop, the Workshop, the profile and Progress, wherever the focus is |
| N, B (Spectate: next / previous player, rebindable) | the next or the previous view of a spectator, as a left or a right click |
| Escape | closes a shop or a screen: its Back button says "[Esc] Back" |

Every screen and its buttons, with their keys:

| Screen | Button | Key |
|---|---|---|
| Waiting room (side panel) | Ready / Not ready | G |
| | Back to lobby | L |
| | each option of the rules, the first five | Y, U, I, K, H |
| Results of a round | Play again | G |
| | Back to lobby | L |
| Game Night (between the games) | the three games of the vote | 1, 2, 3 |
| | Ready | G |
| Shop of a mod (Bed Wars: the item shop's Quick buy and other tabs, the keeper of the upgrades' upgrades and traps) | each offer of the tab shown | 1 to 9, 0, -, = |
| | the tabs | Left, Right |
| | (closes) | Escape |
| Workshop (the Artisan) | each cosmetic of the tab | 1 to 9, 0, -, = |
| | Buy / Wear / Take off, under the cosmetic tried | G |
| | the tabs | Left, Right |
| | Back | Escape |
| Profile (J, or a host of the lobby: overview, season, daily challenges, trophies, Hall of Records, rivals) | the tabs | Left, Right |
| | Back | Escape (J too) |
| Progress (from the pause menu: achievements, statistics) | the tabs | Left, Right |
| | Back | Escape |
| Death screen | Respawn | G |
| | Disconnect (on a server; Save and quit in a world takes a click or Enter, never a key by mistake) | L |
| Spectating (the line at the bottom) | next / previous player (clicks on the world) | N / B |

The intro card, the bar at the top, the shots of the camera and the hosts of the lobby (clicked
in the world, not on a screen) have no button. The pause menu and Settings are menus: Tab or the
arrows walk their buttons and Enter presses them.

The keys of the waiting room and of the spectator work during gameplay; the digits and the arrows
only on a screen open, which takes them from the hotbar and the movement. None of them works while
the chat has the focus: its letters are typed. **The chat stays open**: a click on any button of
these screens, a screen that opens by itself and takes the focus (the results, the Game Night, the
death screen) and a screen that closes leave it open with what it holds (the field takes the focus
back from a button, `keep_the_chat_open_on_focus_lost`; a screen going away releases only its own
focus, `widgets::focus::release_focus`). It closes on Escape, on Enter, or on a click on the world.
It opens (T, or `/`) over the screens that leave the game going (`ChatOpensOver`: the results, the
Game Night, a shop, the Workshop, the profile), to answer the others while they show. The keys are
those of the client (`client/src/input/data.rs`, `GameAction`; the row of the digits is
`hud::hotbar::SCREEN_KEYS`), not of the mods: a mod that shows a shop or options gets them with
nothing to declare.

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
whose players wait out a part of the round says they are not in play meanwhile: The Cage
those out of the current round in the gallery, The Wall those out, The Maze its
finishers, The Descent
a fallen player waiting in the cairn, Bed Wars a player waiting 5 s in the gallery to come back.

**Staging.** While the intro card shows, the camera of every connected player leaves its eyes for
the game's shot (`Game::intro_shot`): by default half a turn about the stage
(`Settings::stage`, the middle of the play area, and `stage_radius`, how far its sides are), from
a quarter past its sides and above them; The Maze flies from checkpoint to checkpoint of the
month's layout (those near the box alone, whose ground the players have); none leaves the players their eyes. At the end, a winner connected is turned about for
`winners_secs` (3 s; 0 for none), its name under it, before the results show: they take the
rest of `ending_secs`, whose countdown counts the whole of it. The screen is in bands meanwhile;
the jump key skips a shot, the results at once. The body stays where it is and still moves.
A game may replay the decisive moment first (`Settings::replay_secs`, 0 by default; 3 in The
Cage, Collapse, The Wall, Bombercraft and Bed Wars), at the end of every round, those of a series
too: the kit keeps the moment of each death, and at the end names a window of the round's ticks
to every client (`Host::set_replay`, `ServerToClientMessage::Replay`): the last death and a second
after it, with the one who died and its killer first, when it came at most 2 s before the end
(`MOMENT_FRESH_TICKS`), else the last seconds with the winners first. Each client plays the
window again from what it received and applied in it (`client/src/replay`): the same messages,
in the same order, through the code that applied them in the game, at half speed
(`REPLAY_SPEED`), over the world as it was at the start of the window, its blocks set back and
changed again as they were. So a replay shows everything the game showed: the players with what
they held, their armour, their poses (a roll, a guard, a bow drawn), their health and their
deaths, the mobs, the projectiles, the dropped items, the TNT, the blocks; and the player of the
client as the others saw it. A panel shows each player's hearts at the moment shown, and the
camera follows a player from behind or through its eyes. It plays [`REPLAY_PASSES`] times, or
less once every human connected said they saw enough (`/replayed`, the key of `ToggleReady`);
the turn about the winners follows it. Once it ends, everyone sees the world as it is again, and
what came meanwhile. A player can save it (`<game folder>/replays/`) and watch it again from the
Replays screen of the main menu. A game that records its players itself keeps it 0: The Maze
(its ghosts of a best run stay ghosts), and The Pass, which replays each goal itself
(`ghosts::play_replay`). Replica keeps it 0, as its rounds are decided by the copies scored, not
by a moment of the players, and The Descent too.

`Game::hud` makes the bar: by default the clock of the round, each participant when they are 6 or
fewer (else how many are left), and with teams how many are left of each. A player's colour is
`Ctx::colour_of` (the kit's `COLOURS`, in the order of arrival, or of its team); its texts may be
keys of `assets/lang/*.ron`, as the labels, stats, goal and rules (`rule(icon, key)`).

**The end of the server.** A mod cannot stop its server: once everyone is back in the lobby the
instance is empty, in phase `ending`, and the hub stops it after its idle timeout
(`hub/src/realms/monitor.rs`, 10 minutes), as a hosted world. The hub sends no one to it
meanwhile, but it holds a place of `--network-max-running` until then.

## A game

The worked example is Collapse (once Breaking Ground), `games/floor/`: its `common` holds
the map, the spawns and the rules of play (tested natively), its `worldgen` lays the map in a void
world, its `gameplay` is the `Game`, and `server/tests/floor_pack.rs` plays whole games of it with
a hub of the tests. Its first core was one round of crumbling floors; the game
itself (below, "Collapse") plays three rounds, each with a hazard and a modifier.

A game where a death only ends a round is The Cage, `games/arena/`
(`server/tests/arena_pack.rs`): its `on_death` puts the player out of the round and brings it back
at once where it respawns (`Host::respawn`, `players::respawn`), and its `on_respawn` sends it to
the gallery with nothing in hand, to watch the end of the round. The shield's chestplate is worn
(`Host::equip`, `players::equip`); a host that cannot respawn or equip (the default methods of
`Host` return false) leaves the respawn to the click and the chestplate in the inventory.

Its sketch, one round of crumbling floors, is built step by step in
[Write your first mini-game](./tutorials/first-minigame.md).

`MiniGame<G>` implements `Gameplay`: its `init` registers `on_players`, `on_network`, a tick each
tick, `/lobby` and `/start`, then calls `Game::setup`, where the game registers what else it needs
(`on_blocks`, its commands) and sets the world's rules. A game that needs a hook the kit does not
pass on writes its own `Gameplay` around a `MiniGame<G>` field and calls its methods
(`player_joined`, `tick`...) with `&mut ModHost`.

### The trait

| Item | When | Default |
|---|---|---|
| `setup(reg)` | once, in `init` | required |
| `settings()` | when the kit is made, after a reload and at each change of an option | required |
| `options()` | when the kit is made and after a reload: the options of the rules chosen in the waiting room, after Match (above, "The options of the rules") | none |
| `has_series()` | likewise: whether the waiting room offers Match; false plays single games only | true |
| `settings_with(settings, choices)` | after `settings()`: the settings with what the options chosen change (the players at most) | `settings` unchanged |
| `on_intro(ctx)` | the intro begins (`intro_secs > 0`), before its first shot: teams made, players held at the waiting spawn; lay what the camera shows (the Skyway lays the month's course) | nothing |
| `on_start(ctx)` | the round starts: teams made, players reset at the waiting spawn | required |
| `on_tick(ctx)` | each tick of the round | nothing |
| `on_death(ctx, player, killer)` | a participant not out died | `ctx.eliminate(player)` |
| `on_respawn(ctx, player)` | a participant not out respawned | nothing |
| `on_leave(ctx, player)` | a participant left during the round (already out) | nothing |
| `return_point(ctx, player)` | a participant in play used the compass of return (below); `None` leaves it where it is | the waiting spawn |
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
| `has_bots()` | when the kit is made: whether the waiting room offers the option Bots (below, "Bots") | false |
| `bot_tick(ctx, bot)` | each tick of the round, for each bot not out and alive, after `on_tick`: its orders (`ctx.host.order_bot`) | nothing |

`Settings::new(title, min, max, spawn)` (the title, the game's name, may be a key of the language
files, as `replica.name`: the client translates the titles of the side panel and of the waiting
room) gives a countdown of 20 s (5 s once full, 3 s once
everyone is ready), an intro of 5 s, results of 15 s, no teams, and waiting and watching at `spawn` in Adventure; its fields change the rest
(`teams: vec!["Red".into(), "Blue".into()]`, `spectator_spawn`, `idle_mode`, `intro_secs`,
`ending_secs`, `stage` and `stage_radius`, the place the intro's shot turns about, `winners_secs`,
`replay_secs`). `display_name` (by default the title), `intro_goal` and `intro_rules` are the
card's, keys of `assets/lang/*.ron` or plain text; each pack sets its own in English and French.

**The compass of return.** `return_compass`, opt-in (`Some(item("compass"))`), gives every
participant in play a compass in the last slot of its hotbar (`RETURN_COMPASS_SLOT`, 8) for as
long as the round plays: at the start, after the game's `on_start`, with a line in the chat
(`minigame.compass.help`), then at every tick to whoever has none (a death and its respawn, an
inventory the game emptied, a compass dropped), a spare picked up being taken away; those out
have none, and the results take them all. A right click with it takes its player to
`Game::return_point` (`minigame.compass.returned` over its hotbar), once every
`RETURN_COMPASS_COOLDOWN_TICKS` (5 s, the gauge of its item; `minigame.compass.wait` meanwhile):
for a player stuck somewhere. It is for the games where a player can be stuck and where going
back gives nothing: Replica has it, not the races (the time it would save), the fights nor The
Wall (an escape). The engine cannot lock a slot of the hotbar: the compass can be moved or
dropped, and comes back the next tick. A game that writes its own `Gameplay` around the kit
registers the item (`reg.on_use_item`) and passes its clicks to `MiniGame::use_item`.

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
`select_slot`, `count_item`, `take_item`, `look`, `play_sound_for`, `fill`, `copy`,
`string_zipline`, `recharge_moves`, `portals` and `clear_portals` (the portals of a player's portal gun), and the texts of the language files `tell_lang`, `show_title_lang`,
`action_bar_lang`. A game that hands out items of its own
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

The texts the kit shows as titles are keys of `assets/lang/*.ron` (`minigame.*`); its chat lines
and its side panel are in English, as the server's other messages.

## Bots

A player alone, or a few friends, can fill a round with bots: the option **Bots** of the
waiting room (`minigame.option.bots`, `/option bots off|min|max` or the operators' `/seats
off|min|max`, shown after Match and the
game's own options, `max` by default) asks for none, enough to start (`min`: `min_players`, at
least two and one per team) or a full round (`max`, "Fill the game"), the players counted first:
a player alone in a waiting room finds a full round, and a player who comes takes a bot's place. Only a game that
moves its bots offers it (`Game::has_bots`).

**What a bot is.** A player of the server that no one plays (`server/src/bots.rs`, the
interface `bots` of the mod API, `docs/MODS.md`): a `Player` of the world with a name (`Bot Ada`),
a skin of the game, health, an inventory, a team and a game mode, under the rules of every player,
so that the game's code treats it as any participant: `teleport`, `give_item`, `equip`,
`set_team`, `respawn`, the blows, the deaths and the respawns, the blocks it breaks and places
(the hooks get them) are a player's. The clients see it join and move as a player. It is kept out
of the lobby of the server (the connected clients): nothing is sent to it (no message of the mod
spends the tick's quota on it), it has no account, no file, and holds no place on the hub. It is
moved by orders (`bots::Orders`, `Host::order_bot`), kept until the next: a `goal` its feet walk
to along a way the server searches with the pathfinding of the mobs (`mob::path`: a step of a
block jumped, a drop of three at most), or straight at it (`direct`, for a course of jumps:
`bot_ai::leap` jumps at the edges), `sprint`, `attack` (a player struck once within 3 blocks,
walked to without a goal, a step back when it stands in it), `strike` (the button held at `look_at`, within 3 blocks: a mob
there is struck), `mine` (a block broken, the button held within 4.5 blocks), `place`
(a cell filled with the block in its hand, aimed against a solid block next to it, the button
pressed only once the ray of its camera puts the block there, and sneaking, so that a bed or a
chest aimed at is not used), `look_at`, `facing` (a free look, yaw and pitch),
`jump`, `sneak`, `slide` (the key of the slide and roll), `use_item` (the right button at
`look_at`), `use_accessory` and `slot` (the slot of the hotbar it holds). Each tick the server
makes of them the input a client would send, which the simulation of the players runs with
theirs: a bot moves, falls, strikes, breaks and lays blocks exactly as a player, and cannot do
what a player cannot. Between the orders and the input stands a hand like a person's (its
style, `bots.set-style`, an average player's by default): a change of mind takes effect after a
reaction time (about 260 ms), the camera turns at a bounded speed, goes past its target and
corrects, aims a little beside a new target at first and never stands quite still, the keys go
down unevenly, an idle bot looks around, hops, crouches or scrolls its hotbar, and a dead one
respawns after one to three seconds and a half; the exact style (`bots::exact()`) keeps none of
it. `Host::bot_status` says whether it `arrived`, is `stuck` (it jumps and searches its way
again) or found `no_path`. A bot may speak (`bots.say`, a line of the chat as a player's), and a
mod hears the chat (`registry.on-chat`, the export `chat`) to make its bots answer. A habitant
(`bots.spawn-habitant`) is a bot with an account's name and no `Bot ` prefix, a level and a
title over its head, that joins and leaves in the chat and shows in `/list`: a player cannot
tell it from another; it is a bot still to the rules (no account, no reward). On the official
network the kit's bots are habitants (below). Why a player of the server and not a mob with a skin: every rule of
every game (teams, blows, knock back, placing in build zones, the void, the replays and the
ghosts, the camera of the spectators) already holds for the players, and none would for a mob.

**In the kit.** While the players wait, the kit keeps as many bots as the option asks, none while
no player is there, each a participant at `waiting_spawn` (its `Member::bot` set, its account
none), never asked whether it is ready: the players' `/start` alone gives the countdown of 3 s, and the
usual countdown runs once the bots make `min_players`, never shorter than `people_wait_secs` after
the last player came. A player who comes to a waiting room full of bots takes the place of one. The teams are dealt to the bots as to the players. During the round the kit calls
`Game::bot_tick(ctx, bot)` each tick, after `on_tick`, for each bot not out and alive, and stands
still the others. The results leave the bots out of the hub (no account: no shards, no
experience, no stats); they show on the podium as any player. A bot is taken away where a player
would be sent to the lobby, at the end of the results or of the series (it stays from one game of
a series to the next), never sent to the hub; the next waiting fills the round again. A round
whose last player left takes its bots away, and ends.

**Habitants.** On the official network (`Host::habitants`: `network::instance` is some, the bench
aside) the bots are habitants (`docs/reference/architecture/habitants.md`, In the mini-games): personas of
`rustcraft-habitants` online now, under their own names, with their skin and level. They come to
the waiting room all at once, the tick after a person, so that the round is full at once, say they are ready in their time (soon once every
person is), choose to play again on the results or leave after their losses, feel their rounds,
are set to the people's level between rounds, and talk in the chat (the kit relays the hook
`chat`). The waiting room shows the option Bots there too: a player can always play without bots
(`/option bots off`); the operators, and the server's tests of the network packs, also set it with
`/seats off|min|max` (`kit::SEATS`), an operator's shorthand of every game of the kit. Off the network, the bots stay the kit's own. The hub's policy has the last word
(`Host::habitants_policy`, `docs/reference/architecture/habitants.md`, The hub): no persona it excludes is drawn, and
while the admins turned the habitants off a waiting room takes no bot at all (those in it leave
one by one, those of a round play it out); the kit tells the hub its habitants at its first tick
and at each change (`Host::report_habitants`).

**A game's AI.** Each pack moves its bots in `mod/gameplay/src/bots.rs`, a module of its own
plugged by two lines of its `Game` (`has_bots`, `bot_tick`). It reads the world through the mod
API (`world::get_block`, `players::position`), the state of its round, and gives orders; a simple
AI that a player believes is enough. What they share is the kit's `bot_ai`: a little memory per
bot kept by the kit (`BotMind`, `Ctx::mind`, `Ctx::set_mind`), a noise to vary them, and the
usual orders (`go_to`, `hunt`, `leap`, `nearest`). A tactic may play as the bot feels: its
temper (`Ctx::temper`: skill, caution, confidence, tilt, fatigue; a habitant's from its level and
mood, an average player's otherwise), and the imperfections of a person's choices drawn from it,
`hesitation`, `blunders`, `pick_target` (not always the nearest) and `backs_off`, each drawn with
`bot_ai::roll` at the ticks it thinks.

| Game | Its bots |
|---|---|
| Collapse | Keep moving over snow still whole, a few blocks at a time, away from the crumbling and the edge; dig the snow under a player near them (some whenever they can, some never). A timid one keeps to the middle, which everyone crumbles; a weak or tilted one sees worse where the snow holds; left on a few blocks of snow, a nervous one panics and jumps for a moment. |
| The Cage | Walk to the pedestal of the blade or the shield while the kits are chosen, as their style and caution lean (a fickle one first to the other); in the fight, go after a player of another side in sight, mostly the nearest, the one who put them out last round first if they hold grudges, or hold the zone (some keep to it, looking only 6 blocks around); a pause to size up a new foe, slower thinking the weaker they are, and backing off toward the middle once hit often, the more careful the sooner (cornered, they fight back). |
| The Wall | Walk to the hole of the next wall nearest across, down into its trench or up on its step. They read each wall late (2 to 14 ticks, the weaker the later, with a pause now and then), keeping on where they went meanwhile; when they err, they make first for a hole 2 blocks or more off, or for the false slot of a decoy, and turn to the true hole once the wall is as near as their sprint to it needs, plus 2 to 14 ticks as they are good: a weak one may be caught. |
| The Pit | Steer their fall over a way down through the next stratum under them (a window of 2 by 2 cells of air or glass, never magma: glass first for a good one, for the combo, an open hole first for a weak one), and slam the glass they fall on, tapping sneak once they have room to (a weak one misses taps now and then). Stood on a floor of glass, they wait for it to crack; stood on a ledge, they walk off it at the opening nearest. |
| The Maze | Run a line of each section, platform after platform, jumping at the edges; a fall brings them back to their checkpoint. A daring one (its leaning, confidence and skill, less its caution) takes the expert line of a section, letting go of the sprint over its short drops (`sprint_overshoots`), and keeps to the normal line of a section after two falls from its expert one; now and then a bot stops a moment before a jump, or jumps without its run-up. |
| The Pass | Bridge the corridor with their wool in the lane of their start, then run over and drop into the other goal; strike a player of the other side at hand. A defender (from its id and caution) goes to meet a foe come over its half of the corridor, 10 blocks away; a crooked bridge turns a block aside once (`common::bridge`, a step laid to the side); now and then a bot walks to the edge without sneaking and may fall (a weak, tilted or tired one more), or stops a moment before its run. In Breach it throws a fireball at a foe out on the corridor 5 to 16 blocks away, one at a time, its last kept for a foe come over its half. |
| Replica | Look at the model, then copy it a block at a time at a quick player's pace, layer after layer from the bottom up, with a wrong colour now and then, mostly put right at once. They lay their blocks through the game, not from an inventory. Each has its order within a layer (along x or z first, from either end), a pace and mistakes as good, tilted and tired as it is; a wrong block now and then goes unnoticed until the bot looks back at the model, every 6 to 18 blocks for 1 to 2.5 s, and always once the rest is done, so that it finishes. |
| The Descent | Companions: keep by the nearest player, strike the mobs of the hall and the guardian in sight, and stand where their player stands at the camp. While their player has not chosen, they wait on the pad they would choose: the well for a bold one with little loot at stake, the rope for a careful one or with much carried (the choice stays the players'). A greedy one takes the relics and embers within 8 blocks of its player when no mob is in sight; a careful one at low health stops striking and keeps by its player. |
| Bed Wars | Wait on their forge for iron, buy through the game's `/buy` (no shop on screen) wool, a stone sword and, one in two, bronze armour; cover their bed with wool (a ring and two blocks over it, `common::bots::bed_cover`); bridge from the middle of their base's front to the middle island, then on to the nearest enemy base (`common::bots::way`), and break its bed from before its foot, through the wool over it; then hunt its players. A foe within 6 blocks is struck; one on their base while their bed stands brings them home. The second bot of a team and those after it stay home while their bed stands; a roaming one sets out too after 1:30 to 3:00. Each has its style, from its id and caution: a rusher sets out at once with 16 wool and no armour, a steady one buys armour and keeps its bed 20 to 60 s first, a hunter goes after the players it sees 10 blocks away off its base. They do not always strike the nearest foe, stop a moment at the edge before bridging, and now and then buy wool they did not need. Every mode and map plays so: one per team (2 to 8 bases), two, three or four (the second bot and those after it defenders), teams a player short alike; the ways follow the map's slots (`common::bots` takes the `MapDef`). |
| Skyblock | Mine their generator beside it and pick up its stone; deliver at their merchant the challenges and the order they hold the items for; sell their ingots and coal, and their cobblestone a batch in two; buy the Forge tiers, then Expansion once their island fills its zone; lay a furnace, plant their saplings, and widen their island a cell at a time from the middle out. No crafting: the game gives them a stone pickaxe, a furnace, an iron pickaxe and their ores smelted, slowly. They pause now and then, a weak or tired one longer: a beginner's island. |

The Skyway has no bots yet: each of its sections asks for a move (the slide's long jump, the
mantle, the wall kick, the ice axes, the chain grapple, the Ember Wings: a use of an item or a
move key), and a bot that walks and jumps falls at the first gap of La Piste. The orders of the
interface `bots` have them now (`slide`, `use_item` at `look_at`, `use_accessory`, `slot`,
`facing`, with `jump` and `sprint`); what is missing is an AI per module.

## The Maze

The Maze (`games/course/`, Le Dédale in French, 1 to 8 players; the pack keeps its id
`course`) is the second example, a race rather than a survival: the game ranks its players
itself, and nobody is out but at the gates of a race of three or more.

| Item | What it is |
|---|---|
| `common::Course::new(layout)` | the course of one of `LAYOUTS` (12) layouts: a gold start (5 by 5, x 10, y 64), three light blue checkpoints (3 by 3) every 40 blocks, each a block higher, and a gold finish (5 by 5, y 68). Each of the four sections has two lines from one checkpoint to the next: the **normal** one, platforms of 3 (and some single blocks later) of the section's colour (green, yellow, orange, red), short gaps, winding 4 to 13 blocks aside in waves; and the **expert** one, single purple blocks (`purple_concrete`), zigzagging across the row (`EXPERT_ASIDE`, a block either side): long jumps, which want the sprint (gaps of 3, of 2 up a block), many of them a block aside, off the row or back onto it, and in each section `EXPERT_BRAKES` (2) short drops, a block down over a gap of one and a block aside, which a sprint held in the air overshoots (`sprint_overshoots`): the player lets go of the key in the air, or aims a short jump. Sprinting straight ahead falls. A seed of the layout draws them, again until each line leads to its checkpoint |
| `Maze`, `STRIP`, `WAITING_SPAWN` | the glass box at the spawn of the void world, and the twelve layouts side by side, 40 blocks apart along z (layout `n` around `z = 40 n`, January's beside the box); the worldgen lays them all, a region each, so that only the chunks a player comes near are made. Everyone waits in the box whatever the layout, and those out or come late watch from it: a client enters the game once the chunks around where it spawned came, so a box hundreds of blocks away would hold it on its loading card; the start of the round takes the players to the month's layout |
| `layout_at(unix_secs)` | the layout of the month: January's is 0. The gameplay picks it by the server's clock when the server starts: the worldgen has no clock |
| `jump_reach`, `can_jump`, `sprint_overshoots` | the physics of a sprinting jump (`shared::players::constants`): its native tests check every jump of both lines of every layout against it, with room to spare, that the expert line is the harder (its longest gaps, single blocks, a zigzag, two drops a section where a held sprint lands past the block from wherever it leaves, never two in a row) and the faster, by 5 % at least: its drops cost a little of what it saves |
| `line_ms`, `Medals`, `Medal` | the time of a sprint along a line (each hop the distance between the centres at a sprint, or its time in the air if longer), and the medals of a layout from it: ember (the maker's time) 1.15 times the expert lines', gold 1.45 times, silver 1.4 times the normal lines', bronze twice, each rounded up to half a second |
| `gate_places(players)` | the gates of a race of three or more, the three checkpoints: once that many passed one, those still behind are out; one at least is out at the first, and the last leaves two for the end (3 players: 2, 2, 2; 16: 11, 6, 2) |
| `checkpoint_at(feet)`, `Platform::zone_holds` | the zone of a checkpoint: over its blocks (and the body over their edge), up to 3 blocks high |
| `fall_y(checkpoint)`, `fallen` | 4 blocks under the lowest platform of either line from the last checkpoint to the next: the player goes back to `respawn(checkpoint)` |
| `ranking`, `sidebar`, `action_bar` | the live ranking (the farthest checkpoint, then the soonest reached; a finisher by its time), the side panel (the time left, the medals' times, the next gate's places left, the players) and the clock over the hotbar, with the medal at the finish |

The race itself is the kit's, `rustcraft_minigame_kit::race`, shared with The Skyway
(`games/skyway/`): `Medal`, `Medals`, `gate_places`, `Run`, `ranking`, `clock`,
`action_bar` and `sidebar` (which `common` re-exports), and `Race`, the state of a round on a
`Track` (the game's course: its checkpoints' zones, its falls, where a fall takes back to, the
starts, the medals, and the course its ghosts are kept under). `Race::start` and `Race::tick` do
what this section says of a round, and the tick returns its `Moment`s, a checkpoint reached or a
fall, for the game's own: The Maze shows its "Checkpoint!" title (`course.checkpoint`); the
hooks `on_leave`, `on_ghost_loaded`, `is_over`, `in_play`, `results`, `reset`, `hud`, `sidebar`
and `race::result_line` are one call each.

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

Replica (`games/replica/`, 1 to 6 players) is a game of building, scored by the game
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

Everyone walks where it likes, before, during and after its round: onto the models, onto the
others' plots and copies, and anywhere on its own once its copy is perfect; only the blocks are
protected (below). The compass of return (above, "The compass of return") takes a player back
onto its plot from anywhere. Nobody is ever stuck (`Replica::unstick`, at every tick): a player fallen off
the plots, or walled in, whatever walls it (`common::walled_in`: walking and jumping onto steps of
a block, it reaches no edge to drop from and nothing 5 blocks away; pillaring up is not counted),
for `WALLED_SECS` (2 s), looked at every half second, is taken back onto its plot, and hears
`replica.unstuck` over its hotbar. A hollow model such as the Castle's courtyard, or the Well's
middle under its roof, can then never hold anyone, and neither can a copy built around its builder.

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
into a hollow model and into a ring of wool, each time taken back onto her plot after 2 s, while
the top of the model, the other's copy, her own pad and her plot keep her, and her compass of
return, in her last slot and given back once her inventory is emptied, taking her back.

## The Wall

The Wall (`games/wall/`, 1 to 8 players) is a game of dodging: walls of blocks with holes
sweep a platform over the void, one wave after another, faster and faster, and a player a wall
catches is pushed ahead of it, off the end.

| Item of `common` | What it is |
|---|---|
| `platform`, `half_width`, `start`, `cell`, `region()` | the platform (`FLOOR_Y` 64, 15 long on z), 9 wide for two, 13 for three or four, 17 for more (the worldgen lays the widest, the game narrows it at the start), the players' places across its middle, and the glass gallery east of it where they wait and those out watch |
| `Pattern`, `Wall` | a wall is a slice of blocks 4 high across the platform (Braise `orange_concrete`, Givre `light_blue_concrete`), coming from off one end: doorways (`Doors`), a low gap over a trench the game digs along the platform (`Trench`), a high gap over a yellow step it lays (`Step`), small holes one block wide, a sliding door (`Moving`), the false opening (a slot 3 wide and a block high, over no trench, and the true hole a block wide at least 4 columns away) and the Portcullis, whose door closes to the half under a Givre lintel past `PORTCULLIS_Z` |
| `wave`, `trap`, `level`, `speed`, `reachable_apart` | wave by wave: doors 3 wide and 2 high for two waves, then narrow doors and trenches, then every kind, from either end, the false openings and the twin walls (two walls `TWIN_GAP` 4 apart, the colours of both, their doors 2 or 3 columns apart) from the ninth level; a named trap every third wave from the fourth (the Portcullis, the Double Blade: two walls `BLADE_GAP` 6 apart, their doors 4 columns apart or more, the Bellows: two walls from both ends), about every 15 to 40 s. The walls glide at an even speed (`speed`), 4 blocks a second at first, faster at each level, 5 at the fourth, 10 (faster than a sprint) from the thirteenth; each round starts two levels harder. The doors of two walls in a row are never farther apart than a sprint covers between them (`reachable_apart`, 80 % of a sprint) |
| `from_z`, `steps_to_go`, `cells_in_slice`, `changes`, `BARS_DROP_TICKS` | a wall as a mover: the slice it sets out from and the steps to where it is gone, its blocks in its slice (rows over the floor, from the foot of its middle column), and the steps after which they change (each slide of a moving door; the bars of a Portcullis drop in `BARS_DROP_TICKS`, 12 ticks) |
| `Mode`, `Score`, `placements`, `decided`, `sidebar` | alone one endless round, scored by the walls passed (practice: no win); two, three rounds (two won take the game), ranked by the rounds won then the time survived; more, three rounds ranked by the time survived (`ROUND_CAP_SECS`, 120 s, ends a round nobody fell from) |

Each wall is a mover (`movers`, `docs/MODS.md`): a group of blocks off the grid that glides from
off one end of the platform to off the other on a path told at once, `movers::lead` ahead, its
cells changed at their ticks (the slides of a moving door), the bars of a Portcullis a mover of
their own, riding on top of the wall until they drop. The engine moves them and pushes the
players out of their way, as each client predicts it: a wall that meets a player pushes it ahead
and holds it back (15 % slower while pressed), one that meets only the edge of its box slides it
into the hole, and a player pushed into a block or another wall (the Bellows, the bars of a
Portcullis) is squeezed, which the game reads (`movers::squeezed`) to crush it. The lane of a wave (trench, step) is laid
along the whole platform when it comes and taken away once it is gone, and a player it would bury
is lifted onto it. A player whose feet go under `FALL_Y` is out of the round, to the gallery
(`wall.out`, `wall.crushed`); before the walls come a fall only puts back at the place. Each wave
warns in the action bar (`wall.incoming`, `wall.low`, `wall.high`, `wall.small`, `wall.moving`,
`wall.decoy`, `wall.twin`, `wall.trap.*`), each round counts down (`wall.round`, `wall.endless`) and ends with a title
(`wall.round_won`, `wall.round_lost`, `wall.round_draw`). Its 11 native tests check, among others,
that every wall of the first 40 waves of each round, for every count of players and 40 seeds, lets
a player's box through at every step of its way, and that from a hole of a wall to the hole of the
wall behind it a sprint gets there in time. Its ceremony: the card's goal and rules
(`wall.intro.*`: the hole, the step and the trench, the fall), a bar of the time on the platform
this round and of each player's score in its mode (the walls passed, the rounds won of two, the
time survived; `wall.hud.solo`, `duel`, `melee`), and in the results the walls passed, the rounds
won (`wall.results.walls`, `rounds`) or the time survived. Its own countdown of each round
(`READY_SECS`) follows the kit's intro. `Game::reset` takes the walls and the lane away and lays
the platform again at its widest, as the worldgen did. Before the turn about the winner, the
push off the platform that ended the last round plays again (`replay_secs` 3), the walls drawn
as they swept it. `server/tests/wall_pack.rs` plays a duel
(one in the doorway goes through, the other is pushed off and loses the round, two rounds and the
results), a game alone, and a game alone played again on the platform laid again;
`server/tests/movers.rs` a push predicted over a delayed link and a stalled client, and two walls
closing on a player squeezing it.

## Collapse

Collapse (`games/floor/`, the pack id `floor` it had as Breaking Ground, 2 to 6 players)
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

## The Pass

The Pass (`games/pass/`, La Passe in French, 2 players) is the duel of the bridges:
Braise and Givre each hold a base across a corridor of void, with its goal at its back, and a side
scores by building to the other base and dropping into its goal. Its waiting room chooses the
variant (`common::Variant`, the option `variant` on the key U): Classic, the sword and the bow, or
Breach (Brèche), the sword and two fireballs a point that blow the bridges up. The game never
changes the variant itself.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `toward`, `u_of`, `x_of` | two bases of 11 by 9 (`BASE_NEAR` 12 to `BASE_FAR` 22 from the middle, 4 layers deep, the floor `orange_concrete` for Braise west, `light_blue_concrete` for Givre east, `polished_basalt` under it), their goal a hole of 3 by 3 at the back (`in_goal`) through every layer down to the void, ringed with `gold_block`; the gold keystone at the middle of the corridor; over each base the glass pen its players wait in; south of the corridor the glass gallery where the players wait and the spectators watch, near the origin. The map mirrors itself across `x = 0.5`: a base is laid in `u`, the distance from the keystone toward it. The worldgen lays all of it; the game never changes it but the corridor |
| `corridor`, `keystone`, `build_zones`, `can_build` | the corridor, `-11..=11` on x, 11 wide, 4 under the floor and 24 over it (`CORRIDOR_UP`: the towers go high, under the floors of the pens and of the gallery, raised over its top, so that no tower reaches over their walls nor a fall from one into them), where the players build: `players::set_build_zones` with six boxes, the keystone of the variant left out (Classic's one block, which the worldgen lays; Breach's 3 by 3 around it, which the game lays). The bases, their goals and the pens take no block |
| `start`, `pen` | the starts of a point at the front of a base (four places 2 apart, facing the corridor), and the places over them in the pen |
| `check` | what the feet of a player mean: a block down into a goal's hole (which only its opening leads to, the shaft walled by the base) scores for its side when it is the other side's goal (`Scored`), and nothing when it is its own (`OwnGoal`); under `FALL_Y` it fell (`Fell`) |
| `scoring` | who scores in a tick, from the sides of all the players who dropped into the other goal in it: one side, or both, when the point is played again |
| `decided`, `placements`, `won`, `replay_from`, `sidebar` | the first side to `GOALS_TO_WIN` (5) wins, or the side with more after `TIME_LIMIT_SECS` (10 minutes), a tie being a draw; the replay plays the last `REPLAY_SECS` (3) of the point; the side panel with the goals of each side, the time left and each player's goals and kills, and its fireballs left in Breach |
| `Variant`, `blast_damage` | the variants and what each gives a point (`wool`, `fireballs`); the damage of a fireball's blast, as Bed Wars's: 4 at most to a player near it, the farther the less, 1 to its thrower |
| `Point` | the measures of a point for the tuning of the variants: its start, the ticks of its fireballs thrown, its last blast; `line` is the line the game writes to the server's log when it ends (`point: variant breach end goal Givre seconds 14.2 fireballs [1.5 6.0] blast_before_goal true`): how it ended (a goal of a side, `replayed`, `unfinished` when the time ran out), its seconds, the second of each fireball, and whether a blast came `BLAST_BEFORE_GOAL_SECS` (5) or less before its goal |

A point puts each player at its start in survival with an `iron_sword` (slot 0), a stack of its
side's wool (`orange_wool`, `light_blue_wool`, slot 1, selected), a `bow` (slot 2) and 3 `arrow`s
(slot 8), and records its way (`ghosts::record_start`). The fight is on (`pvp`, the kit's teams
keep a side from hurting itself), and so is fall damage, two and a half times the game's
(`fall_damage_percent` at `FALL_DAMAGE_PERCENT`: a fall of 12 blocks off a tower onto a bridge
kills, a death as any other, a step of 4 costs 3 points; the game
lends the slide greaves without the knee pads, so that neither a roll nor a tech softens it), hunger, mobs and drops off. A fall into the void or
a drop into one's own goal (`pass.fell`, `pass.own_goal`) puts the player in its pen for
`RESPAWN_SECS` (2 s) with nothing in hand, in adventure, then back at its start armed again; a
death does the same: `on_death` brings it back at once (`Host::respawn`) where it respawns, its
place in the pen, and counts a kill for a killer of the other side. A drop into the other goal
scores (`watch` looks at every player of the tick first: when players of both sides dropped into
the other goal in the same tick, nobody scores, everyone waits in its pen 3 s under
`pass.both_scored` and the point is played again from the bases): everyone goes to its pen for
`GOAL_SECS` (7 s), each sees the title `pass.goal` over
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
(`pass.results.goals`). `Game::reset` clears the corridor. Each point ends with its measures in
the server's log (`common::Point`), Classic's as Breach's, to compare their points.

Breach (`pass.name.breach`, its rules on the card `pass.intro.fireballs` first, and
`pass.chat.welcome.breach`) arms each player with the sword, half a stack of wool
(`BREACH_WOOL_COUNT`) and `FIREBALLS` (2) `fireball`s in slot 2, without the bow: given at the
start of a point and never again in it, a fall or a death giving back those the player held, not
those it threw (`Fighter::fireballs`, shown in the side panel). The kit does not pass the right
clicks on: the mod (`ThePass`) wraps the kit's, as Bed Wars and Collapse do, and a click holding
one throws it as Bed Wars does (`mobs::launch_fireball` from the eyes, 18 blocks a second,
`players::set_cooldown` of half a second). Where it bursts, a blast of power 2 (`world::explode`,
`only` the wool of the corridor within 4 cells: never a base nor the keystone, laid 3 by 3 by
`clear_corridor` from the intro on) breaks the wool about 2 blocks around and throws the players
near it; the mod takes `blast_damage` from each in play. A point that ends takes its fireballs in
flight away. Its bots throw one at a foe out on the corridor 5 to 16 blocks away while none of
theirs flies, and keep their last for a foe come over their half; one out of wool steps off into
the void to get its kit back.

Its 12 native tests check the map and its symmetry, the goals and the falls, the corridor and its
zones in both variants, the starts and the pens, the scoring (two sides in one tick included), the
blast, the measures of a point and the side panel; `server/tests/pass_pack.rs` plays a duel (an
own goal and a fall that only pen, a goal that pens both and replays each player to each, the
bridge cleared and the next point from the bases, five goals, the results and the way back to the
lobby), a duel ended by the clock (a kill and its pen, a deadly fall and its pen, the time limit
and its draw, then played again on the corridor cleared), a point where both sides score in the
same tick (played again, no goal for either), and Breach (the kit without the bow, the wider
keystone, a fireball that breaks the wool beside the keystone and not the keystone, the fireballs
not given back after a fall, a bridge blown up away from the base, a click with none left, and
the fireballs of the next point). A game of two teams was played up to 8 players; the
owner made it a duel only (`max_players` 2, in the game's `Settings` and the hub's catalogue).

## The Cage

The Cage (`games/arena/`, the pack keeps its id; La Cage in French, 2 to 4 players) is a
fight of knock back on a floor over the void: each hit a player takes throws it farther than the
last, a few within the rim, many over it.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `surface` | a floor of 17 by 17 (`HALF` 8) of `polished_stone` at `FLOOR_Y` (64) over the void, ringed by a rim of `polished_basalt` one block high with posts 4 high every 3 cells and at the corners; at each end a base (`|x| >= BASE_U` 6) of its side's concrete (`orange_concrete` Braise west, `light_blue_concrete` Givre east) with the five pedestals of the kits along its edge; the gold centre, 3 by 3 (`ZONE` 1); the glass gallery south, near the origin, where the players wait and those out watch. The map mirrors itself across `x = 0`; the worldgen lays it and the game never changes it |
| `Kit`, `KITS`, `pedestal_at`, `pedestal`, `kit_under` | the five kits and their pedestals: blade (`iron_block`: an `iron_sword`, swiftness for the round), bow (`oak_planks`: a `bow`, a `dagger`, 16 `arrow`s), frost (`ice`: a `spear`, a `snowball` whose right click slows those of another side in a cone 6 ahead for 3 s, every 6 s), ember (`copper_block`: a `stone_axe`, a `mother_ember` whose right click dashes its player 16 blocks a second ahead and 5 up and burns those of another side within 3 for 3 s, every 5 s), shield (`obsidian`: a `stone_sword`, a `shield` in the off hand, an `iron_chestplate` worn, and blows that count two hits) |
| `Mode`, `base_of`, `start`, `melee_start` | two players a duel, the best of 7 rounds (4 to win); an even count from four two teams, first to 3 rounds; an odd count each for itself (two teams would be unfair), first to 3 rounds. The option Length of the waiting room (`arena.option.length`) makes any of them short: first to 2 rounds (`SHORT_WINS`, `decided_at`). A side chooses in the base of its parity (`base_of`); a melee then starts on a ring 5 out from the centre (`melee_start`) |
| `knock`, `percent`, `HIT_DAMAGE` | the knock back of a hit, away from the one who struck, level, and up: `4 + 2` blocks a second a hit taken this round (at most 30) and `5 + 0.8` up (at most 12); `percent`, 15 a hit, is what the bar shows. A hit is a fall of health of `HIT_DAMAGE` (2) or more in a tick |
| `Capture`, `feet_in_zone`, `outcome`, `decided` | the centre: a side alone in it fills its bar a tick at a time (wearing down another's hold twice as fast first), several hold it, none lets it wane; full after `CAPTURE_SECS` (8 s) it takes the round. Else the last side standing wins it; at `ROUND_SECS` (90 s) the side with more standing, then the one holding more of the centre, else a draw |
| `placements`, `won`, `sidebar` | the places by rounds won; the side panel with the round, the rounds won and each player's kit, knock back % and outs |
| `duel_outcome` | the round of the Duel rules: the last standing wins it; at `ROUND_SECS` the one with more health, else a draw |

A round starts with everyone in its base, in adventure and with nothing in hand, for `CHOOSE_SECS`
(6 s): the kit of the pedestal a player stands on is its own (blade if none, kept from the last
round), with its hint in the action bar (`arena.kit.<kit>.hint`), and a player leaving its base is
put back. Then `minigame.go` with the kit's name: each player gets its kit, a melee's on the ring.
The fight is on (`pvp`; the kit's teams, `Host::set_team`, keep a team from hurting itself, none
in a melee), in adventure (no block broken or placed), hunger, mobs, drops and fall damage off.
The engine tells a mod no hit: each tick the game reads each player's health
(`players::health`), and a fall of 2 or more is a hit by the nearest player of another side
within 24 blocks (an arrow's included): its hits grow by the striker's kit's weight and
`players::launch` throws it by `knock`; a hit its weapon's guard met (`players::parries`) throws it
half as far (`GUARDED_KNOCK`) and is not counted. The frost's and the ember's right clicks come through
`reg.on_use_item`, which the kit does not pass on: the mod is a `Cage` around the
`MiniGame<Cages>`. Feet under `FALL_Y` (58) or a death put the player out
(`arena.out`), credited to the last one who hit it or its killer (`arena.knocked`), in the gallery.
A round ends with a title to each (`arena.round_won`, `arena.round_lost`, `arena.round_draw`,
`arena.round_over` to the spectators, over `arena.by_capture` or `arena.by_knockout`) and starts
again `BETWEEN_SECS` (4 s) later, until a side has won enough or the rounds are all played. Its
ceremony: the card's goal and rules (`arena.intro.*`), a bar of the time left of the choice or the
fight, the rounds won by Braise and Givre and each player's knock back % (`arena.hud.choose`,
`arena.hud.objective`), the centre's bar in the action bar (`arena.capture`), and in the results the
rounds won by the player's side (`arena.results.rounds`).

The option Rules of the waiting room (`arena.option.rules`: `cage`, the default, or `duel`)
makes a game of two players a **Duel** (`docs/rfcs/combat.md`, F4): the rule `combat` set to
`crossed` and `natural_regen` off for the game (`rules::set_choice`, `rules::set`), the best of 3
rounds (`SHORT_WINS`), a hit wounding without throwing anyone (no `players::launch`), the centre
taking nothing, and a round won by the last standing or, at the time, by more health
(`duel_outcome`). The card says so (`arena.intro.duel.*`, `arena.chat.welcome.duel_rules`), the
bar shows each player's health (`arena.hud.duel`), and the side panel the duels each player has
won on this server, saved with the mod (`Cages::duels_won`, `arena.sidebar.duels_won`), as the hub
has no ladder of its own for the Duel: its results go to the hub as The Cage's (the game
`arena`), wins and stats. A ranking of duels would need the hub to tell the mode of a result (a
mode in the report, or a game `duel` of its own in the catalogue) and a rating to keep per
account. With another count of players or the rules `cage`, the option changes nothing. Its 9
native tests check the map and its
symmetry, the pedestals, the starts, the knock back, the capture, the outcomes and the side panel;
`server/tests/arena_pack.rs` plays a duel (the map, the choice of a kit and a player held in its
base, hits that throw farther each time, a blow too weak to count, the frost's cone, the centre
held 8 s and contested, falls, four rounds and the results, the way back to the lobby) and a melee
of three (the bases of their parity, the ring, the ember's dash, a kill and a fall, three rounds),
and a Duel (crossing blades, a hit that throws nothing and stays, the centre that takes nothing, a
kill, then a round at the time to more health, and the results).

## The Descent

The Descent (`games/descent/`, La Descente in French, 1 to 4 players) is the network's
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

Bed Wars (`games/bedwars/`, Guerre des lits in French, 2 to 16 players, always a single
game: no Match) is the classic
PvP bed game, made first for the duel. Each team holds a base over the void and its
bed (two bedrolls of its colour): while the bed stands, a player of the team who dies (or falls)
waits 5 s in the gallery over the middle and comes back to its base, where it cannot be
hurt for 3 s while it stays on it and strikes no one (`SPAWN_SHIELD_SECS`: nobody camps a spawn;
a blow of a player does not even push it, `players::set_damage_immune`); once its bed is
broken, the next death is a final kill, and the player watches from the gallery. Nothing joins
the islands: the players bridge with the blocks they buy. The last team standing wins.

**The maps.** Three maps (`common::MAPS`, `common/src/maps.rs`), each built in code as a
`MapDef` (its name, the keys of its name and of its intro's goal, its layout and its `Theme`, the
blocks of each part) and kept as the saved map `maps/<name>.ron` (a test checks each file is the
code's, `UPDATE_MAP=1` writes them again), in the same box of 115 × 58 × 115 from (-57, 48, -57),
within the 8 chunks a network game keeps loaded about its spawn:

| Map | Its look |
|---|---|
| The Forge (`forge`) | basalt and slate, polished floors rimmed with chiseled slate, copper roofs and caps, braziers (campfires) on basalt pillars, a smith's hearth of coal and copper in each base; the middle an octagon, four obelisks crowned with fire about its tower |
| The Orchard (`orchard`) | grass and moss over dirt, paths of rammed earth, oak posts, thatch roofs, fences, lanterns, flowers (dandelions, poppies, heather, ferns); a young apple tree in each base and four about the middle, a rounded square |
| The Glacier (`glacier`) | snow and ice over stone, white limestone, spruce posts, light blue lanterns, frost spikes hanging under the islands and crowning ice sculptures; four ice spires about the middle |

Each has eight slots of bases, two on each side of the middle, 43 or 44 blocks out along its axis
and 12 to either side of it, each facing the middle; slot `t + 2` is slot `t` turned a quarter
about the middle, so that the slots 0 and 1 face each other (a duel) and 0 to 3 make a square
(four teams), and each map turns into itself by a quarter turn but for the colours of its teams.
A base (`Base`, in its frame: `a` out from the middle, `b` to its side) has its spawn at its
middle under an arch of its team's colour (concrete, banners, hanging lanterns), its bed behind
under a roofed nook (low walls between four posts, a roof banded with its colour, banners and
lanterns), its forge (an iron pad that drops iron and gold) at the back between four pillars
with a chimney, its shopkeeper (a `smith` mob, the item shop) in a stall at one side of the
spawn like a little shop (posts, low walls open over them, a window of its team's glass, a
roof), traded with over the counter, and across the spawn from him the keeper of the team
upgrades (a `librarian`) in a stall the same, turned, each pinned there (`Host::pin_mob`,
`mobs::pin`: he neither walks nor is pushed nor knocked back, and turns to the nearest player); at the bed's end of the
row before each counter, the team's chest (a `chest`, kept for its team with `world::set_chest_team` while it plays,
anyone's once it is out, emptied each round) and an ender chest (`ender_chest`: each player's own chest, the same from
every base, emptied each round with `players::clear_ender_chest`), never broken nor walled (`protected`); something of the theme beside the
bed's nook, and its floor rimmed with its concrete. The middle island has the crystal generator on a dais of two steps under a tower of
four pillars and a stepped roof, a ring of path and four landmarks on its diagonals; four islands
of diamonds, 5 blocks wide, lie on the diagonals 32 or 33 out each way, each pad in a ring of
trim and four pillars of light. A bridge from a base's edge to the middle is 23 or 24 blocks.
The gallery (`GALLERY_Y` 100, 11 wide) is a little island over the middle in the map's theme: a
floor of path rimmed with trim, a window of glass over the middle, a rail of a low wall under two
rows of glass between pillars crowned with lanterns, rock hanging under it, and no roof.
The operators' `/bedwars skip <seconds>` jumps the round's clock ahead (the events passed played at
once, the dragons at the next tick) and `/bedwars break <player>` breaks the bed of that player's
team, the author credited when it plays on another team: for a show, or the pictures of
`e2e::minigame_shots::snapshot_bed_wars_moments`.
Every cell the game relies on is a mark of the saved map: `middle`, `gallery`, `diamond<k>`, and
`bed<t>`, `spawn<t>`, `shop<t>`, `upgrades<t>`, `forge<t>` of each slot. The bases nobody holds are taken away for
the round (`world.fill` of `Base::region`), laid again by `Arena::lay` before the next; the
broken blocks of the map drop nothing (`item_drops` off), so its decorations are no loot.

The waiting room's option Map (`bedwars.option.map`, `/option map random|forge|orchard|glacier`,
`common::MAP_OPTION`) picks the map: `random` (the default) draws one at each intro among those
but the last (`maps::pick`), else the one named. The intro lays it (`Game::on_intro`): a map other
than the last is placed over it (`Arena::forget`, then a new `Arena`: a placement writes its air
as air, so the new map takes the old one's place whole), before the camera shows it; the intro's
card names it in its goal (`bedwars.intro.goal.<map>`), and the side panel under the next event
(`bedwars.sidebar.map`) until the void rises.

**Modes.** The waiting room's option Players per team (`bedwars.option.team_size`, `/option
team_size solo|duo|trio|squad`, `common::TEAM_SIZE`) sets the size of a team and the islands
(bases) in play: one (`solo`, 2 to 8 players, eight islands), two (`duo`, the default, 4 to 16,
eight islands), three (`trio`, 6 to 18, six islands) or four (`squad`, the quatuor, 8 to 16, four
islands: the square) (`common::min_players`, `common::max_teams`, `common::max_players`). The
round waits for two full teams before its countdown runs (a room whose players are all ready
starts with fewer). By the players at the start then (`Mode::of(players, per_team)`), as many
teams as it takes to hold them, two at least, the mode's islands at most; team `t` takes slot
`t`, whose first six turn into themselves by a half turn:

| Players | solo | duo | trio | squad |
|---|---|---|---|---|
| 2 | a duel | a duel | 1 against 1 | 1 against 1 |
| 3 | 3 alone | 2 against 1 | 2 against 1 | 2 against 1 |
| 4 | 4 alone | 2 against 2 | 2 against 2 | 2 against 2 |
| 5 to 8 | 5 to 8 alone | 3 or 4 teams (one a player short when odd) | 2 or 3 teams | 2 teams |
| 9 to 12 | | 5 or 6 teams | 3 or 4 teams | 3 teams |
| 13 to 16 | | 7 or 8 teams | 5 or 6 teams | 4 teams |
| 17 and 18 | | | 6 teams | |

The players are dealt in blocks of their order of arrival, so that those who came together play
together. A team a player short plays with no head start: its forge starts at level 0 as the
others'. The option Bots fills a round to the maximum of its size: 8 one per team, 16 two or four
per team, 18 three; the hub's catalogue takes 18.

**Eight teams.** Braise (orange), Givre (light blue), Moss (lime) and Amethyst (purple), then
Garnet (red, its bed the red `bedroll`), Amber (yellow), Pearl (white: `wool`, `white_bedroll`)
and Coral (pink), each with its wool, clay, blast glass, concrete, bed, lantern, hanging lantern
and banner (`TEAMS`). The side panel holds the eight in its 15 lines (the next event, the map, a
blank, the teams, a blank, the viewer's kills, final kills and beds); its tags are the markup's
seven colours, so Pearl shares white with Amethyst, Coral red with Garnet. The bar at the top
shows six scores at most: every team while they fit, past six the viewer's team and those still
in the round while they fit, else the viewer's team, the teams left and the beds standing
(`hud_chips`, `bedwars.hud.teams`, `bedwars.hud.beds`); a team's value counts its players up to
four (`bedwars.hud.b1` to `b4`, `n1` to `n4`). The results, the replay and the camera's list of
players take the team's colour (`Game::colour`), not the kit's six.

**Economy.** The forge of a base drops an iron every second and a gold every 8 s (faster with
its Forge upgrade: iron every 0.7, 0.55, 0.45 s, gold every 5.5, 4.25, 3.5 s; at Forge III a
crystal every 60 s too). The islands of diamonds drop one every 30 s (23 s at Diamonds II, 15 s
at III), the middle a crystal every 55 s (40 s, 28 s). A generator stops past its cap (iron 48,
gold 12, diamonds 4, crystals 3) until a player stands on its pad. A label floats over each
generator of diamonds and of crystals (`scenery::set_label`): its tier in roman numerals and the
seconds to its next drop, bobbing up and down and pulsing between two shades each second (the
mods have no turning block: `presentation::bob`); another over each forge, in its team's
colour: Forge and its level, and what it drops. What a player picks up on its forge's pad
(iron, gold), each teammate standing within 2 blocks of the pad gets a copy of, as Hypixel's
(`presentation::shares`, looked at every 2 ticks from the counts in their inventories; a loot
is never shared). The killer takes the iron, gold, diamonds and crystals of its victim, each told in
its chat ("Iron: +5"). Crystals (`crystal_shard`) are the rare currency.

| Time | Event |
|---|---|
| 2:30 | Diamonds II |
| 4:00 | Crystals II |
| 5:30 | Diamonds III |
| 7:00 | Crystals III |
| 9:00 | every bed still standing breaks: each death is now final |
| 10:30 | sudden death: a dragon for each team standing, one more with the Dragon Buff (see Hypixel's wares and the dragons) |
| 11:15 | the void rises a block every 3 s (`void_y`, `VOID_DELAY_SECS`), from under the bridges (y 48) over the islands (by about 12:06) and over the highest block a player may place (by about 12:57) |
| 13:00 | the round ends: the teams standing first, then those put out last, then a bed standing, then the final kills |

Each event shows a title and a line in the chat to everyone, with a sound (thunder for the beds
and the sudden death). Once the void rises the side panel shows its height, and a player close
over it is warned in its action bar.

**The shops.** Two keepers a base (`common::presentation::Counter`, `gameplay/src/npc.rs`),
each named by a label over his stall (ITEM SHOP, TEAM UPGRADES, "Right click" under it) and
marked to be used (`scenery::set_mob_interactable`: a glow, the hint under the crosshair, a cue
over his head). A right click on the shopkeeper (`reg.on_use_mob`) opens the item shop
(`client::set_shop`, protocol 119), on the keeper of the upgrades his own shop of two tabs,
Upgrades and Traps; the item shop has seven tabs of offers, each a card with its goods, its name,
a line (its tier, "kept when you die", "for the whole team", what a block or a throw is for...), its cost green or red. A click
buys, as do the keys 1 to 9 on the tab shown; the first tab, Quick buy, holds the fifteen wares
a round buys most, in the order it buys them (`QUICK`: wool, stone sword, bronze armour, pickaxe,
golden apple, fireball, clay, iron sword, TNT, then iron armour, axe, knockback sword, tower,
arrows, bridge egg), which each player may change for the round (below). Each purchase runs
`/buy <id>` within 6 blocks of a keeper who sells it (an upgrade, the Dragon Buff or a trap at a
keeper of the upgrades, the rest at a shopkeeper, of any base); the shop then shows its tiers
risen.

| Tab | Wares (cost) |
|---|---|
| Blocks | wool of the team ×16 (4 iron, 0.24 s by hand), fired clay ×16 (12 iron, pickaxe), blast glass of the team ×4 (12 iron, a fireball spares it), copper plating ×12 (24 iron, 0.75 s with an iron pickaxe, 15 s by hand), ladders ×8 (4 iron), planks ×16 (4 gold, axe), obsidian ×4 (4 crystals, a diamond pickaxe only) |
| Melee | stone sword (10 iron), iron sword (7 gold), diamond sword (4 crystals): a sword bought takes the wooden one's place; knockback sword (5 gold: a golden sword with Knockback II, little damage, much push, beside the other) |
| Armour | bronze (24 iron), iron (12 gold), diamond (6 crystals) leggings and boots, kept through deaths (the helmet and chestplate stay leather) |
| Tools | pickaxe: wooden, iron (10 iron each), golden (3 gold), diamond (6 gold); axe: wooden, stone (10 iron each), iron (3 gold), diamond (6 gold). A death takes back a tier, never the first |
| Ranged | arrows ×8 (2 gold), bow (12 gold), bow of power (Power I, 20 gold) |
| Utility | golden apple (3 gold: eaten at once by a right click, 2 hearts and Regeneration II for 5 s), healing potion (3 gold), swiftness potion (1 crystal), leap feather (1 crystal: Jump Boost III for 30 s), fireball (40 iron), TNT (4 gold), instant tower (24 iron), bridge egg (1 crystal), rift pearl (4 crystals), compact tower (24 iron), magic milk (4 gold), bed bug (24 iron), Dream Defender (120 iron) |
| Upgrades (the keeper of the upgrades; diamonds, for the team) | Sharpness I (4), Protection I/II/III (2, 4, 8), Haste I/II (2, 4: Efficiency on pickaxes and axes), Forge I/II/III (2, 4, 6), heal pool (1: Regeneration at the base), Dragon Buff (5: one more dragon at the sudden death) |
| Traps (the keeper of the upgrades; diamonds) | 1, 2, 3 by how many wait, 3 at most: Alarm (the team is told who came), Snare (Slowness II and Weakness for 8 s), Rally (the team runs and jumps faster for 8 s) |

The upgrades are enchantments put on the team's items by `players::enchant` after each purchase
and each respawn. A trap springs on the first enemy who comes within reach of the base, then
the next can spring 15 s later.

**Throws and uses.** The mod takes the right clicks with six items (`reg.on_use_item`,
`BedWars::USED`; four more below, Hypixel's wares), each used up. The golden apple, the leap feather and the tower wait a second
before the next (`USE_COOLDOWN`). The instant tower (`tower_cells`) raises a ring of the team's
wool 5 high around its user, three cells a tick, with a pillar in its column that lifts the user
as it rises (while it stands there) and a merlon on each corner: it ends on a perch 4 up, walled
to the knee; its cells skip what is not free, as a bridge's. The throws fly cell by cell
(`Flight`): the fireball (`fireball`) flies straight at 18 blocks a
second, shown as a magma block, and bursts on a block or a player: it breaks the wool, clay,
planks and ladders placed within 2.6 blocks (never glass, copper, obsidian, a bed or the map),
throws the players within 4 blocks away and up (`players::launch`, a fireball jump for its
thrower) and hurts them up to 4 (1 for its thrower). The bridge egg (`bridge_egg`) lays a path of the
team's wool under the feet's level along the look, 28 blocks at most, two a tick. The rift pearl
(`tide_pearl`) flies in an arc and brings its thrower where it lands, for 2 of health.
The blocks a throw or a tower lays are the players' (broken for good, blown up by a blast).

**Hypixel's wares and the dragons** (`common::items`, `gameplay/src/{wares,mobs,dragons}.rs`).
Four more items are used by a right click (`wares::USED`), each used up:

- the Dream Defender (`dream_defender`), at its team's base only (`Base::near`), two at most at
  once: a guardian (`bedwars_defender`, the Iron Castellan's model: 60 health, blows of 3 every
  1.5 s) that stays 4 minutes, a label over it naming its team, its time and health left. It goes
  at the nearest enemy within 16 blocks of the base's spawn (and 20 of itself), walks back to the
  spawn when there is none or once drawn 20 blocks away: a delay for a raid, not a win;
- the bed bug (`bed_bug`), thrown in an arc as the rift pearl: where it lands a bug comes out
  (`bedwars_bed_bug`, the Gnawer's model: 6 health, blows of 1) for 15 s, which goes at the
  nearest enemy within 14 blocks, else wanders;
- the magic milk (`magic_milk`): for 30 s no enemy trap springs on its drinker
  (`Extras::immune_to_traps`), the traps waiting for the next enemy;
- the compact tower (`compact_tower`, `items::compact_tower_cells`): narrower and taller than the
  instant one, a pillar that lifts its user 6 up, walled to the knee on three sides with a merlon
  in front, and a ladder behind it, backed by a wall, to climb back onto it, turned toward
  that wall (copied from one of four ladders kept in the rock under the middle,
  `maps::ladder_vault`, as `world.set-block` lays a block unturned).

What the mobs do, the mod decides (`items::defender_order`, `bug_order`, `dragon_order`) and its
`think` hands the engine five times a second: they only ever go at the players of another team
fighting (in survival, not waiting in the gallery). Their kinds are kinds of a pack declared in
`minigames.ron` (`bedwars_defender`, `bedwars_bed_bug`, `bedwars_dragon`), which nothing but the
mod moves. A teammate's blow still hurts them (a mod cannot cancel a blow).

At the sudden death each team still standing gets a dragon (`bedwars_dragon`, the Abyss's wyvern,
a flyer: 120 health, blows of 4 every 1.5 s), and one more if it bought the Dragon Buff
(`items::dragons`), 12 blocks over its spawn. A dragon goes at the nearest player of another team
within 48 blocks, else flies its round over the islands, 30 blocks about the middle; held up by a
block of the map on its way to a player, it goes its round a few seconds. Every 4 ticks it
breaks the blocks the players placed within 2.5 blocks of its body (`items::dragon_breaks`, the
nearest 24), never a block of the map nor a bed: the bridges and the towers fall, and the last
players have to fight. The void rises 45 s later, so that a round still ends by 13:00. The mobs
go with the round (`BedWars::clear`).

**The quick buy, edited.** The last card of the Quick buy tab, Edit quick buy, turns the shop to
its editing (its title says so): a click on a ware of any tab picks it, the Quick buy tab shows
its fifteen slots, and a click on one puts the ware there; Done editing (the same card) ends it,
as does opening the shop again. The cards past the wares have ids of their own (`items::Click`,
`EDIT_CARD` 1000, the slots from 1001), run through `/buy` as the others. `/qb` lists one's quick
buy, `/qb <slot> <ware>` sets a slot (the ware by its id or its name: `/qb 6 dream_defender`),
`/qb reset` puts it back. A team upgrade goes in no slot. Each player's is kept for the round
(`Extras::quick`), the default one at the next.

**Combat.** The engine's: recharged blows, criticals, sweeps, axes, knockback, bows, armour.
A player whose health falls was struck by the nearest enemy within reach of a hand (4.5
blocks), else by the nearest holding a bow within 48 blocks (an arrow), else by the nearest
within 6 blocks; a fireball's or a TNT's blast is its owner's: a death
in the next 8 s (a fall into the void too: it kills at once, below y 48, 6 blocks under the
lowest bridge, or below the rising void of the sudden death) is that enemy's kill, and a final
kill once its bed is gone, which its killer sees as a title (`bedwars.final_kill`). Teammates do
not hurt each other (`players::set_team`), nor do their fireballs and TNT. Breaking a block
follows its hardness and the tool (`docs/reference/content-format.md`); one's own bed cannot be broken, the
blocks the players place break for good (to the breaker's hand), every other block is put back,
and the players build freely on the islands, around their bed and their forge: a block goes
nowhere but in the cell of a spawn and the one over it, the two cells over a generator's pad, and
the two keepers' stalls with the row in front of each counter (`protected`, `Base::in_stall`,
`Base::in_upgrades_stall`); a block placed there is taken back to its placer's hand.

**What the round tells**, as Hypixel's (`common::presentation`, `gameplay/src/presentation.rs`):

- A bed broken: its team sees BED DESTROYED! with its breaker under it and hears a cry, thunder
  and a toll (`BED_LOST`); its breaker a fanfare (`BED_BROKEN`); everyone reads "BED DESTRUCTION
  > The bed of … was destroyed by …!". At 9:00 the event's own title and thunder say it.
- A death: a line in everyone's chat in one of four wordings of its cause, drawn at random (a
  blow, an arrow, a fireball, a TNT, knocked into the void by someone, into the void alone, a
  fall: `bedwars.death.<cause>.1` to `.4`), " FINAL KILL!" after it when it was the last
  (`bedwars.death.final`); the killer's action bar counts its kills, or its final kills. A dead
  player reads YOU DIED! and "Respawning in 5..." counting down, then RESPAWNED! at its base.
- A team out: "TEAM ELIMINATED > … has been eliminated!" and a toll for everyone.
- The end: VICTORY! to the winners with a fanfare, then the whistles and bursts of fireworks as
  sounds (the mods draw no particles: `VICTORY`), GAME OVER to the others (`DEFEAT`), then in the
  chat the winners and the three best killers, a line a tick (the messages of a tick are
  bounded). The sounds and lines a few ticks apart are cues (`Cue`), played each tick by the
  gameplay, the round over too.
- A teammate: while a teammate is in play, the action bar names the nearest, its distance and the
  way to it from where one looks (`^`, `^>`, `>`... the pixel font has no arrows), once a
  second, but for 3 s after another line of the action bar.
- The side panel: each team with a green √ while its bed stands, its players left in gold once
  broken, a red × once out, YOU after the viewer's (the pixel font has no ✔ nor ✘).

The labels are set on their own tick of each second, the tracker on another, and the forges' and
the keepers' only when they change, to keep within the 128 messages of a tick.

| Item of `common` | What it is |
|---|---|
| `MAPS`, `MapDef`, `Theme`, `maps::pick` | the three maps, their slots of bases (`bases`, `base`), islands of diamonds, drops, ground and theme; the map of a round |
| `Base`, `TEAMS` | a base's frame (`at`, `local`, `step`), bed and its copy in the rock (`vault`), spawn, forge, shopkeeper, region, reach of the traps; the eight teams and their colours, wool, clay, glass, concrete, bed, lanterns and banner |
| `maps::build`, `maps::cell`, `maps::marks`, `maps::saved_map`, `build_zone`, `protected` | a map laid out cell by cell and kept as `maps/<name>.ron`; its marks; the box the players build in (10 under the islands to 16 over), the cells no block goes in on a map |
| `Mode`, `TIMELINE`, `tiers`, `next_event`, `void_y`, generator ticks and caps | the modes (and the teams a player short), the timeline, the rising void and the generators |
| `Ware`, `Tab`, `QUICK`, `Holding`, `Offer`, `Upgrades`, `Trap` | the shops: each ware's tab, goods, cost and tier for a buyer |
| `presentation`: `Counter`, `Death`, `Cause`, `shares`, `arrow`, `forge_label`, `bob`, `Note`s, `top_killers` | the two keepers and their tabs, the wordings of the deaths, the share of the forge, the tracker's arrow, the labels, the sequences of sounds, the end's best killers |
| `Flight`, `blast_push`, `blast_breaks`, `egg_cells`, `tower_cells` | the throws and the instant tower |
| `items` | Hypixel's wares (their items, offers, the compact tower), what the defenders, the bed bugs and the dragons do, the dragons of the sudden death and what they break, the quick buy's cards and `/qb` |
| `per_team`, `max_teams`, `max_players` | the sizes of a team and how many teams and players a round takes |
| `hud_chips` | the scores of the bar at the top, six at most |
| `placements`, `sidebar` | the ranking of the teams and the side panel: the next event, the map until the void rises and its height after, each team with a green √ while its bed stands, its players left once broken, a red × once out, YOU after the viewer's, and the viewer's kills, final kills and beds |

Its ceremony: the card's goal and rules (`bedwars.intro.*`), a camera about the middle, a bar
with the time to the next event as its clock (red in its last 30 s), its objective naming it
(`bedwars.hud.next.*`), and each team's bed and players (`bedwars.hud.*`); titles for the
events, a bed broken (`bedwars.bed.*`), a death (`bedwars.dead`, the seconds to come back,
`bedwars.respawned`) and the end (`bedwars.end.*`), the chat for each death (`bedwars.death.*`),
bed and team out (`bedwars.chat.*`), and the replay of the
last 3 s of the round (`replay_secs`). The results read kills / final kills / beds broken
(`bedwars.results.line`); `Game::stats` reports `kills`, `final_kills` and `beds`. Its 49 native
tests (`common`, with those of its bots, of `presentation` and of `items`) check, on each map, the
saved map, every block a block of the game, the bases and their colours, the slots spread about the middle, the islands apart, the
regions of the bases, the symmetry, the gallery, the protected cells, the beds and their copies,
the bridges and the bots' cells; then the maps picked, the blast, the modes and the teams short,
the timeline and the rising void, the shop and its tiers and new wares, the flights, the egg, the
tower, the ranking, the side panel of eight teams and the bar at the top, the keepers' tabs, the
wordings of the deaths in both languages, the share of the forge, the tracker's arrow, the
labels and the sequences of sounds, and (`items`) the orders of the defenders, the bugs and the
dragons, never at a teammate, what a dragon breaks, the dragons of a sudden death, the compact
tower, the new wares and the cards of the quick buy;
`server/tests/bedwars_pack.rs` plays on The Forge a duel (the map as
saved, the kit, the bases taken away, the forge's iron, purchases and their refusals, a bridge,
the spawn kept free, the map put back, one's own bed refused, a death and its iron to the
killer, the bed broken, the final kill, the results and stats, played again), a game of two
against two (an upgrade, a trap sprung, a fireball, a bridge egg, a fall into the void, the
results), a game of two against two as Hypixel tells it (two keepers a base, the upgrades sold
by their keeper only, the forge's iron and gold shared, BED DESTROYED, a FINAL KILL in the chat,
a team out, VICTORY and GAME OVER, the summary; `Mods::take_told`), a TNT, a duel to the sudden death (the shield of a spawn, the knockback sword, the
golden apple, the leap feather, the tower and its lift, the void rising over a player), four
teams of four (the other bases taken away), and a round on The Orchard after one on The Forge
(its middle as saved, nothing of the Forge left); and eight players one a team on The Glacier
(each at its base, its bed of its colour, its wool); a game of two against two with Hypixel's
wares (a Dream Defender refused away from its base, then called, going at an enemy and never a
teammate, walking home, gone after its time; a bed bug thrown at a wall and going at an enemy,
gone after 15 s; a magic milk that keeps a trap from springing until it wears off; a compact
tower, its walls, ladder and lift); and a duel to the dragons (the Dragon Buff, three dragons,
going at the enemy, never at their team, breaking a block placed and not the map, gone with the
round).

**Its items.** The shop shows every offer's goods as the item it is, in the shop as in the hand:
the golden apple, the leap feather, the instant tower (`pop_up_tower`), the fireball, the
bridge egg, the Dream Defender, the bed bug, the magic milk and the compact tower are items of
the game made for it (`assets/content/rustcraft/minigames.ron`, icons by
`tools/assetgen/generate_bedwars_items.py`); outside a game they do nothing, but for the golden apple, a
food of its own (Regeneration II, crafted from an apple in eight gold ingots). The rift pearl is
the game's tide pearl, and the shop names it so ("Tide pearl"): the game's rift pearl would fly
by itself. The shop draws enchanted
(`Ware::enchanted`, the gem and the tint of a slot) the knockback sword, the bow of power and the
upgrades of Sharpness, Protection and Haste; in the inventory, the hotbar and the hand, the items
the mod enchants (`players::enchant`) show their gem and their glint as any enchanted item.

## The Skyway

The Skyway (`games/skyway/`, La Haute Voie in French, 1 to 16 players) is a race like The
Maze, on the kit's race (`rustcraft_minigame_kit::race`, above): a course from a meadow into the
sky in four sections, each asking for one move of the mobility, with more gear at each checkpoint.
Its design is `docs/rfcs/skyway.md`. The rules are The Maze's: no fight, hunger, mobs, drops or
fall damage, adventure, a death eliminates no one, gates for a race of three or more, a round of
4 minutes at most (`TIME_LIMIT_SECS`), and the same standings and rewards.

**The pack.** `mod/common` (plain, tested natively), `mod/gameplay` and `mod/worldgen`, with
`maps/` (a saved map per module) and `runs/` (the reference runs).

| Item of `common` | What it is |
|---|---|
| `modules::build(section, variant)`, `TITLES`, `VARIANTS` | the twelve modules, three per section: La Piste (slides, long jumps, mantles, rolls), La Cheminée (chimneys climbed by kicks, ice), Les Îles crochets (swings from anchors, bounce mushrooms, a zipline), Le Grand Vol (a glide over braziers and ember rings). Each is 13 blocks wide, its **normal** line on rows 5 to 7 in the section's colour, its **expert** line on rows 9 to 11 in `purple_concrete`, both from its `start` mark to its `checkpoint` mark; `Module::feats` lists each move of each line with its cells |
| `Course::new(variants)`, `Course::of_layout(n)`, `layout()` | a course: the four modules lined up east of the gold start, each `start` against the pad before it; `layout = piste + 3·cheminee + 9·iles + 27·vol` (0 to 80) names it, its records and ghosts (`skyway-00` to `skyway-80`) |
| `Course::rests(k)`, `Build::rest`, `REST` | the rests of the section `k`, one or more on its normal line: three by three blocks of its floor in `light_blue_concrete` with a mark `rest_<n>` over them, where a fall past them takes back to (`Track::rest_at`). A rest counts for no rank, gate, score or gear, and adds no block: the runs, the medals, the records and the ghosts are the same with or without it. `skyway_runs.rs` checks that a runner put back on each one, standing, can run on to the checkpoint |
| `kit(checkpoint)`, `Gear`, `given_at`, `body(checkpoint)`, `loadout(checkpoint)` | the gear of each checkpoint: nothing at the start, the ice axes (a passive slot) from the first, the chain grapple (the active slot) from the second, the wings (the back) from the third; lent with the accessories of the body (grip gloves, slide greaves, crampon soles, and the knee pads until the axes take their slot) as one loadout, the accessory slots locked (`players::lock_accessories`); a fall gives it again. `server/tests/skyway_runs.rs` lends its runner the same |
| `layout_of_month(month)`, `month_of`, `round_layout` | the course of the month, the same on every server (December 2026 `skyway-53`, January 2027 `skyway-12`), and the course of a round: the month's unless an operator forced one |
| `medals(variants)`, `runs::RUNS`, `reference_ms` | the medals of a course from its reference runs (below) |
| `Route`, `Course::advanced()`, `Course::of(route, layout)` | the route a waiting room chose (the option `route`, `classic` or `advanced`) and its course |
| `advanced::STAGES`, `Stage`, `advanced::reference_ms`, `advanced_medals` | the thirteen stages of the advanced route (below): name, colour, loadout, the pieces its line needs, the key of its gear line; its times and medals |

**The modules and the runs.** Each module is built by its function of `modules.rs` and saved as
`maps/<section>-<variant>.ron`; the native tests check every move of `feats` against the physics
(`common::physics`, a copy of the game's numbers) and the map against its file. Each module has
two reference runs, `runs/<module>.ron`: steps of `(ticks, keys, look, slot, on)` (keys `W A S D`,
`R` sprint, `J` jump, `C` sneak, `U` use), which `server/tests/skyway_runs.rs` replays through
`simulate_player_actions` in an empty world, from the `start` mark to the checkpoint's zone; an
expert run touches `purple_concrete` at two steps at least, and is faster than the normal run.
To add or change a module:

1. Write its builder in `modules.rs` (a new variant: a new name in `TITLES`, and `VARIANTS` and
   `build` one higher), then `UPDATE_MAPS=1` on the native tests of `common` writes its map:
   `cd games/skyway/mod && CARGO_TARGET_DIR=../../../../target/mods/network-skyway cargo
   test -p common --target x86_64-unknown-linux-gnu --release`.
2. Write its two runs in `runs/<module>.ron`. `SKYWAY_ONLY=<module>` replays that module alone,
   `SKYWAY_TRACE=<module>` prints each input's feet, speed and state.
3. `UPDATE_RUNS=1 cargo test -p server --test it skyway_runs::` writes `common/src/runs.rs`, each
   module's times and the fingerprint of its map; `each_module_keeps_the_map_its_runs_were_recorded_on`
   fails until a changed module has new runs. Then `just build-mods skyway` and
   `server/tests/skyway_pack.rs`, whose courses name a few cells of their modules.

**The month and `/skyway`.** The course is the month's (`layout_of_month`, a splitmix64 of the
month): the gameplay lays it at setup, and again as the intro of a round of a new month begins
(`Game::on_intro`, before the camera flies over it; `on_start` lays it for a round with no
intro). `/skyway` (operators) shows the course and its modules, `/skyway <0-80>` lays another
between two rounds and keeps it round after round, `/skyway month` lays the month's again. A
change clears the old modules (`Arena::clear`), places the new ones, strings their zipline again
and lets go of the race's bests of the old course.

**The medals.** N is the course's normal time (its modules' normal runs) and E its expert time
(their expert runs), each plus the 140 inputs (2.24 s) of the sprints between them. The ember is
E, gold E × 1.45 / 1.15, silver N × 1.4 / 1.15, bronze N × 2 / 1.15, each rounded up to half a
second: `skyway-53` asks 40.5, 51.5, 58.5 and 83 s; over the 81 courses the ember is 38 to 44 s
and the slowest bronze 89 s.

**The advanced route.** The waiting room offers the option `route` (`/option route advanced`):
the classic course of the month, or the advanced route, always the same, laid for good at setup
in a lane of its own north of the classic one (`ADVANCED_START`, z −24). It has thirteen
sections, one module each (`common/src/advanced/<name>.rs`, saved as
`maps/adv-<nn>-<name>.ron`), twelve checkpoints and the finish, a round of 40 minutes at most
(`ADVANCED_TIME_LIMIT_SECS`), and records and ghosts of its own (`skyway-advanced`). Each stage
lends its own gear (`Stage::loadout`, locked as the classic kit, given again after a fall) and
asks for its moves: the body, the spring soles, the gust anklet, the dash bracer, the chain
grapple, the ice axes, the rocket boots, the gust bellows, the down cape and the anvil heels, the
light tether, the ziplines, then the wings; its title shows the stage's gear line
(`skyway.gear.adv.<name>`). A stage has an expert line in purple only where a shortcut is worth
it. Its run, `runs/adv-<nn>-<name>.ron`, also names its `kit` and the pieces it `needs`:
`skyway_runs.rs` replays the normal run again without each of them and expects it to fail, so a
stage cannot be run without the gear it is about. Its maps are written and its runs recorded as
the classic modules', and its medals come from its runs the same way (`advanced_medals`, the
transitions of thirteen sections): 3:42, 4:40, 5:13 and 7:27.5.

**The hub's catalogue.** The game is `skyway` in `hub/network.example.toml` (1 to 16 players,
`participation` 2, `finish` 5, `best_time` 10). The live hub reads that file only for its first
version of the catalogue; for a hub deployed before The Skyway, the migration
`hub/migrations/0031_skyway.sql` publishes the version in use again with the game after the
others (and adds it to the draft), as `0030_bedwars.sql` did for Bed Wars. Nothing is left for
an admin to do; one who took it out in the web admin keeps it out, since the migration runs once.

The servers of the network that start after that queue it (its image must hold the
pack, built by `just build-mods skyway` as the Dockerfile does); a game added at the end of the
list moves the featured weeks of the seasons after it.

**The lobby.** It has its islet on the ring, east of the Heart (the one of Trapline, a game
removed), and the École de l'Élan stands on a terrace of The Maze's islet (see "The hub: Le
Brasier"). `server/tests/skyway_pack.rs` plays rounds on two courses
(the kit per checkpoint, the falls, the zipline, the ghosts, `/skyway`) and one on the advanced
route (each stage's gear, its ghost), `skyway_runs.rs` replays the runs of both routes, and the
native tests of `common` check the modules, the 81 courses and their medals.

## La Ligne Rouge

La Ligne Rouge (`games/redline/`, The Red Line in English, 1 to 8 players) is a kill-to-move
speedrun over the void, on the kit's race (`rustcraft_minigame_kit::race`, above): each section of
a circuit holds fragile targets, struck down by one blow, and ends on a red gate, the red line,
that opens once each of them is down. A checkpoint counts only past it, and the finish only with
every target of the circuit down. Each kill gives the runner its moves back at once, in the air
too (`players.recharge-moves`, `docs/MODS.md`): its air jump and its dash, and the widest gaps,
the **chains**, are crossed only by striking their targets on the way. The rules are The Maze's
(no fight, hunger, mobs, drops or fall damage, adventure, gates for a race of three or more, a
round of 4 minutes at most), the slide, the mantle and the wall kick on.

**The kit.** The loadout, lent and locked from the box on: the Dash Bracer (the active slot),
the Gust Anklet, the crampon soles, the grip gloves and the slide greaves (the four passive
slots); in hand a dagger, a bow and 32 arrows, given again at each checkpoint, fall and respawn.

**The targets.** `redline_target` (`assets/content/rustcraft/minigames.ron`), a mob of one health
with no behaviour, `body: Flyer`, which the gameplay spawns and pins (`mobs.spawn`, `mobs.pin`)
where the circuit says, once its chunk is there. A target is down when its health drops (the
dagger, an arrow) or when its runner runs into it (`common::runs_into`, the body swept from one
tick to the next, so a dash of more than a block a tick does not pass through); one gone with no
blow seen counts if its runner is within 48 blocks (an arrow finished it), and stands again later
if not (its chunk went). Each kill: `recharge-moves`, a sound that climbs with the combo, the count
in the action bar; the last one of a section opens its gate (a title, a crash).

**Lanes.** Each player runs its own copy of the circuit, in a lane of its own
(`common::lane_origin`: 8 lanes a circuit, 16 blocks apart along z, the circuits taking turns, so
that the first lane of each is by the box). The race puts the players on their starts in the
order of `ctx.alive()`, which is the order of the lanes (`common::Round`, the kit's `Track`, with
`lane_respawn`, and the per-runner `checkpoint_of` and `action_bar_for` the race calls). A fall takes a
runner back to its last checkpoint, and the targets of its section and those after stand again
(`Lane::fall`), their gates closed; the gates of the sections it closed stay open.

| Item of `common` | What it is |
|---|---|
| `physics` | the moves the circuits are built on, copied from `shared::players` (gravity, jump, sprint, slide and long jump, mantle, wall kick, the air jump, the dash: 25 b/s for 200 ms, out at 9, cooldown 1.2 s): `fly` flies a plan of moves (air jump, dash, kill) a millisecond at a time; `chain(kills)` lays a chain from a reference flight at 85 % of the game's speeds (`CHAIN_SLACK`), each target where it dashes through it, 0.2 s to react after each kill; `reach_without_kills` bounds from above what every move at once reaches with no kill (two dashes, a ground one off the edge and the air one its cooldown allows, the coyote time, the air jump, a mantle catching the far edge: 21.6 blocks) |
| `course::Build`, `circuits()` | the three circuits, built step by step in the coordinates of a lane: floors three wide (`white_concrete`, `red_concrete` at an edge to take off from), leaps (`Leap::Sprint`, `Long`, `AirJump`, `Dash`), walls a mantle climbs, chimneys climbed by wall kicks (The Skyway's), chains of two or three kills, and targets on the runway, hanging over a dash's gap, along a chain, or aside over the void for the bow (`TargetKind`). Each section ends on its gate (`red_wool` panes in a `black_concrete` frame, opaque and frankly red from afar) and a light blue checkpoint, the last on the gold finish. **La Ligne** (`ligne`), **Le Fil** (`fil`), **La Crête** (`crete`): about 30 s each for a clean run, 13 to 17 targets |
| `Map` | the glass box at the spawn and every lane of every circuit: what the worldgen lays, a region a lane, the gates closed; each circuit's cells laid out in a box of its own, read by index for every cell of a chunk |
| `Lane` | a runner's targets (`Standing::Pending`, `Up(mob)`, `Down`) and its open gates: `strike`, `fall`, `counts(checkpoint)` |
| `medals(circuit)` | from the circuit's clean run at the game's speeds (`par_secs`): the ember ×1.15, gold ×1.4, silver ×1.8, bronze ×2.5, rounded up to half a second |

The circuit is the option `circuit` of the waiting room (`redline.circuit.*`); its records and
ghosts are `redline-<circuit>`, recorded and played alone only (`has_ghosts`): a run recorded in
one lane would play in another. Alone, a finish with a medal is a victory and anything else a
defeat (`Game::verdict`), never the kit's draw of a round nobody won; in a race, the winner wins
and the others lose.

**Tests.** The native tests of `common` (`tools/dev/check.sh`) fly every leap of every circuit
against its move, check every wall and chimney, cross every chain with its kills and never
without, strike every target with the flight that should, and check the lanes, the gates, the
checkpoints, the medals and the bookkeeping of a lane. `server/tests/redline_pack.rs` plays a run
alone (the checkpoint shut while targets stand, a blow and a run-into, the moves given back, the
gate opening, a fall standing the section's targets again, the finish only with every target down,
the ghost, the results and the victory), a run alone the clock ends short of the finish (a
defeat, not a draw), and a race of three (a lane each, kills that count for their runner
only, the first gate shutting the last one out).

**The hub.** The game is in the hub's catalogue (1 to 8 players, `participation` 2, `finish` 5,
`best_time` 10, added by `hub/migrations/0042_outer_ring_games.sql`) and has its islet on the
outer ring of Le Brasier; the bench opens it too (`just bench redline`, and the *Mini-game bench*
of the main menu, from `games/*/mod/`).

## Skyblock

Skyblock (`games/skyblock/`, Skyblock in both languages, 1 to 8 players, always a single
round: no Match) is a race of islands over the void. Every player, or every pair, starts on the
same tiny island, with a tree, a stone generator and a merchant: mine, farm, smelt, trade, take on
challenges and the sky's orders. Every block placed on the island raises its level, and the
highest level wins when the clock runs out. Its design is `docs/rfcs/skyblock.md`.

**The rules.** No PvP, no hunger, no mob spawning, no fall damage, the items dropped, a warm
morning held (no daylight cycle, no weather), no accessory (an empty loadout: nothing flies from
one island to another). The players play in Survival inside their island's build zone. Feet below
16 blocks under the islands (`FALL_Y`) are brought back to their island's spawn by the winds, with
what they carry, slowed 2 s (`skyblock.fell`); a death respawns on the island, never out.

**Modes.** The option Players per island (`skyblock.option.team_size`, `/option team_size
solo|duo`, `common::TEAM_SIZE`) puts one player on an island (`solo`, the default) or two
(`duo`), eight islands at most, the players dealt in blocks of their order of arrival
(`Mode::of`, `team_of`). The option Length (`common::LENGTH`) plays 10, 15 (the default) or 20
minutes; the timeline scales with it. The option Bots fills the islands nobody holds (below).

**The map.** A saved map built in code (`common::map`, `maps/skyblock.ron`), laid by the kit's
`Arena` in a void world and put back before each round: **Le Comptoir** in the middle (a deck of
radius 7.5 on stone, ringed with slate and eight low lanterns, where the players wait and the spectators watch) and eight home
islands on a ring of radius 52, every 45 degrees, each turned to face the middle. A home island is
an L of grass over two layers of dirt and a ragged rock underside, its edge marked with the wool of
its team, with an oak tree, the merchant's stall (a farmer pinned at his counter, `pin_mob`, open on three sides under an
awning striped with the team's wool) and the **generator**: a cell over a water source, beside a
lava source walled and lidded with glass, its glow seen from the spawn.
The engine's flow fills the cell with cobblestone again and again; the mod watches it each tick,
and when cobblestone formed there, the island's forge may turn it into an ore at once. The basin is
kept out of the build zone and put back each tick if anything changed it (a bucket fires no hook);
a block placed in the generator's cell is taken back to its placer's hand. The islands nobody holds
are taken away for the round (`world.fill`).

**The build zone.** A box of radius 11 about the island's centre, from 14 under its top to 24 over
it, less the basin and the stall (`Island::build_zones`, cut into boxes for
`players::set_build_zones`); the upgrade Expansion takes the radius to 14, then 17. The islands are
40 blocks apart: two zones never touch.

| Forge tier | Cobblestone | Coal | Copper | Iron | Tin | Gold | Diamond |
|---|---|---|---|---|---|---|---|
| 0 (start) | 100 % | – | – | – | – | – | – |
| I | 84 | 8 | 5 | 3 | – | – | – |
| II | 72 | 9 | 6 | 7 | 3 | 3 | – |
| III | 61 | 9 | 6 | 10 | 4 | 7 | 3 |
| IV | 50 | 10 | 6 | 12 | 5 | 10 | 7 |

The ores drop as the engine has them (`ores.ron`): coal and diamonds themselves, the others their
ore, to smelt; iron and tin need a stone pickaxe, gold and diamonds an iron one. The roll is a
draw of the round (`Draw`, SplitMix64), seeded at its start.

**The economy.** The currency is the **sky coin** (`sky_coin`, "Pièce céleste"), an item of the
game. A right click on the merchant opens the shop (`client::set_shop`); each click runs `/buy
<id>` within 6 blocks of the island's own merchant. A start kit: a wooden pickaxe, three rye, an
oak sapling, two compost.

| Tab | Offers (coins) |
|---|---|
| Challenges | the sky's order while one is open, then the 24 challenges (below) |
| Sell | cobblestone ×16 (2), oak logs ×8 (2), oak planks ×32 (2), rye ×8 (2), carrots ×8 (3), potatoes ×8 (3), berries ×8 (2), cactus ×8 (3), coal ×4 (2), copper ingots ×2 (2), tin ingots ×2 (3), an iron ingot (3), a gold ingot (5), a diamond (12) |
| Buy | spruce, acacia, jungle and willow saplings (4), an apple sapling (6), rye ×4 (1), carrots ×2 (2), potatoes ×2 (2), a berry bush (3), a cactus (3), compost ×4 (2), dirt ×8 (2), sand ×8 (3), a water bucket (6), a lava bucket (10), torches ×8 (2), a cow (12), a chicken (8), a sheep (12): an animal is called onto the island |
| Upgrades (for the island) | Forge I to IV (8, 20, 40, 70), Expansion I and II (15, 35), Fertile winds I and II (12, 30: a gust every 20 s, then 10 s, grows each crop of the zone a stage and each sapling into its tree one time in three) |
| Showcase | iron block (12), gold block (25), diamond block (80) |
| Travelling merchant (90 s, see the timeline) | diamond pickaxe (24), iron pickaxe (10), a cow egg (6), two chicken eggs (6), the next Forge tier at half price |

Nothing is bought back dearer than it sells (a native test): no loop of coins.

**The level.** A team's score is its points, shown as its level (100 points a level, with the
percent to the next). Each block a player places in its zone adds its points, each broken there
takes them back (`on_block_placed`, `on_block_broken`); the map's own blocks are worth nothing,
so breaking them never loses any. Diamond block 400, gold 120, iron and bronze 60, tin 50, copper
40, coal 30, obsidian 10, furnace, crafting table, chest and barrel 5, stone, hewn stone, brick
wall, glass, slate and limestone 3, logs and wool 2, every other block 1, and the plants, liquids,
torches and saplings nothing (`common::points`). The challenges and the orders add theirs.

**Challenges.** The first tab of the shop lists 24 challenges in four tiers; the Novice is open,
and a tier opens once four of the one before are done (`challenges::TO_OPEN`, told in the chat). A
**delivery** is an offer: its cost the items asked, its goods the reward, its line the points ("+50
level points"). A **milestone** is reached by itself, looked at each second: a block placed in the
zone, a level, a tier of the forge or of Expansion, two animals on the island (cows, chickens and
sheep within 16 blocks of its top); its card shows what it asks and is greyed. A milestone of a
tier still locked waits for it to open. Each is done once per team: its points go to the island,
its reward to the player who delivered it (to the team's first player for a milestone); the team
hears a chime, sees a title and reads it in the chat, and a Master challenge is told to everyone.

| Tier (points each) | Challenges: asks → reward |
|---|---|
| Novice (50) | Stonecutter: 64 cobblestone → 8 coins; Lumberjack: 8 oak logs → 2 spruce saplings; First fire: a furnace placed → 8 torches; Farmer: 16 rye → 4 carrots; First forge: Forge I → 4 compost; Homestead: level 1 → 16 dirt |
| Artisan (100) | Smith: 8 iron ingots → a water bucket; Baker: 8 rye bread → 8 compost; Herder: two animals → a sheep egg; Collier: 16 coal → 10 coins; Storekeeper: a chest placed → 16 sand; Bellows: Forge II → 10 coins |
| Explorer (150) | Goldsmith: 8 gold ingots → 16 coins; Coppersmith: 16 copper ingots → 12 coins; Tinsmith: 8 tin ingots → 12 coins; Gardener: 32 carrots → an apple sapling; Surveyor: Expansion I → an iron block; Rising island: level 10 → a gold block |
| Master (250) | Diamond island: a diamond block placed → 20 coins; Jeweller: 8 diamonds → a diamond block; Great forge: Forge IV → a gold block; Horizon: Expansion II → 2 diamonds; Sky high: level 25 → a diamond block; Harvest lord: 64 potatoes → a gold block |

**The sky's orders.** Five times a round, an order is posted to every island at once (a title, a
sound, the chat): the first team to deliver it at its own merchant (its offer heads the tab of the
challenges, drawn enchanted) takes its points and a rare reward, the second half the points and no
reward; it closes after the second, or after 2 minutes (sooner when the next order or the end comes
first), and the chat tells who took it. Each round draws its five among those of their stage
(`timeline::draw_orders`), each feasible by then: 32 cobblestone, 4 oak logs or 16 planks first;
4 coal, 8 rye or 4 glass; 4 iron or copper ingots or 4 rye bread; then 3 gold ingots, 10 iron
ingots, 4 tin ingots, a diamond or 16 carrots for the last two. They are worth 100, 150, 200, 300
and, the last one, double: 600; their rewards are 12 coins or two apple saplings, an iron block, a
gold block, a diamond block.

**The timeline** (`common::timeline`, written for 15 minutes and scaled to the length; the events
last as long whatever the length):

| 15 min | 10 min | Event |
|---|---|---|
| 2:00 | 1:20 | order 1 |
| 4:00 | 2:40 | **Starfall**: for 30 s, a star falls on every island every 1.5 s, over a cell of its top: coins, coal, rye, carrots, potatoes, copper, iron and tin ore, now and then gold ore or a diamond |
| 5:00 | 3:20 | order 2 |
| 7:30 | 5:00 | **The travelling merchant**: for 90 s, a sixth tab of rare wares in every shop |
| 8:00 | 5:20 | order 3 |
| 10:00 | 6:40 | **Fertile winds** for everyone, 60 s: every island grows as with Fertile winds II |
| 11:00 | 7:20 | order 4 |
| 13:00 | 8:40 | **The last order**, worth double |
| 15:00 | 10:00 | the end: the highest level first, ties sharing their place |

Each event opens with a title, a sound and a line in the chat, and its end is told in the chat.

**What shows.** A label over each island (`scenery::set_label`): its team and its level. The bar
at the top: each island's level in its colour (six at most, the viewer's among them) and the time
left; while an order is open that the viewer's island has not delivered, its seconds left as the
clock (in red) and the order as the objective (`skyblock.hud.order.*`). The side panel: the time
left, the viewer's level and percent, its forge and coins, its challenges done and the next two,
the order open (its seconds, or who took it first), the next moment of the timeline, then the
islands, the best first, as many as there is room for in 15 lines, the viewer's always. The intro
card (`skyblock.intro.*`) over the kit's camera turning over the ring (`stage` is Le Comptoir,
`stage_radius` the ring and 8); at the end the winners are sent home, and the camera turns about
them on their island for 5 s (`winners_secs`). The results read each one's level as
`level.percent` (`skyblock.results.line`); `Game::stats` reports `level`, `challenges` (of its
island, done in the round), `orders` (delivered, first or second), `ores` (mined from a
generator) and `coins` (earned by sales). The hub's trophies read them: a challenge tier (4
challenges in a round), level 15, 10 wins; its daily challenge sums the challenges.

**Bots** (`mod/gameplay/src/bots.rs`). The option Bots fills the islands nobody holds. A bot
plays a beginner's island: it mines its generator standing beside it (`Island::mine_stand`,
re-issuing `mine` while the cell holds stone or ore) and picks up what pops out; keeps its first
64 cobblestone for the Stonecutter; delivers at its merchant (through the game's `/buy`, no shop
on screen) any challenge or order it holds the items for; sells its ingots, coal and diamonds
(those not wanted by a challenge open to it), and its cobblestone past what it keeps, a batch sold
and the next laid in turns while it wants coins; buys the next Forge tier, and Expansion once its
island fills its zone; lays its furnace and plants its saplings on spots of its island; and widens
its island with dirt, then cobblestone, a cell at a time from the middle out, each laid from the
edge of a cell of the island or laid before (`Island::widen_cells`); a cell that does not take its
block in 6 s is left for the round. Bots have no crafting: every 12 s the gameplay gives a bot
what its crafting would (`common::bots`: a stone pickaxe for 3 cobblestone, a furnace for 8 until
it laid one, an iron pickaxe for 3 iron ingots from Forge II, then an ore smelted or three rye
baked once its furnace stands), and puts its hotbar in order (its best pickaxe, the blocks it
lays, its furnace or a sapling; its inventory is emptied and given again from `bots::HELD`). Now
and then a bot stands still a moment (`bot_ai::hesitation`), a weak or tired one longer: its
level grows as a beginner's, below a player who farms and builds. Bots report no stats.

| Item of `common` | What it is |
|---|---|
| `islands`, `island_of`, `Island`, `TEAMS`, `ISLAND_ORDER` | the eight islands of the ring and their frame (`at`, `local`), spawn, merchant, generator and basin, top, region and build zones (`build_zones`, `kept`, `in_zone`); the teams (Braise, Givre, Jade, Amethyst, Copper, Bone, Rose, Sun), their colour, tag and wool, in the order they take the islands |
| `cell`, `map`, `marks`, `saved_map` | the map, built in code and kept as `maps/skyblock.ron` (a test checks the file is the code's, `UPDATE_MAP=1` writes it again); its marks name Le Comptoir and each island's spawn, merchant and generator |
| `ORES`, `FORGE`, `forged`, `Draw` | the forge's table and its roll |
| `points`, `valued_blocks`, `level`, `placements` | the points of a block, the level, the ranking |
| `next_stage`, `GROWING`, `SAPLINGS`, `sapling_tree`, `tree_cells` | what the Fertile winds grow |
| `shop` (`Ware`, `Tab`, `Offer`, `Upgrades`, costs) | the shop: each ware's tab, goods, cost and tier for an island |
| `challenges` (`CHALLENGES`, `Tier`, `Goal`, `Done`, `Progress`) | the challenges, their tiers and what opens them, the milestones read from an island |
| `timeline` (`timeline`, `next`, `Event`, `ORDERS`, `draw_orders`, `order_points`, `STARS`, `TRAVELLER`) | the timeline scaled to a length, the orders and their points, the stars and the travelling merchant's wares |
| `bots` (`mine_stand`, `shop_stand`, `widen_cells`, `sapling_spots`, `furnace_spot`, recipes, `HELD`) | what the bots read of an island and what their crafting gives |
| `Mode`, `per_team`, `length_secs`, `sidebar`, `Life`, `Mine`, `Row` | the modes and lengths, the side panel |

**The cost of a tick.** With its islands filled by bots, the mod's calls take about 1.2 ms a tick
on average and 7 ms at worst on the debug server of the tests (they took 3 to 6 ms on average at
the end of a round, and past 20 ms when the Fertile winds blew on every island; the budget is
20 ms, `docs/MODS.md`), because the work that grows with the round is kept out of the tick: the
widening of each island is worked out once (`bots::widening`) and a bot's tick reads its cells
from the one it found last (read again from the first once a second, and when a player places or
breaks a block of the top level); a bot counts each item once in its tick; the items and blocks
named are looked up once in the instance; the gusts of the Fertile winds fall a tick apart from
one island to the next, and the bots' crafts two ticks apart, not all in one tick. The opt-in
test `bots_pack::skyblock_tick_times` plays a round with an island for each habitant and prints
the time of each tick (`--ignored --nocapture`).

**Tests.** The 19 native tests of `common` check the saved map, the islands apart and their
cells, the zones (never touching, at most 32 boxes), the generator (cobblestone, never obsidian),
the forge's rows, the draw, the points, the dealing of the players, the shop and its ids, the side
panel, the winds, the challenges' tiers and milestones, the timeline for each length and its
orders never overlapping, the orders drawn per stage, the stars and the travelling merchant's ids,
and the bots' cells. `server/tests/skyblock_pack.rs` plays two islands (the map as saved, the kit,
the islands taken away, the generator and its basin kept, the forge's ores, sales, purchases and
refusals, an animal, Expansion, the level, a fall, a death, the results and stats, played again),
a pair sharing an island and its upgrades (the Fertile winds and a tree grown), and a round of
challenges and orders (a delivery done once, a tier locked then opened, milestones reaching
themselves, the first order taken first and second and closed, the Starfall's stars, the
travelling merchant and its half-price Forge, the Fertile winds for everyone, the results with
their points and stats); `server/tests/bots_pack.rs` plays a short round alone with a bot, which
mines, widens its island and wins.

**The network.** The hub's catalogue holds `skyblock` (1 to 8 players, `participation` 2, `win`
10; migration `hub/migrations/0036_skyblock.sql`), its three trophies and its daily challenge; the
lobby has its islet, the tenth of the ring (see "The hub: Le Brasier").

## The Orb

The Orb (`games/orb/`, L'Orbe in French, 2 to 8 players) is spell football, made to show
every spell of the wizards (`docs/rfcs/orb.md`): Braise (west goal) and Givre (east goal) push
the orb of ether, a mob of the engine (`MobKind::EtherOrb`, `server/src/mob/orb.rs`) that only
spells, blows, blasts and bodies move, into the other side's goal.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `surface`, `toward`, `side_of_x` | the stadium: a grass pitch of 61 by 35 (`HALF_LENGTH` 30, `HALF_WIDTH` 17, `grass` over 4 of `dirt` over `bedrock`), a `white_concrete` line across its middle, eight `rune_stone`s in the grass round the centre spot (the ritual circle, `RITUAL_STONES`), walls of `polished_basalt` 10 high (`WALL_HEIGHT`, the 3 lower courses solid, glass over them), each end wall in its side's concrete with a mouth of 9 by 5 framed with `gold_block`, on a box 4 deep netted with its side's stained glass; north over the wall, the glass gallery where the players wait and the spectators watch. Mirrored across `x = 0.5` (`u`, the distance toward a side's goal) and across `z = 0.5` |
| `restore`, `slabs`, `shields` | what a match lays again after each goal, as boxes of at most `FILL_CELLS` (the air over the pitch and in the goals up to `CLEAR_HEIGHT` 30, the dirt, the grass, the line, the runes: about 75 000 cells, under a tick's quota); the boxes no blast breaks (`world::set_blast_shields`): the walls, the goals, the gallery |
| `kickoff`, `comeback`, `orb_spawn` | the places of a kick-off in a side's half (a forward, a keeper, wings; a duel 12 from the line), facing the other goal; where a wizard knocked out comes back, before its goal; where the orb drops in, over the centre spot |
| `check_orb` | where the orb's centre is: in play, wholly past a goal line inside its mouth and box (`Goal(side)`, against that side), or out of the stadium (`Out`) |
| `Touch`, `scorer` | the touches of the orb the match keeps; the scorer is the last toucher, with an assist for the last other toucher of its side within `ASSIST_SECS` (10) before; a last toucher of the conceding side is an own goal |
| `decided`, `golden_goal`, `left_ticks`, `overtime_left`, `goals_needed`, `placements`, `won`, `sceptre_side`, `sidebar` | the first side to the option Goals (3, 5 or 7) wins, or the side ahead after `TIME_SECS` (6 minutes of play: the clock runs only while the orb is in play), a tie playing a golden goal for `OVERTIME_SECS` (2 minutes), then a draw; the side with fewer wizards holds the sceptre; the side panel with the score, the time and each wizard's goals, assists and knock-outs |

The match arms each wizard (`Host::set_slot` with a `wizard_staff`, or the `ember_sceptre` for the
smaller side, `Host::set_glyphs` with every glyph, `Host::set_ether` 100 or 150, health and food
whole) at each kick-off and each comeback; `Game::reset` takes the glyphs back. A kick-off puts
the wizards in their halves, a 3-2-1, then the orb drops (`Host::spawn_mob`). Each tick of play
the match reads the last toucher (`Host::touched_by`) into its touches and the orb's place
(`Host::mob_position`): a goal is a title for everyone (`orb.goal` or `orb.own_goal` over
`orb.goal.score`), `ui/victory` to the scoring side and `ui/refused` to the other, a line in the
chat with the assist, a harmless blast in the net (`Host::explode`), and after `GOAL_SECS` (4 s)
the pitch laid again and the next kick-off; an orb out drops again over the centre after
`OUT_SECS` (2 s), a lost one at once. A wizard killed by the other side counts a knock-out for
its killer, and comes back at once before its goal (`Host::respawn`, its spawn set by
`Host::set_spawn`). The rules: the fight (the kit's teams spare a side), blasts that break the
pitch, no hunger, mobs, drops, fall damage, day cycle or weather; of the moves, the slide and the
roll lent (`loadouts::RUNNER`), no wings, grapple, zipline, climb or runes. Its ceremony: the
card's goal and three rules (`orb.intro.*`), the bar of the time (red in the last 30 s and in the
golden goal) and the goals of each side, and in the results the goals of the player's side.
The stats for the hub: `goals`, `assists`, `knockouts`. Its native tests check the stadium and
its symmetry, the restore against the worldgen's cells and the fill quotas, the goals and the
outs, the scorer and the assist, the clock and the golden goal; `server/tests/orb_pack.rs` plays
a duel (the stadium, the rules, the kick-off and its arms, a goal that lays the pitch again, an
out, an own goal, a knock-out and its comeback, five goals, the results, the stats and the way
back to the lobby) and two against one (the sceptre, an assisted goal, a match ended by the
clock). No bots yet (casting is no order of the bots). Its islet is on the outer ring of the
lobby, and the bench opens it.

## Bombercraft

Bombercraft (`games/bombercraft/`, Sapeurs in French, 1 to 8 players) is a maze of bombs:
the sappers drop bombs that blow in a cross, break the crates, set off the other bombs and kill
the sappers in their arms. Together, the last sapper standing wins (a versus); alone, the sapper
holds out against waves of mobs for points until the clock runs out (the arcade).

| Item of `common` | What it is |
|---|---|
| `layout`, `Arena`, `world_block`, `region()`, `surface` | the arena: a grid of cells of one block, `SIZES` 15, 19 or 23 a side, walled (`polished_basalt`, `WALL_HEIGHT` 4) with an `obsidian` pillar on each even cell (the checkerboard), crates (`brick_wall`) on `CRATE_PERCENT` of the free cells, `HIDDEN_PERCENT` of them over a power-up; a floor of two slates in a checkerboard. The worldgen lays the largest arena empty, and over its middle the glass gallery where the players wait and the spectators watch |
| `spawns`, `starts`, `safe_zone` | the starts of up to 8 sappers (the corners, then the middles of the sides), each with its L (or T) of free cells and the cells round the corner at the end of each arm: a first bomb dropped at the start, whatever its range, leaves a shelter there |
| `cross`, `detonate`, `due`, `Bomb`, `Blast` | a bomb blows `FUSE_TICKS` (2.5 s) after it is dropped, in a cross of its owner's range: a pillar or a wall stops an arm, the first crate, bomb or power-up in it burns and stops it; a bomb in the arms blows at once with its own range and owner (the chain); each bomb blown goes back to its owner's hand |
| `PowerUp`, `Kit` | the power-ups a crate hides: a bomb more (`MAX_BOMBS`), a block of range more (`MAX_RANGE`), speed (Swiftness, `MAX_SPEED`) and a shield that takes one blast; each on its pad of concrete, with a crystal and a floating name. The option Start gives the classic kit (1 bomb, range 2) or a boosted one |
| `shrink_order`, `shrunk_by` | the versus' sudden death: from `SHRINK_FROM_SECS` (90 s of the 150) the arena closes from its outer ring in, cell after cell, a yellow floor warning of each, the 3 by 3 in the middle spared; a sapper on a cell that closes is crushed |
| `Mode`, `size_of`, `is_over` | the option Mode (auto: alone the arcade, together the versus) and the option Arena (auto: small up to four, medium past); a versus ends with one sapper left, an arcade at its clock (`ARCADE_SECS`, 3 minutes), both when nobody is left |
| `Foe`, `wave`, `foe_cells` | the arcade's waves: Gnawers, Stumplings, then Rollers, one more each wave, at least `FOE_DISTANCE` cells from every sapper; a wave cleared gives `WAVE_POINTS` times its number, and the next comes `WAVE_BREAK_SECS` later |
| `versus_places`, `arcade_places`, `sidebar` | the standings: the last standing first, then the last out (a versus), or by points, won by who is standing at the end of the clock (the arcade); the side panel with the clock, the wave, each sapper and the viewer's kit |

The bombs are TNT in the hotbar, as many as the sapper may still drop: a right click (the gameplay
wraps the kit's `MiniGame` to hear `use_item`, as Collapse does) lays a TNT where the sapper aims,
as a block would be placed (`ItemUseEvent::against`), on the floor of that cell if it is free (at
its feet when it aims at nothing within reach), and primes it without a blast (`Host::prime_tnt`),
so that it blinks and hisses; at its time the gameplay lights fire blocks along the arms for
`FLAME_TICKS`, with a harmless blast at each bomb for the flash and the boom (`Host::explode`). The
flames are the game's: every sapper has Fire Resistance, and a sapper on a burning cell is killed
and counted to the bomb's owner: its health down to 1, a blast of its own on its body
(`STRIKE_POWER`, which reaches no other body) takes the last point, so that it dies blown up, as the
death screen says; one crushed by the closing arena dies of `Host::set_health(0)`, which the screen
calls the void, the API having no crushing. A sapper hit still counts until its death is told: the
round ends after the kit kept the moment for the replay and brought it back to the gallery
(`Ctx::eliminate`, `Host::respawn`), never with the death screen over the results. The rules: no
fight, blast that breaks, hunger, mobs of the world, drops, fall damage, day cycle or weather, no
move that leaves the floor of the maze, and no accessory. Its ceremony: the card's goal and three
rules (`bombercraft.intro.*`), the bar of the clock (red in its last seconds and in the sudden
death) and each sapper's kills (or points), and in the results the kills (or points), with a verdict
of its own in the arcade (`Game::verdict`): a victory standing at the clock, a defeat caught before
it, never a draw. The stats for the hub: `kills`, `crates`, `power_ups`, and `waves` in the arcade.
Its native tests check the grid, the starts and their shelters, the cross, the chains, the power-ups
and the kit's caps, the sudden death, the waves and the standings;
`server/tests/bombercraft_pack.rs` plays a versus of three (a cross that kills, blown up, a
neighbour out of the arm unhurt, a chain, the bombs given back, a sapper on its own bomb, the
results, everyone brought back under them), an arcade alone (the waves, their kills, a power-up
picked up, the clock), a sudden death that crushes a sapper, a bomb laid where its sapper aims, and
the game on the bench's server, where a client's right click drops a bomb that blows and loses the
arcade, a defeat. No bots yet. The hub's catalogue holds it (1 to 8 players, `participation` 2,
`win` 10, `hub/migrations/0042_outer_ring_games.sql`), its islet is on the outer ring of the
lobby, and the bench opens it.

## The Chambers

The Chambers (`games/chambers/`, Les Chambres in French, 1 to 8 players) is a race of
the portal gun: five test chambers crossed with portals, fast, and the fewer shots the better.
Its walls are `portal_proof_plating` (the content flag `portal_proof`, `docs/reference/content-format.md`): a
portal opens on the white panels (`white_concrete`) alone, so the map says where the shots go.

| Item of `common` | What it is |
|---|---|
| `Cell`, `Chamber`, `Build` | a chamber as a grid of cells: plating (the walls, dark, no portal), panels (white), glass (the roofs, the windows, the walls seen through), the airlock (`light_blue_stained_glass`), gold (the start's airlock and the finish) and the mark of the expert line (`purple_concrete`); its panels with the way they face, its moves, where each panel is shot from, its stuck zones (the bottom of each chute), its fall line. `Build::chute` digs a well a portal wide (2 by 3, its long side along z, as `fit_portal` lays a floor portal shot along z) with a panel at its bottom; `Build::shell` the walls, the glass roof and the airlock with its doors |
| the five chambers | Traversée (`crossing`: a pit and a glass wall past it, a panel on the wall at hand and one across seen through a window, walked through), Premier fling (`fling`: down a chute onto its panel and out of a panel high on the entry wall, over a gap no jump crosses, onto a lower floor), Cascade (`cascade`: a well with a door at its floor and a ledge at its top; a first fling from the door lands on the ledge, short of the far floor, and a second from the ledge, down the same well, flies twice as far), Couloir vertical (`vertical`: a ceiling panel seen through a window of a partition, a chute under it, and a column whose floor panel shows through a slot at its foot, open at the top onto the exit floor) and La Finale (`finale`: the normal line flings onto an island whose chute throws the player up over the wall onto the gold; the expert line, marked in purple before its deeper chute, flings out of a panel very high on the entry wall straight to the gold) |
| `Move`, `fall_speed`, `Chamber::line_secs` | the moves of a line (walk across, drop, fling out of a wall, rise out of a ceiling) and the time of a line: each fling's speed is that of its fall, `sqrt(2 g h)`, turned by the pair of portals |
| `Course`, `LANES`, `Course::lane_x` | the five chambers in a row along z, each a little higher or lower than the last, joined by their airlocks, repeated in eight lanes 16 blocks apart along x, and the glass box at the spawn where everyone waits |
| `Course::medals`, `ideal_ms` | from the ideal lines: ember halfway between the normal and the expert line, gold 1.3 times the normal one, silver 1.8 times, bronze 2.6 times, each rounded up to half a second |
| `impl Track for Course` | the kit's race (`race`, The Maze): the checkpoints are the airlocks of the chambers 2 to 5 and the gold of the finish, a fall under the fall line of a chamber takes back to its airlock in the player's lane (`Track::lane_respawn`), and only a race of one has ghosts (`Track::has_ghosts`): a run recorded in one lane would play in another |

Each player runs in a lane of its own, so that no portal of another blocks it: the course is laid
eight times, the race puts each in its lane (`Race::lane`, the rank of its start), and its
falls take it back to its lane's airlock. A race of three or more has the gates of the kit; the
spectators and the podium are the kit's. Everyone plays in Survival with an empty build zone
(`Host::set_build_zones(Some(&[]))`): the portal gun fires only in a game mode that may build,
and nothing can be broken nor placed. The rules are off (fights, hunger, fall damage, mobs,
drops, and the moves of the engine: slide, mantle, wall kick, wings, grapple, zipline, blink,
climb).

The gameplay:

- each player gets a `portal_gun` in its first slot, back if it drops it;
- reaching an airlock, falling, or leaving clears its portals (`Host::clear_portals`, the
  emancipation grid), and a title names the next chamber with a hint;
- it counts the shots that open a portal, from `Host::portals` read each tick: the count is on
  the action bar beside the clock (`chambers.bar`), on the side panel, in the chat at the
  finish, on the result line after the time or the airlocks ("1:23.4 · 7 portals, gold
  medal", "2/5 · 4 portals") and in the round's stats (`portals`);
- a player stuck at the bottom of a chute 2 s (no way out but a portal it cannot aim) goes back
  to its airlock;
- a player alone who beats its best sees its run played back at half speed from the finish
  (`Race::best_ghost`, `Host::play_replay`), and races the ghost of its best (course
  `chambers-1`). The kit's replay of the round (`Settings::replay_secs`) stays off: it records
  the last seconds after `on_start`, over the race's recording of the ghost.
- alone, the results say a victory at the finish and a defeat when the clock stopped the run
  (`Game::verdict`), not the kit's draw of a round nobody won; a race keeps the kit's verdict.

Its native tests (`common/src/tests.rs`) fly every move of every chamber with the player's
physics (gravity, jump, air control, terminal velocity, ground friction) from every point of
the portal's exit, keys held or not, and check that it lands on its floor; that no gap a move
crosses can be jumped instead; that each panel is seen from where it is shot and that a portal
opens on the panels only; the falls, the doors, the lanes, the medals, and that the expert line
is the faster. `server/tests/chambers_pack.rs` shoots and flies through every chamber in the
server, both lines of the finale; plays a round alone (the rules, the gun, the portals cleared
at an airlock, at a fall and when stuck, the count in the results' stats, the ghost kept); and a
race of three in three lanes whose last is shut out at the first gate. No bots (aiming a portal
is no order of the bots). The hub's catalogue holds it (1 to 8 players, `participation` 2,
`finish` 5, `best_time` 10, `hub/migrations/0042_outer_ring_games.sql`), its islet is on the
outer ring of the lobby, and the bench opens it (`just bench chambers`).

## Overload

Overload (`games/overload/`, Surcharge in French, 1 to 8 players) is a time-extend in the air:
each player's overload clock counts down, and the energy crystals of an arena over the void give
it time back. A clock that runs out blows (`overload.out.overload`), a fall into the void puts out
(`overload.out.fell`). Alone, an endless run for the medals and the records; together, everyone
races for the same crystals, and the last one in the air wins.

| Item of `common` | What it is |
|---|---|
| `map`, `islands`, `paths`, `chimney`, `region()`, `start` | the arena: the hub (`HUB_Y` 64, black with a gold rim) and its campfire, whose thermal rises 24 blocks; a ring of six islands, three low ones (orange) with a campfire and three high ones with a chimney of two purple walls 12 high to kick up between; three upper islands, the gold crown off the hub's thermal; broken bridges (gaps of 2) from the hub to the low islands and arches from each high island to the next. North of it the glass box where the players wait and those out watch. The players start on a ring about the hub's campfire, facing out |
| `Kind`, `spots`, `touches`, `captures`, `wanted`, `pick` | the crystals, lanterns: cyan (`Standard`, +2 s, 100 points) a jump over a floor, ember (`Overcharged`, +4 s, 300 points) high in a thermal, over a chimney, over the crown or over the void between two islands. A body within `REACH` of one grabs it, the nearest when several do; a crystal grabbed comes back on another spot of its kind, away from the players. 3 + 2 per player cyan ones shine, and one ember more every three levels |
| `Clock`, `level`, `drain_us`, `Pace`, `beep`, `clock_markup` | the clock starts at 12 s (`START_MS`) and holds 18 at most (`CAP_MS`); a level of the overload every 24 s of the round (`LEVEL_SECS`, up to 10), each draining 10 % faster; the option Pace (`calm`, `normal`, `frantic`) drains at 80, 100 or 125 %. Under 3 s the clock is red, pulsing, and beeps each second |
| `points`, `Runner`, `CHAIN_WINDOW_TICKS` | a crystal's points grow a quarter at each level, and a tenth per crystal before it on a chain (grabbed within 4 s of the one before, up to twice) |
| `Mode`, `decided`, `placements`, `winners`, `Medal` | alone, the run ends once out, ranked by its points, a win for nobody, with a medal (bronze 1 500, silver 4 000, gold 8 000, ember 15 000); together, those in the air first by their points, then the last out first; the round ends with one left or none, or at 5 minutes (`ROUND_CAP_SECS`), the best score of those left winning |
| `Gear`, `loadout`, `BODY` | the loadout lent, its slots locked: the Ember Wings (`elytra`) on the back, the Gust Bellows or the Dash Bracer (the option Gear) in the active slot, the Rocket Boots, the Gust Anklet, the crampon soles (the wall-kick) and the grip gloves (the mantle) in the four passive slots: the slide greaves find no slot |

A crystal grabbed gives its player, besides the time and the points, every move of the air back
at once: the fuel of the boots, the gusts of the bellows, the air jump, the air dash, the flaps
and the wall-kicks. That is the one hook the game added to the mod API, `players.recharge-moves`
(`Host::recharge_moves`, `shared::players::air_moves::recharge`): the server changes its movement
state, and the client takes it with its next snapshot. The thermals are the engine's own, over
the campfires: a glider rises in them, and a player falling over one gets its fuel back.

The rules: no fight (a gust pushes no player), hunger, fall damage, mob, drop, weather (the rain
would put the campfires out) or day cycle; the glide, the flaps, the rockets, the air jump, the
gusts, the dash, the wall-kick and the mantle on, the slide, the grapple, the zipline, the climb,
the ether runes, the slam, the cape off. Its ceremony: the card's goal and three rules
(`overload.intro.*`), the bar at the top with the player's own clock (red under 3 s), alone its
points, level and chain, together each player's points (`overload.hud.*`); over the hotbar the
clock in its colour with the level, the chain and the points, or the crystal just grabbed
(`overload.bar`, `overload.bar.grab`); a title at each level (`overload.level_up`); the side
panel with the level and its drain, the players by rank with their clocks and points, and alone
the next medal. The results give the points, alone with the medal (`overload.results.*`), and
the hub the stats `crystals`, `overcharged`, `best_chain` and `level`; alone the verdict is Over.
Its options: Match (a series), Pace and Gear. `Game::reset` takes the crystals away. No bots yet:
a bot would need to fly from crystal to crystal with the rockets and the wings.

The hub's catalogue holds it (1 to 8 players, `participation` 2, `win` 10,
`hub/migrations/0042_outer_ring_games.sql`) and its islet is on the outer ring of the lobby; the
bench (`just bench overload`) plays it too. The Hall of Records shows its best score. Its native
tests check the arena (its region, the starts, the thermals open to the sky, the bridges and
arches walkable, the chimneys), the spots of both kinds, the grabs, the respawns, the clock, the
levels, the beeps, the points and the chain, the standings and the medals;
`server/tests/overload_pack.rs` checks the arena and the rules, plays a run alone (the loadout,
a crystal that gives its time and the moves of the air back, the overload that blows, the
results, Play again) and a round of three (the gear chosen, a fall, the last one in the air
wins).

## The Room Without Up

The Room Without Up (`games/weightless/`, La Salle sans haut in French, 2 to 8 players) is the
zero-g arena of the space wave (`docs/rfcs/space-floating.md`, lot 4): Braise (west wall) and
Givre (east wall) shoot each other with bows in a hollow cube where nothing weighs, each player
with a jetpack and magnetic boots.

| Item of `common` | What it is |
|---|---|
| `cell`, `inside`, `region()`, `surface` | the room: a hollow cube of 40 inner cells (`HALF` 20, from `BOTTOM_Y` 80 to `TOP_Y` 121) in a void world, its walls panels of `light_gray_concrete` cut by `gray_concrete` seams, the west wall `orange_concrete` and the east one `light_blue_concrete`, a `polished_basalt` frame along the edges, `glowcrystal` lamps at the crossings of the seams, a `glass` window in the bottom wall; floating cover mirrored across `x = -0.5` (`fold`): basalt plates, copper crates, two bars and a glowcrystal core at the centre; under the room, the glass gallery (`GALLERY_Y` 64) where the players wait and the spectators watch |
| `zone_holds`, `ZONE_*`, `LOOK_*` | the one `Weightless` zone of the worldgen (`zones()`): a cylinder round the room's axis, `ZONE_MARGIN` (8) past each wall, edge and corner, leaving the gallery out, with a cool light and a dark haze |
| `spawn`, `wall_face`, `SPOTS` | where a side starts: up to eight places on its wall, the feet `WALL_GAP` off it (inside the boots' reach), facing the other wall |
| `decided`, `left_ticks`, `placements`, `won`, `scoring_side`, `push`, `sidebar` | the first side to `HITS_TO_WIN` (10) wins, or the side ahead after `TIME_SECS` (5 minutes), a tie a draw; a hit scores for the other side; the throw of a hit, away from the striker; the side panel with each player's hits and times frozen |

The match lends the `LOADOUT` (`jetpack`, `magnetic_boots`, locked) and gives `ITEMS` (bow,
dagger, arrows; arrows given again under `ARROWS_LOW`) at the start, places each side on its
wall (`Host::teleport_facing`; its spawn set by `Host::set_spawn`) and lets the boots catch it.
The engine has no hit event: as in The Cage, the match reads each fighter's health every tick,
and a loss of 1 or more is a hit. The hit freezes the player for `FREEZE_SECS` (3 s): the
accessories are locked empty (`Host::lock_accessories(player, &[])`: no thrust, the boots let
go), the inventory is cleared (no shooting), blows are refused (`Host::set_damage_immune`), the
health is held whole (arrows ignore immunity), and the player is launched away from the striker
(`push`, `Host::launch`). Then all is given back where it floats. The striker counted is the
nearest foe not frozen (the health tells no killer); a death (a blow through, if one ever does)
freezes too and respawns on the wall. The rules: the fight, the jetpack and the boots; no
hunger, mobs, drops, fall damage, day cycle or weather, and none of the other moves. Bots
(`has_bots`) are turrets: they keep their wall, draw at the nearest foe every 6 s, aiming where it was
as they began to draw (a foe that moves meanwhile is missed) and off it by an angle that
changes shot after shot (`common::bot_aim`, `AIM_ERRORS`: most go wide across the room), and
stab one within reach. Its ceremony: the card's goal and
three rules (`weightless.intro.*`), the bar of the time and the hits of each side, and in the
results the hits of the player's side. The stats for the hub: `hits`, `frozen`. Its native tests
check that the room is closed, its walls whole and lit, its symmetry, the cover clear of the
walls, the zone over the room and not the gallery, the spawns on opposite walls within the
boots' reach, each with a clear view across, the score, the throw and the bots' aim (most shots
wide of a still foe across the room, more hits nearer, a foe that moved missed);
`server/tests/weightless_pack.rs` checks that a joined player is weightless on its wall with the
kit, that the boots hold and a jump lets go, that a hit freezes and thaws, and plays a match to
its results. Its islet is on the outer ring of the lobby, and the bench opens it.

## Vertigo

Vertigo (`games/vertigo/`, Vertige in French, 1 to 8 players) is a shard hunt in a cube
whose six faces are floors, held by gravity crystals (`shared/src/world/crystals.rs`): the
players run on the floor, the walls, the ceiling and round the Prism hung in the middle, fling
themselves across the void with a leap feather, and chain the shards of light that come out on
the faces.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `surface`, `crystals` | the cube, cells `-HALF..=HALF` on x and z (`HALF` 13: 27 cells across, its walls at `SHELL` 14), from the floor (`white_concrete`, air from `FLOOR_Y` 64) to the ceiling (`purple_stained_glass`, air to `CEILING_Y` 90, a clear `glass` skylight over the Prism); each wall in a colour of its own (east red, west lime, south yellow, north blue) so that a player keeps its bearings upside down, with `black_concrete` lanes at its corners; `glowcrystal` lights in a grid; the Prism (`cyan_concrete`, 11 cells wide, `PRISM_BOTTOM` 69 to `PRISM_TOP` 79) with dark edges. Rows of three crystals on each wall, a ring of eight on the ceiling round the skylight, two on each side of the Prism and one under it, each facing the block that holds it |
| `gravity_at`, `Crystal::holds` | the engine's choice of gravity (`select_gravity`: the current one while a field of it holds the body's centre, else the nearest field, else down), without zones, for the tests |
| `spots`, `Surface`, `Spot` | where a shard can be: the cells of air against a face, each with the gravity a body has there (the floor away from the walls, the walls within their fields, the ceiling's ring, the Prism's top, sides and bottom) |
| `start`, `WAITING_SPAWN`, `inside` | the starts, on a ring on the floor facing the middle; where the players wait; whether a body is in the cube |
| `Kind`, `points`, `Combo` | a spark (10), a gold one (30, one in `GOLD_ODDS` while none is out or to come) and an ember one (75, on the Prism, with the surges); a catch within `COMBO_SECS` (6) of the last on a face of another gravity steps the combo up (×1, ×2, ×3, ×5), one on the same gravity holds it and starts its window again; past the window the combo drops a step, and again each window after (`expire`, `window_left`) |
| `pick_next`, `shard_count` | the flow: the shard after one comes `FLOW_NEAR` to `FLOW_FAR` (8 to 20) from it, on a face of another gravity with no shard on it, loosening those when nothing fits, the face drawn first; one shard out for a player alone (who sees the next), `1 + players / 2` with others, 2 to 5 |
| `pick_spot` | where a shard goes with no shard before it (those of several players at the start, the ember shard): a face no other shard is on, away from the players (`SPAWN_CLEARANCE`) |
| `catcher`, `path`, `MAX_STEP` | who catches a shard: the nearest whose body's centre passed within `CATCH_RADIUS` (1.5) of its centre along the way it went in the tick, so that a body flung past catches it; a body that went farther than `MAX_STEP` (3) in a tick was put there, and catches only where it is |
| `gravity_of`, `pulse`, `PULSE_*`, `sight`, `flight`, `aimed_pulse` | the gravity of a body, as the engine would give it (the mod follows each player's, which the API does not tell); the leap feather's fling, `PULSE_SPEED` (36) along the look and `PULSE_LIFT` (4) off the face, recharging in `PULSE_COOLDOWN_TICKS` (2.2 s); the point the look meets on the cube, a body's flight under the crystals' pulls (`FALL` 30, as the engine's gravity), and the fling turned so that its flight passes that point, the fall made up for (the aim moved across the look by steps that halve, to where the flight passes nearest) |
| `halo`, `Surface::hud_key` | the film of light under a shard, 3 blocks wide, a hair off its face; the line of the round's bar that names the face of the shard nearest the viewer |
| `minutes`, `over`, `surge_due`, `Medal`, `medal`, `placements`, `won`, `sidebar` | the option Time (2, 3 or 5 minutes, 3 by default); the surges, every `SURGE_SECS` (20) but at the start and the end; the medals of a player alone, bronze, silver, gold and Braise, at points per minute of round (`MEDAL_PER_MINUTE`); alone a medal wins, with others the first place with points; the side panel with the time, the viewer's combo, the overcharged gravity, each hunter's shards and points, and alone the next medal |

The gameplay lights a shard's face with its tile (`rune_crown`, `gold_block`, `ember_heart`,
`Host::fill`), lays a film of light on it (`scenery::set_portal_film`) and floats its worth over
it (`scenery::set_label`); a player alone also sees the next one, a dim label where it will
come. A catch puts the face back, recharges the catcher's feather, tells the points and the
combo in the action bar with a sound pitched by the combo, gives Swiftness from ×3 (II at ×5)
for a window, a title at ×5, a line in the chat for a gold or ember shard with others, and the
next shard comes out where it showed. A boss bar shows each player's combo over its window
running out (`client::set_boss_bar`, in twentieths), the round's bar names the face of the
nearest shard, and a drop of the combo is told in the action bar with a low click.

Each player holds a leap feather (`leap_feather`, slot 0), its pulser: the mod (`Vertigo`, around
the kit's `MiniGame<Hunt>`, as Collapse's) takes its right clicks (`reg.on_use_item`) during the
round and flings the player toward where it looks (`players::look`, `players::launch`), off the
face it stands on by the gravity the mod follows, aimed so as to land where it looks (`aimed_pulse`:
the ceiling from the floor is past the top of a fling, save under its fields); the feather recharges (`players::set_cooldown`), at once
on a catch. A fling leaves a face's field at once, crosses the void (where no field holds a body,
its gravity is down) and lands in another field, on another face. With
the option Surges, every 20 s a gravity is overcharged for `OVERCHARGE_SECS` (10): its shards
are worth double, a title says it, and an ember shard lights on the Prism. A body that leaves the
cube is put back on the floor (`vertigo.rescued`); one the compass of return takes back to its
start is turned to face the cube there, as at the start, not left looking where it looked on the
face it left. Alone, a medal is a victory and none a defeat (`Game::verdict`), never the kit's draw. At the end, a player alone is told its medal,
its score and its best for that length of round, kept with the player (`players::data_set`,
`best.<minutes>`). The rules: no fight, hunger, mobs, drops or fall damage, the day stands still;
of the moves, the body's (`loadouts::BODY`), no wings, grapple, zipline, blink or climb. The
ceremony: the card's goal and three rules (`vertigo.intro.*`: the faces, the feather, the combo),
the bar of the time (red in the last 15 s), each hunter's points and the face of the nearest
shard. The stats for the hub: `shards`,
`best_combo`.

No crystal is ever switched off: a player always has a gravity that holds it, and every face
has a way back to the floor. Up a wall from the floor (its field takes a body within 2 cells);
from a wall onto the ceiling (the ceiling's fields reach lower than the walls'); from a wall to
the floor through a dark lane at its corners (no field: the body drops); from the ceiling onto
the Prism through the skylight; over the Prism's top edges onto its sides and back; off a
side's bottom or its dark vertical edges to the floor; onto the Prism's bottom by a jump from the
floor under it (its field reaches 1.25 above the floor's bodies), and off its dark rim to the
floor. A field 4 deep cannot be left by a jump, hence the lanes; the feather leaves any.

Its native tests check the cube shut on every side, the crystals (in the air, held, unique, the
field's shape as the engine's), each of the ways above and that standing anywhere on a face
keeps its gravity, the spots, the starts, the combo, the shards' worth, the medals, the end of
the round, the surges, the flow of the next shard, the catch along a body's way and not across a
teleport, the fling and its aim (from the floor and from a wall, a flight that passes each shard
looked at, where the plain fling falls short of some), the halo and the side panel. `server/tests/vertigo_pack.rs`
lays the cube with the pack's worldgen, checks its crystals with the engine's
(`Crystal::of_block`, `select_gravity`), walks a body with the engine's own movement
(`simulate_player_movement`) along every way above, flings a player with its feather through the
mod (onto a wall from the floor, across the cube onto the opposite wall, from the floor onto a mark
high on the west wall within catching reach of it, up onto the ceiling, each landing on a face
that holds it; back to the start by the compass, under the floor's gravity and facing the cube; the feather recharging, at once on a catch), plays a round
alone (one target at a time, each on another gravity than the last, the medal and its victory,
the results, the stats, the record kept and told on the next round after `/again`, and that
round without a medal a defeat) and one of two (a quick chain beats a slow hunt, a body thrown out comes back, an
ember shard with the surges). No bots yet, and no guide of the Codex yet. The hub's catalogue
holds it (1 to 8 players, `participation` 2, `win` 10, `hub/migrations/0042_outer_ring_games.sql`),
its islet is on the outer ring of the lobby, and the bench opens it (`just bench vertigo`).

## The Pit

The Pit (`games/pit/`, La Fosse in French, 1 to 8 players) is a vertical dive: an octagonal
shaft 17 wide and 192 deep, crossed by strata, that the divers go down with the Anvil Heels,
the Gust Bellows and the Gust Anklet lent (`Settings::loadout`). A slam (sneak in the air)
shatters the glass under it; each hit in a row (glass shattered, a target crushed, a golden
ring dived through) grows the combo, whose multiplier goes x1, x2, x4, x8 every three hits, and
gives the moves of the air back (`players::recharge_moves`); standing a few ticks on
anything ends it. Magma burns, and an ember ceiling comes down the shaft behind them, faster and
faster. No fall damage, no hunger.

| Item of `common` | What it is |
|---|---|
| `cell`, `region()`, `surface`, `inside`, `inside_boxes` | the shaft: an octagon (`HALF` 8, corners cut at `CORNER`) walled with `polished_basalt` 2 thick, rings of `glowcrystal` every 16 blocks, a lid of `white_concrete` at `RIM_Y` (176), a floor of `glowcrystal` round a heart of `gold_block` at `BOTTOM_Y`, a parapet over the lid, and the glass gallery south of it where the players wait and those out watch. `surface` gives the bottom inside the shaft, a well of sky that lets the server load its chunks down to it |
| `Tile`, `Kind`, `Stratum`, `Layout`, `layout(seed)` | the strata of a round, every 7 to 10 blocks from 9 under the lid: `Shatter` (a floor of stained glass, a few `ember_heart`s), `Sieve` (glass with holes), `Ledges` (neutral ledges on the walls, `training_dummy` targets on some), `Hazard` (glass with patches of magma), `Grate` (ledges and slabs of magma in the open) and `Rings` (a golden ring to dive through). The first is glass, never three open ones in a row, more magma deeper (at most 45% of a stratum), each passable (a window of 2 by 2 cells of air or glass) |
| `under_box`, `shatter_cells`, `crushes`, `through_ring` | a slam: the cells under a diver's box, the glass it shatters (`SHATTER_RADIUS` about it, looking `LOOKAHEAD` blocks ahead of a slam on its way down), a target crushed by a slam landing near it (which throws the diver back up, `CRUSH_BOUNCE`), a ring dived through between two ticks; glass stood on for `CRACK_TICKS` (a second) cracks under the diver, for no points, since a jump off a floor of glass leaves no room for a slam |
| `Hit`, `Diver`, `multiplier` | the combo and the points: glass 10, an ember heart 25, a target 30, a ring 50, each times the multiplier; a burn costs 50 |
| `Pace`, `ceiling`, `burnt_by_ceiling` | the ember ceiling: still for 3 s after the go, then down from over the parapet at a speed that grows, by the option `pace` (calm, normal, fierce), stopping over the heads of those at the bottom |
| `Mode`, `Goal`, `placements`, `won`, `medal`, `time_bonus`, `arrival_bonus` | the scores: alone, the points and a time bonus under the par, for a medal (Bronze at the bottom, Silver, Gold, Braise by points); two or more, by the option `goal`, a race (the arrivals first by time, then those out by depth) or a round for points (a bonus by order of arrival) |
| `sidebar` | the side panel: the ceiling's depth, then alone the depth, points, combo and medals, with more who still dives and the divers by rank |

The engine tells a mod no slam: each tick the gameplay reads each diver's air moves
(`players::air_moves`): a slam landed when their count of slams changed, and while one falls
(`slamming`) the glass ahead of it within `LOOKAHEAD` shatters before it lands, so that a slam
goes on through. A mod writes only loaded cells, and the chunks of an ephemeral world are
generated again once forgotten: the gameplay lays the strata, the lid, the ceiling and the
targets chunk layer by chunk layer as they are loaded (`lay_loaded`, two a tick at most, from
the top down), and again when one comes back. The round puts the divers on the shut lid for 3 s (a step off it puts back), opens it
(`minigame.go`), and runs until no one dives any more, or 150 s, then 2 s more (`CLOSING_TICKS`)
with the title of its end shown, which it then takes away with the action bar, before the camera
turns about the winners and the results show (the flames of the magma out by then). In two or more, magma under a
diver on the ground or the ceiling on its head puts it out (`pit.out.magma`, `pit.out.ceiling`),
to the gallery; alone, magma burns 50 points and throws it up (`pit.burn`), and the ceiling ends
the run. Each hit shows the combo in the action bar (`pit.combo`, `.ember`, `.crush`, `.ring`)
with a sound that rises with it, and the end of a combo of three or more (`pit.combo.end`). Fire
Resistance keeps the engine's magma from hurting: it is the game's. Its ceremony: the card's goal
and rules (`pit.intro.*`), a bar with the time of the dive (red with the ceiling near) and each
diver's points, depth or time (`pit.hud.*`), and in the results the points and the medal alone,
the time to the bottom or the depth in a race, the points in a round for points
(`pit.results.*`). Alone, a dive with a medal is a victory and one without a defeat
(`Game::verdict`), not the kit's draw of a round nobody won. A slam shatters the glass
`LOOKAHEAD` (10) blocks ahead: the client predicts its player a few ticks ahead of the server,
and the glass must be gone on the client before its player reaches it there. The shatters, the
crushes and the moves given back are the server's, which the client takes from its next snapshot
(the mods run on the server only). `Game::stats` reports `shattered`, `best_combo` and
`crushed`. Its 15 native tests check over 300 seeds that every stratum is passable, the shaft
open from the lid to its bottom, the gaps within bounds, the kinds' order and the magma's share,
the targets on ledges and the rings framed, the slam, the combo, the ceiling, the rankings, the
medals and the side panel; `server/tests/pit_pack.rs` plays a dive alone (the gallery, the lid
shut then opened at the go, a slam shattering the glass about it and giving the gusts back, the
glass stood on cracking, the bottom ending the run in a victory, Play again shutting the lid and
taking the combo away), a dive alone caught by the ceiling (a defeat, its title taken away before
the results) and a race of three (a step off the lid put back, one out on magma,
the first at the bottom winning, the ceiling catching the one at the top, those out ranked by
depth).

## The hub: Le Brasier

The lobby (`games/lobby/`, `--network-pack lobby`) is the hub of the network, Le Brasier,
and not a game: its gameplay is a plain `Gameplay`, without the kit. Its map is a green island
floating in a golden late morning over a sea of clouds, the Heart, a ring of ten islets round it
and, farther and higher, an outer ring of eight in the gaps between them (the two gaps south of
the Heart, behind the spawn, left open): one islet per mode, each a district of its mode, all laid
by its worldgen over the void; The Maze's islet also holds the École de l'Élan of The Skyway on a
terrace. Jump pads link the Heart and each islet of the inner ring, each of those and its two
neighbours, and each islet of the outer ring and those of the inner ring on the sides of its gap
(but The Maze's on the side of its École), from a jetty at their edge, both ways: no bridge, the
pads are the way. `mod/common` holds the map, and both mods read its constants, so the zones are where the
frames stand:

| Item of `common` | What it is |
|---|---|
| `SURFACE_Y` (64) | the top of the Heart, the block a new player of a void world stands on; each islet stands `Islet::rise` higher (6 to 16 on the inner ring, 20 to 26 on the outer) |
| `SPAWN` (`[0.5, 65.0, 12.5]`), `SPAWN_YAW` | the feet of the arrivals, on the gold block of the plaza south of the crystal, facing it (north) and the islet of Replica beyond |
| `MORNING` (15700) | the time of day the lobby holds (`world::set_time_of_day` at its first tick, the day cycle off): a golden late morning |
| `VEIL_TOP`, `VEIL_BOTTOM`, `FALL_Y` | the sea of clouds under the islands (the worldgen's `veil`), and the height under which a player fell: back to `SPAWN` |
| `ISLETS`, `Islet`, `INNER`, `RING`, `OUTER_RING` | the islets: first the `INNER` ten of the inner ring (`RING`, 88 blocks out) by their slot, every `SLOT_DEGREES` (36) from the north through the west: `replica`, `floor` (Collapse), `course` (The Maze), `wall`, `pass`, `arena` (The Cage), `skyway` (The Skyway), `descent`, `bedwars`, `skyblock`; then the eight of the outer ring (`OUTER_RING`, 140 blocks out), each in the gap (`Islet::gap`) after a slot: `orb`, `chambers`, `vertigo`, `pit`, `overload`, `redline`, `bombercraft`, `weightless`; the angles, the motes and the lanterns of the halo follow from them; each with its colour (`colour`, `rgb`: no two islets a pad links share one, nor the Heart's white), the style of its portal's film (`film`), the kind of its host and its height. Its game id is the hub catalogue's, whose every game has its islet (a native test reads `hub/network.example.toml`) |
| `Islet::sill`, `zone_holds`, `portal_at(feet)`, `portal(game)` | the frame of each portal on the Heart's side of its islet (`FRAME_ALONG`): a round arch of white stone three blocks deep, its keystone of gold, round an opening of 7 by 9 trimmed in the mode's colour with a sunburst of gold and colour over it, a beacon of the mode's colour on each side and a glowing gem floating over the arch; its zone is the opening and the row just past it |
| `Islet::film_box`, `title_at`, `host_feet` | the box of the opening the portal's film fills, where the islet's title floats (36 blocks over its signature, readable from the spawn and over the Heart's horizon), and where its host stands, on gold between two lanterns of its colour, beside the plaza before the frame, clear of the pads |
| `pads()`, `Pad`, `pad_at(feet)`, `Pad::launch`, `launch_velocity` | the jump pads: a gold block in a ring of the colour of where it sends, glowing corners; one on the Heart toward each islet of the inner ring (27 blocks from the centre, at the end of its path) and one back on each, one on each of them toward each neighbour; between the rings, one at the tip of a jetty of the inner islet (a paved tongue past its edge, turned clear of its waterfall) and one back on the outer islet, which lands at the jetty's root; each throws its player (`players::launch`), from its centre, to its landing on the other island, rising higher for the longer flights |
| `Pad::steer(feet, elapsed)`, `Steer`, `start_feet`, `landing_feet` | what the lobby does each tick for a player in a pad's flight: nothing while it flies on its way; put back on it (`Correct`: its feet where they should be at how far across they went, at the flight's velocity there) when the keys pushed it more than 0.6 of a block across or its height strayed; `Landed` once it came down at the landing; `Land` (put on the landing) when it came down elsewhere or flew 1.5 s past its time. Its way is told from where it is across, not from the time, so the lag of its inputs never counts as straying |
| `crystal_stage(rounds)`, `CRYSTAL_STAGES`, `crystal_cells(stage)`, `crystal_label_at` | the Heartcrystal at the centre, glowcrystal under a shell of ice and snow: 5 stages from the rounds of the week (0, 1, 10, 30, 80), 9 to 25 blocks tall, laid again cell by cell when the stage changes |
| `voie()`, `embers()`, `ember_at(feet)`, `EMBERS` | La Voie du Vertige: mossy stepping stones floating along the Heart's west cliffs, from the north-west round the west to the south, down under the edge and back up, with 12 embers (orange lanterns) to find |
| `place_near(feet)`, `Place`, `Place::label_at` | the board of the daily challenges and its Herald, the stand of the host of Game Night, the Hall of Records, the Workshop, the Fisher's Pontoon and the Trial Forge: their line shown near them (`lobby.place.*`) and their label over them (`lobby.label.*`); the pontoon and the forge are to come |
| `NIGHT_HOST`, `BOARD_HOST`, `WORKSHOP_HOST`, `HALL_HOST` | where the hosts of the Heart stand, and their kinds (`*_KIND`) |
| `maze_steps()` | the steps of the parkour of The Maze's islet, checked jump by jump; over them, platforms floating up into the sky |
| `game_name(game)` | the English name of the game of a portal |
| `Station`, `gear_at(feet)`, `in_ecole(feet)`, `ecole_door()`, `zipline_posts()` | the École de l'Élan, on a terrace The Maze's islet grows to the right of its frame: a path with no clock and nine stations, each with its sign (`lobby.ecole.<station>` and `_hint`) and a gold block to reach: a trench of four for the slide-jump, a wall of two to mantle, a drop of five off the belvedere to roll, a chimney of four to kick up, a wall of ice six high, an anchor over a trench of five, a bounce mushroom up onto the belvedere, a zipline from it down over the terrace (13 blocks at about 17 degrees, between two masts of posts, its cable just over the head of a player at the belvedere's edge beside the top one, so that a press of use there catches it, and the ride stopping a block or two over its gold, at the end of a branch of the path), and a small tower to glide off; the stations of the ice axes, the grapple and the wings hand them |
| `MOTES` | the 22 motes of land floating between and round the islands, each with a tree, a crystal spire, an arch or a waterfall on it |
| `Column::at(x, z).cell(y)`, `cell(x, y, z)`, `Cell::name`, `region()` | the whole map, which the worldgen lays a column at a time (each `Cell` is a block by its name) and the native tests check; whatever would stand in a pad's flight is left out of it |

The Heart: the crystal on its dais at the centre, and high over it the monument seen from every
islet: two flat halos (gold rimmed with snow, then ice, studded with light, a lantern of each
islet's colour hanging from the first toward it) round the Star, a great gem of two points, snow
ribbed with gold above and ice below, lit at both tips; a plaza of white stone with rays of gold to the
ten paths, the paths of white stone and gold with lantern posts of each islet's colour, meadows
of grass and flowers with glowing crystals here and there, three great trees with lanterns under
their crowns, two ponds whose streams pour off the edge as waterfalls into the clouds, the board
and its Herald east of the spawn, facing it, the stage of Game Night south-west, the Workshop east,
the Hall of Records (a temple of white stone under a roof of glass, its aisle along the way out)
west, the Trial Forge north-east and the Fisher's Pontoon out over the north-east edge: each place
stands between two paths, where no pad's flight passes. Under it a great cone of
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
The Cage a ring of bars under a dome of arches crowned with light; The Skyway a runway rising
into a ramp under floating hoops toward a sky tower of white and magenta; The Descent a shaft into the island, a stair down its wall to a floor of
glowing crystal, four obelisks of purple glass and glowing rings rising over it; Bed Wars four
small islets floating high over it, a great bed and a generator on each, bridged to the middle one
with its diamonds; Skyblock the L of grass a round starts on, floating high over it on its dirt and
stone, a little oak with a chest beside it, and a cobblestone generator, lava and water walled in
stone each side of the block they make.

The signatures of the outer ring (`common/src/outer.rs`) stand high, most of them floating, so
that they show over the frames from the Heart: The Orb a glowing orb in a tilted green band over
two goals, Braise's and Givre's; The Room Without Up a room of glass tilted on two axes, the
floors of its teams stuck to its walls, blocks drifting about it; Bombercraft a black bomb with its
fuse lit over a grid of stone pillars; The Chambers a white test chamber on four legs, an orange
and a blue portal on its face; Overload a chimney of purple walls with sparks spiralling up it,
under a gold crown and a great crystal struck by bolts; The Red Line a loop of red and white track
standing across the islet, six gates spanning it; Vertigo a cube of magenta glass with a crystal
shard out of each face; The Pit a glass tower banded with strata over a shaft of embers, a floor
of glass to walk over it.

Over the world, the lobby sets things only the clients draw (`scenery`, lot X's interface): the
title of each islet (`<game>.name`, in its colour, readable from 256 blocks) with its players
under it (`lobby.label.players`), the film of light of each portal in its style, and a thin film
over each pad with a small, low label naming where it sends (`lobby.pad.to`, half a block tall,
read from 24 blocks, gone as one walks onto the pad: the films of the pads lie flat and are
silent, only the portals hum); the names of the places
(`lobby.label.*`), and the crystal's with the rounds of the week (`lobby.label.heart_rounds`). Each
host is marked as something to use (`scenery::set_mob_interactable`, its hint `lobby.prompt.*`):
the lobby knows its hosts by their mob, pins them where they stand (`mobs::pin`: they never walk
nor are pushed, and only turn to the players near), spawns them again when they are gone, brings
them back when one is found off its stand, and sets all of it again when the mod reloads.

A pad launches its player from its centre (`players::teleport`, then `players::launch`), whatever
it stepped on and however fast it came, and the lobby steers the flight each tick
(`common::Pad::steer`): the keys, which push a player in the air, a sprint or the lag never send it
elsewhere than the landing, and a player who falls into the clouds during a flight or in the 3 s
after it lands is put back on its landing rather than at the spawn.

Every arrival is emptied, healed, fed, put in adventure at `SPAWN`, which it respawns at; the rules
are off but `natural_regen` (no fight, hunger, mob, fall damage, drops, day cycle nor weather).
Walking into a portal's zone, or `/play <game>` (a command for all), asks the hub a place
(`network::queue`), once at a time: another ask while the hub has not answered is refused. Each
`QueueOutcome` is told in the action bar (keys `lobby.queue.*` of `assets/lang/*.ron`) and in the
chat (in English, with the hub's reason for `Failed`); the name of an islet near shows in the
action bar (`lobby.portal.<game>`). A right click on the host of an islet (`Registry::on_use_mob`
for its kind; two islets may share a kind, so the host is the mob clicked, or else the one of its
kind standing nearest) shows the card of the mode (the intro card, `client::set_round_intro`: its
goal, one of its rules, and what it is at 2 and at 6, `lobby.card.<game>.two`/`.six`) until the
player walks away, and its best in the chat (`lobby.card.best`, from the profile), with the
double experience of the featured mode of the season when it is this one; one on the host of Game Night starts one for the group
(`network::start_night`, as `/night`); one on the Herald opens the profile on the daily challenges
(`network::open_screen`, `profile`). An ember is found by passing by it, once per account
(`#<player>` for one with none), kept in the mod's state: since the lobby is ephemeral, the embers
last until it stops. The side panel (`common::sidebar`) shows the player's shards (the hub's
coins), its wins and rounds on one line, its embers (`network::profile`, asked at the join), the
game it is queued for in place of a blank line, and the games with their players, the most played
first, as many as the 15 lines of a panel hold, the last then counting those left out
(`lobby.sidebar.more`; `network::games`, every 10 s, whose `rounds_week` also sets the crystal and its label; `/crystal <0-4|auto>`, for an
operator, holds a stage). Walking into the École de l'Élan lends the accessories of the body its
stations teach (`common::BODY`: slide greaves, grip gloves, crampon soles, knee pads;
`lobby.ecole.lent`), the accessory slots locked and the player's own set aside
(`players::lock_accessories`), so that a player with none finishes every station; a station of
`gear_at` adds its gear once to the loan (`common::loadout`: the axes in a passive slot, in place
of the knee pads, the grapple in the active slot, the wings on the back, `lobby.ecole.given.*`).
The lobby gives nothing else, so a player who leaves the École, back on the ground, or walks
into a portal, is given its own accessories back and emptied (`lobby.ecole.taken`), and one who falls off the École is put back at
its door (`lobby.ecole.fell`) rather than at the spawn. The lobby sets its labels and films over
its first ticks, those of the portals, the places and the hosts first, then those of the pads a
batch a tick, and the signs of the École after them, each tick under its quota of messages. The lobby calls no `set_phase`, which the hub refuses for a lobby: it
counts the players of a lobby itself. A new game gets an islet in `ISLETS` (its place on a ring,
colour, film, host, height and signature), and with it a plinth in the Hall; a rule for its card
(`card_rule` of the gameplay); and its lang keys (`<game>.name`, `lobby.queue.<game>`,
`lobby.portal.<game>`, `lobby.card.<game>.two` and `.six`).

**The habitants.** Le Brasier holds a few habitants (`docs/reference/architecture/habitants.md`), AI players of the
network that its people cannot tell apart from one another (`gameplay/src/habitants.rs`, plans
drawn by `common::habitants`). Every 10 s the lobby weighs how many it wants from the people
connected and the hub's policy (`common::habitants::wanted`: none while the admins turned them
off, else `population_target` times its factor, at most `common::habitants::MAX_HABITANTS`, 8:
the server's bots share 1600 nodes of path search a tick), and who from their sessions
(`online_now`, never one named as a person present nor one the hub excludes); turned off, or
excluded, those there leave one by one, 1 to 4 s apart (`common::habitants::departure`). It
tells the hub the personas it runs (`network::report_habitants`) at its start and at each
change; one comes or goes at a time, 45 to 150 s apart (`next_change`). One
comes as a person does: `bots::spawn_habitant` on the spawn, the chat saying it joined, its level
over its head, then what `player_joined` does for a person (`player_joined` is not called for a
bot), its hand at its persona's skill as its mood lets it show (`bots::set_style`). Each then
does one thing after another, drawn from its habits, traits and mood
(`common::habitants::choose`): strolls over its island and stops to look about, takes a pad
(launched and steered as a person, `fly`), tries the parkour of The Maze, runs La Voie du Vertige
after the embers (an explorer most), looks at the crystal or at the statues of the Hall, goes AFK
a few minutes (and as its session says, `is_afk`), follows a person a while, crouches again and
again in front of one (a joker), rarely jumps into the void for a laugh, or walks into the portal
of a game: it stands in its film the time the hub takes to find a place, then leaves as a
transferred person does (the chat says it left), and comes back 5 to 15 minutes later, as from a
game. The jumps of the parkours miss now and then, the more for a weaker player, and a fall is a
fall. A habitant has no account: the lobby watches it as a person for its falls and the pads,
but queues it for nothing, counts none of its embers, lends it nothing at the École and shows it
no line nor panel (`watch_bot`). With nobody in the lobby they only stand: no path is searched
for no one, and the hub's probe, which counts the people alone, lets the lobby sleep as before.

They talk through the chat hook (`Registry::on_chat`): a line of a person is classified for each
habitant (`classify`), and one at most answers (`common::habitants::answer`): the one it names,
else the one that last talked with its author, else another; it answers or not as its persona
and mood say (`should_speak`), late and in its style (`compose`, each line queued after the time
to read and type it). A second "are you a bot?" to the same habitant within 5 minutes is an
insistence, always answered plainly. A habitant greets at times on arriving, says goodbye at
times on leaving, may say something on an ember or a silly fall, and when back from AFK if
someone named it meanwhile.

Its `common` is tested natively, as the Abyss's: `CARGO_TARGET_DIR=target/mods/network-lobby
cargo test --manifest-path games/lobby/mod/Cargo.toml -p common --target
x86_64-unknown-linux-gnu --release` (the spawn, the crystal, every portal, host and pad reached from
the spawn by walking and by the pads, the 36 flights both ways clear of every block and steered
to their landing whatever the keys and the lag, the parkour of
The Maze and the stair of The Descent, the jumps of La Voie du Vertige, the waterfalls of the
Heart and of each islet, the Star over the crystal, the motes and their crests, every block
of the content, the region, and the plans of the habitants: their spots, pads and portals
reached from the spawn, every ember of the Voie taken by their run, the parkour climbed and left,
the jump over the void, who answers a line); the pack in a real server by `server/tests/session.rs`
(`the_lobby_pack_...`, `each_host_of_the_lobby_...`, `the_skyway_portal_...`,
`the_lobby_sends_...`, `a_lobby_whose_hub_...`, after `just build-mods lobby`: an ember, a pad, a
portal, the card of each host, the Skyway's portal and the signs of the École, its gear handed
and taken back, no habitant until the hub allows them, one sent away when the hub excludes it,
all when it turns them off); its pictures by `client/src/e2e/hub.rs` (ignored: `UI_SNAPSHOTS=1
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
`assets/lang/*.ron`, an invite over the hotbar too), the transfer to where its leader took the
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
`max_players` take the group's size (members online), The Cage aside; each vote offers three of
them, those not played yet first. Five games are played, then the finale: The Cage
(`arena`), or, while it is not in the catalogue, the first duel of `floor`, `wall`, `replica`,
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
(`game_night.*` of `assets/lang/*.ron`) are the group's notices. The crown (`network_crowns`) shows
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
API, `docs/MODS.md`): Replica's `perfect` copies, The Wall's `walls`, Collapse's `rounds_won`, The Cage's `kills` (the players it put out), The Pass's `goals`
(its `kills` too), Bed Wars' `kills` (5 in a round for its silver; `final_kills` and `beds`
too, which its weekly challenge `bedwars_beds` counts). The thresholds are a first guess, to tune.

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
are the keys `cosmetic.<id>` and `cosmetic.<id>.desc` of `assets/lang/*.ron`), a kind, how it is
had (its price in shards, or the Braise level, the trophy or the tier of a season's track that
earns it), and two colours.

| Kind | What it is | The first catalogue |
|---|---|---|
| Trail | motes left behind a player who moves | Embers, Frost (150 shards), Ash (level 5), Gilded Steps (trophy `six_games`) |
| Aura | motes that wind round a player as they rise, and burst when it wins a round (first of the results) | Hearth, Rime (300), Crowned (trophy `night_won`) |
| Feather | the colour of the fletching of the arrows it shoots, with a faint trail while they fly | Ember, Frost (80), Gold (trophy `pass_win`) |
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

The Hall of Records (Le Hall des Records), west of the Heart, shows who holds the
records of the network. The record of a game is its shortest time, or else its best score, or
else its most wins, read from the bests of every account (`network_stats`); the hub answers them
with the players crowned by a Game Night, the last crowned first, three at most
(`GET /v1/network/hall`, `hub/src/network/hall.rs`).

The lobby lays a plinth for each game, those of the inner ring in two rows of five facing the
aisle and those of the outer ring in two rows of four behind them, between them and a block
higher, and a plinth of gold for the last crowned at its west end, and tells the server where they are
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
The Cage between the first two, and the winner wears the crown for a week. `/night stop` ends it.

**The profile.** Press J (or type `/profile`) anywhere on the network: your level, shards, the
daily challenges and the duo challenge of the week you share with your friend, the trophies and
the records of each game, and the Season tab: the free track and the mode on the poster. A right click on the host of an islet shows its mode's card and your
best there.

**Each mode at two.**

| Mode | At two |
|---|---|
| Replica (Réplique) | Five models, each copied on your own pad against the clock; a perfect copy earns a bonus for the time left, the best total wins. |
| The Wall (Le Mur) | Side by side on a narrow platform as the walls sweep it; the last one standing takes the round, two rounds win. |
| Collapse (Effondrement) | Three rounds on floors of snow that crumble under your feet, each with a hazard and a modifier; a point a second up, 30 to the last one standing. |
| The Maze (Le Dédale) | Both race the month's layout at once, each against the other's best ghost; the faster finisher wins. |
| The Pass (La Passe) | Build a bridge of wool across the void and drop into the other's goal, sword and bow in hand; first to 5 goals. |
| The Cage (La Cage) | A duel, best of 7 rounds: pick a kit on a pedestal, then knock the other off the floor, or hold the gold centre for 8 s. |
| The Descent (La Descente) | Together against the Abyss: go down level by level, revive each other at the brazier for half the loot, and climb back with it before the ember dies. |
| Bed Wars (Guerre des lits) | Base against base over the void: buy at your shopkeeper with the iron and gold of your forge, bridge to the other bed and break it, then finish them before they finish you. |
| Overload (Surcharge) | Each clock drains: race for the energy crystals of the arena with the rockets, the gusts and the wings; the last one in the air wins. |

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
| The featured mode | each week one game of the catalogue is on the poster, and its rounds give their experience twice (a line `progress.xp.featured` as large as the round's own, before the challenges). The games take their turns in the catalogue's order, six a season: Season 1 puts Collapse, The Maze, The Cage, Replica, The Wall and The Pass on the poster, Season 2 the next six, then round again, so that a small public plays the same mode together that week. A game an admin turned off gives its week to the next game on, and the other weeks keep theirs |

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
to the servers of the network in the config of their realm
(`RealmConfig::season`), and their mods read it with `network::season()` (`docs/MODS.md`). A
Game Night's own experience (`credit_night`) does not climb the track; its rounds do.

**What the players see.** The profile (key J) has a tab Season: the season and its week with
the days left (or the days before it begins), the mode on the poster, the tier and its bar, then
the track, a pip by tier lit once reached, every fifth gold, and the cards of its six cosmetics
(`client/src/ui/menus/profile.rs`). The results of a round show the doubled experience as a line
of where it came from, then the tier of the season and its bar, filling with the level's, and a
toast for each cosmetic of the track reached (`round_results.rs`); the shards of the tiers count
up with the round's. The lobby says which mode is on the poster: a line in the chat of every
arrival (`lobby.featured`), the board of the Heart (`lobby.place.board_season`), and a fourth
rule on the card of its islet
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

## The bench

A game is tried on this computer, without the hub or the official server, on the bench: Home →
**Mini-game bench**, in the DEV pill of the top-left corner (shown in the developer mode, Settings → Interface →
Developer mode, when the data folder holds the sources of a game, `<game>/mod/`, as a checkout does), or
`just bench <game>` (the client's `--bench <game>`). The game runs in the solo server, on an
ephemeral void world of its own, with the network pack `<game>` and a hub of its own on this
computer (`server/src/bench.rs`): the profiles, the queue, the results, the shards and the
ghosts answer as the hub's would, without accounts (a player is the account of its name), the
ghosts kept in `bench/ghosts/` of the game folder. `network.bench()` is true there, and the kit
then lets a single player start any round, a game of teams included.

```
just mod-dev <game>     # in a terminal: builds the pack at each save, profile mod-dev
just bench <game>       # in another: the game, its gameplay.wasm swapped in at each build
just bench <game> 3     # a dedicated bench server on port 8000 and 3 clients that join it
```

At each build the server swaps the new `gameplay.wasm` in at a tick boundary, with the round's
state (State, below), and the game tells it in a toast; a build that fails is told too, with
the first error of the compiler (`just mod-dev` writes it to `<game>/build-status.txt`). A
change of `worldgen.wasm` shows in the chunks generated from then on: **Restart the game** in
the pause menu opens the game again on a new world. **Back to lobby** comes back to the bench's
menu; a game the lobby's queue would send to opens at once.

The lobby (`games/lobby`) is on the bench too, first, run as the network's lobby: its
portals and `/play <game>` open that game on a world of its own (a few seconds of loading, where
the network moves a player to an instance already running), and Back to lobby from a game opened
so goes back to a new lobby. **Leave the bench**, in the pause menu, goes back to the bench's
menu. Its Hall of Records stands empty, and the Workshop, Game Night and groups, which need the
hub's accounts, do nothing there. A game whose `gameplay.wasm` is not
built is built when it is opened (`tools/dev/build-mods.sh --dev`).

A game opens in a few tenths of a second: the bench loads no mod of the content's packs (the
Abyss's, of no use on a void world), each server started takes the mods' compiled code from the
cache (Building and the dev loop, `docs/MODS.md`), and a server of the bench has the mods of
the other games compiled meanwhile, so that a portal or `/play` finds them ready.

Before a push, `just build-mods <game>` builds it in release, as the official network runs it.

The bench's menu has the games of the network in a category, and the packs of the content
(`assets/content/<pack>`, the Abyss) in another, to work on a pack's worldgen: each opens a new
world of a random seed, never saved, with the mods of the content's packs last built, its player
in Creative at the edge of the well the pack's worldgen dug around `/locate <pack>`, looking into
it (`server::bench::spawn_at_rim`: the nearest rim the sky wells show, on its ground). Rebuild
the pack (`just build-mods --dev abyss`, or `just mod-dev abyss`), then **Restart the game** in
the pause menu: a new world with the new worldgen, without restarting the game. From the
command line: `just bench abyss` (the client's `--bench abyss`, a world for a pack of the content
that no game of the network is named after). A pack whose mods are not built is built when it is
opened, as a game is.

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
