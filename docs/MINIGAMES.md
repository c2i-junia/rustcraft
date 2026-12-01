# Writing a mini-game

A game of the official network (`floor`, `course`, `arena`) is a network pack: a folder of
`data/network/<game>/` whose `mod/` builds a `gameplay.wasm` (and a `worldgen.wasm` for its map),
which a server loads with `--network-pack <game>` (`docs/MODS.md`). Its gameplay is written with
the kit of the mini-games, `crates/minigame-kit/` (`rustcraft-minigame-kit`): the game says what
happens in its round, and the kit runs the rest, from the waiting room to the way back to the
lobby.

## The round

| Phase | What the kit does | Hub phase |
|---|---|---|
| Waiting | Each arrival is healed, fed, emptied, put in the idle mode (Adventure) at `waiting_spawn`, which it respawns at. Once `min_players` are there a countdown of `countdown_secs` runs (titles at 10 and from 5 to 1); it stops (title "not enough players") when a departure leaves too few, and drops to `full_countdown_secs` once `max_players` are there. An arrival past `max_players` is sent back to the lobby. | `waiting`, told again at each arrival and departure |
| Playing | The teams are dealt in turn, in the order of arrival, and told to the server (`Host::set_team`, `players::set_team`), whose players of a team do not hurt each other; everyone is healed, fed and emptied, then `Game::on_start` places them. Each tick calls `Game::on_tick`. A death calls `Game::on_death` (by default the player is out). A player who is out, or who arrives now, is a spectator: emptied, in the idle mode, at `spectator_spawn`, which it respawns at. A participant who leaves is out. The round ends when `Game::is_over` says so (asked after each hook), or when no participant is left. | `playing` |
| Ending | `Game::results` gives the standings (a participant it leaves out is put last); they go to the hub once (`network::report`, accounts kept for those who left; a player without an account is left out). Titles "Victory!"/"Defeat" with the winners, the podium in the chat and in the side panel, for `ending_secs`. Each player is told the coins the hub credited (`report_result`). | `ending` |
| Closed | Everyone is sent back to the lobby (`network::to_lobby`), asked again every 5 s for a player the hub could not place; whoever comes is sent back at once. | `ending` |

`/lobby`, for every player, sends its author back to the lobby at any time.

The side panel of each player follows the phase: the players and the countdown while waiting,
`Game::sidebar` during the round (by default the time, the players left, each team's, and
"Spectating" for a spectator), the first three and the player's place on the podium. It is cut to
15 lines of 40 characters and sent only when it changed.

**The end of the server.** A mod cannot stop its server: once everyone is back in the lobby the
instance is empty, in phase `ending`, and the hub stops it after its idle timeout
(`hub/src/realms/monitor.rs`, 10 minutes), as a hosted world. The hub sends no one to it
meanwhile, but it holds a place of `--network-max-running` until then.

## A game

The worked example is Breaking Ground, `data/network/floor/`: its `common` holds the map and the
spawns (tested natively), its `worldgen` lays the map in a void world, its `gameplay` is the
`Game`, and `server/tests/floor_pack.rs` plays a whole round of it with a hub of the tests. The
sketch below is its core.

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
        Settings::new("Breaking Ground", 2, 12, SPAWN)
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
tick and `/lobby`, then calls `Game::setup`, where the game registers what else it needs
(`on_blocks`, its commands) and sets the world's rules. A game that needs a hook the kit does not
pass on writes its own `Gameplay` around a `MiniGame<G>` field and calls its methods
(`player_joined`, `tick`...) with `&mut ModHost`.

### The trait

| Item | When | Default |
|---|---|---|
| `setup(reg)` | once, in `init` | required |
| `settings()` | once, when the kit is made and after a reload | required |
| `on_start(ctx)` | the round starts: teams made, players reset at the waiting spawn | required |
| `on_tick(ctx)` | each tick of the round | nothing |
| `on_death(ctx, player, killer)` | a participant not out died | `ctx.eliminate(player)` |
| `on_respawn(ctx, player)` | a participant not out respawned | nothing |
| `on_leave(ctx, player)` | a participant left during the round (already out) | nothing |
| `is_over(ctx)` | after each hook of the round | required |
| `results(ctx)` | once, when the round is over | required |
| `sidebar(ctx, viewer)` | each tick of the round, per player | time, alive, teams |
| `on_block_broken`, `on_block_placed` | with `reg.on_blocks()` | nothing |
| `command(ctx, name, args, player)` | a command registered in `setup` | an error |

`Settings::new(title, min, max, spawn)` gives a countdown of 20 s (5 s once full), a podium of
10 s, no teams, and waiting and watching at `spawn` in Adventure; its fields change the rest
(`teams: vec!["Red".into(), "Blue".into()]`, `spectator_spawn`, `idle_mode`).

### The context

`Ctx` holds the server, `ctx.host` (the trait `Host`: teleport, health, hunger, inventory, game
mode, spawn, items, chat, titles, action bar...), and the roster: `alive()`, `is_alive(p)`,
`participants()`, `spectators()`, `connected()`, `team_of(p)`, `team(t)`, `name(p)`,
`member(p)` (account, role, team, when it was out), `elapsed_ticks()`, `elapsed_ms()` (for a
`time_ms`), `phase()`, `settings()`. `eliminate(p)` puts a participant out: a spectator at once,
or when it respawns if it is dead. `tell_all` and `title_all` reach every connected player.

Two rankings are ready: `survival_standings()` (those not out share the first place and win,
then the last out first; the score is the seconds survived) and `team_standings(&scores)` (the
players of the best team share the first place; each takes its team's score). A game with its
own ranking returns its `Standing { player, placement, won, score, time_ms }` list.

The texts the kit shows as titles are keys of `data/lang/*.ron` (`minigame.*`); its chat lines
and its side panel are in English, as the server's other messages.

## State

The kit's state (`KitState`: phase, roster, standings, whether the results went) and the game's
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
run natively, which is why Breaking Ground keeps its rules of play in `common` and is played
whole in the server instead. In the server, a network pack is tested in `server/tests/` with the
built `.wasm` (`just build-mods <game>`), as `floor_pack.rs` does.
