# The agent bridge: an AI agent acting in a solo world

**Status:** lot 1 (the bridge, on the server) on `main` since 2026-12-11; `/claude` (talking to
Claude from the game's chat, over an MCP endpoint of the bridge) built on `feat/claude-chat`,
2026-12-11. The study (needs, approaches measured, lots L0–L6, decisions D1–D6) is the artifact
"Claude dans ton monde". As built: below.

The player of a solo world asks an agent on the same computer to act in the world while they
play: build a house where they stand, lay a vehicle to try, run commands. They ask it from the
game's chat (`/claude build me a house`), or from an agent they run themselves (Claude Code in
T3 Code or a terminal). The agent sends small JSON requests to the game's embedded server; what
it does shows at once, and each build is one step of the player's own undo.

## Talking to Claude from the chat

`/claude <message>` in a solo world hands the message to Claude Code, the `claude` CLI of the
player's computer, which must be installed and signed in to a Claude account (run `claude` once
in a terminal). The game never sees the account: it runs the program the player installed.

1. The first `/claude` opens the bridge, as `/agent on` does, and tells the player.
2. The server writes the message in the chat of every player, under the player's name
   (`@Claude build me a house`), and runs, in `<game folder>/agent/`:

   ```sh
   claude --print --output-format stream-json --verbose --restricted --tools "" \
          --strict-mcp-config --allowedTools mcp__rustcraft --disable-slash-commands \
          --system-prompt <guide> --mcp-config agent/mcp.json [--resume <conversation>]
   ```

   with the message on its input. `--restricted --tools ""` leaves it no shell, no file, no
   web, and none of the player's settings, hooks or plugins; `--strict-mcp-config` none of the
   player's MCP servers: its only tools are the bridge's (below). The guide
   (`agent::claude::guide`) tells it its part, to answer briefly in the player's language, how
   to build (`/fill` for boxes, `build` for details), and lists the commands, the blocks an edit
   may lay and the spawn eggs, read from the game.
3. Each text Claude writes, notes on the way included, goes to the chat of every player under
   the name `Claude`, cut in lines of the chat. A failure (not installed, not signed in, a CLI
   too old for the options, its limits reached) is told to the player alone, in their language
   (`claude.*` in `assets/lang/`).
4. The next `/claude` continues the conversation (`--resume`) until the world closes. One message
   at a time: another while Claude answers is refused. `/agent off` stops Claude at once and
   closes the bridge.

Only the player of a solo world talks to Claude: a friend's `/claude` is refused, so nobody else
drives the player's Claude, and the agent's own `command` refuses `/claude`. Timings measured with
the default model: a small wooden house (249 blocks) in 21 s, a window added to it in 7 s.

## The MCP endpoint

While the bridge is open, `<game folder>/agent/mcp.json` (readable by its owner only) configures
an MCP client for it, which any Claude Code may use too:
`claude --mcp-config .run/client-1/agent/mcp.json`. The endpoint is `POST /mcp` with the same
token: the Streamable HTTP transport of MCP, each JSON-RPC request answered in the body of its
POST (`initialize`, `ping`, `tools/list`, `tools/call`; a notification gets 202; no `GET`
stream, no session id). Its tools are the requests below but `ping` and `say`: `here`,
`blocks`, `build`, `command`, `undo`, `redo`. A tool's result is the request's JSON answer as
text, an error of the tool when it is `"ok": false`.

## Using it

1. In the solo world, type `/agent on`. The server listens on a free port of `127.0.0.1` and
   writes `<game folder>/agent/session.json` (readable by its owner only):
   `{"url": "http://127.0.0.1:PORT", "token": "...", "world": "...", "player": "...", "pid": N}`.
   With `just play`, the game folder is `.run/client-1` of the checkout.
2. The agent POSTs each request to `url` with `Authorization: Bearer <token>`:

   ```sh
   S=.run/client-1/agent/session.json
   curl -s "$(jq -r .url $S)" -H "Authorization: Bearer $(jq -r .token $S)" \
        -d '{"op":"here"}'
   ```

3. `/agent off`, or the player leaving the world, closes it and removes the session file. Other
   players are told in the chat when it opens and closes.

## Requests

Every answer is a JSON object with `"ok": true` and its fields, or `"ok": false` and `"error"`,
a sentence for the agent. HTTP statuses: 200 for both, 400 for a body that is no request, 401
without the token, 503 once closed.

| `op` | Fields | Answer |
|------|--------|--------|
| `ping` | | `world`, `player` |
| `here` | | `name`, `feet` (x, y, z), `block` (the cell of the feet), `eyes`, `look` (a unit vector), `facing` (`north` is -z, `east` +x), `target` (`at`, `block`, `face`, `place`: the empty cell before the face; `null` past 96 blocks), `mode`, `flying`, `time`, `others` (`name`, `feet`) |
| `blocks` | `min`, `max` (corners, both included) | `min`, `size`, `palette` (`"air"` first), `cells`: an index of the palette per cell, -1 where no chunk is loaded, x first, then z, then y; 262 144 cells at most |
| `build` | `palette` (block names), `cells` (`x, y, z, index` per cell) | `changed`, `undo`, `redo` (the steps of the history), once the edit ended |
| `undo`, `redo` | | as `build` |
| `command` | `line` (with or without `/`) | `answer`: what the server answered the player, empty when it answered otherwise |
| `say` | `text`, `name` (default `Claude`) | |

Block names are those of the vehicles' blueprints: `oak_planks`, `brick_stairs@east`,
`vehicle_flap@up@east`; `air` empties a cell. The names `blocks` returns are names `build` takes.
A cell given twice takes its last block. A build is refused whole when a cell lies in a chunk
not loaded, a block may not be laid by an edit (a door, a bed: the tall blocks), or it holds more
than `MAX_EDIT_CELLS`.

## How it is made

- `server/src/agent/`: `http.rs` listens (one thread, a thread per connection, keep-alive,
  `Content-Length` bodies only) and hands each request to the world tick through a channel with
  a one-shot reply; `api.rs` holds the requests and the pure functions that answer them;
  `mod.rs` the resource `AgentBridge` and its systems.
- The systems run in the world tick, around the operators' edits: `agent_switch_system` (opens
  and closes on `/agent`, closes when the player left), `agent_requests_system` (answers what
  reads, orders the rest), then `world_edit_access_system` and `world_edit_system`, then
  `agent_replies_system` (answers a build, an undo or a redo once its edit ended, by the ticket
  of its order, `Origin::Agent`).
- A build is an order of the player in the world edits (`WorldEdits::order_cells`, a
  `CellEdit`): the same budget per tick, the same history (Alt+Z and `/undo` take it back), the
  same refusals. It is a server-side order, not one of the protocol.
- A command is run by the dispatcher as a chat message of the player
  (`handlers::chat_message`, which now returns the command's answer), at its next update.
- `mcp.rs` reads the JSON-RPC of `/mcp` into the same requests; `claude.rs` runs Claude Code
  (a process killed when its run is dropped, a thread reading its output) and reads its JSON
  lines; `claude_system`, after `agent_switch_system`, takes the `/claude` of the tick and writes
  in the chat what the run told.

## Safety

The bridge is off until the player of the solo world types `/agent on`; nobody else may open it,
and a server that is not a solo world's never does. It listens on `127.0.0.1` only, and refuses
a request without the token (128 random bits), written in a file only its owner reads. The agent
acts as the player, with the player's rights: in a solo world, every command.

## Next

- The rest of lot 1: a badge on the screen while an agent may act.
- Lot 2: the TypeScript library (`Bun`) over these requests, with shapes (walls, floors, roofs)
  and the blueprints of the vehicles.
- Then, as the study lists: spawning mobs and vehicles with their own requests (no command
  makes a mob appear: Claude gives spawn eggs), a full mirror of the mods' API.
