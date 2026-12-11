# The agent bridge: an AI agent acting in a solo world

**Status:** lot 1 (the bridge, on the server) built on `feat/agent-bridge` (worktree
`main-worktrees/agent-bridge`), 2026-12-11; not merged. The study (needs, approaches measured,
lots L0–L6, decisions D1–D6) is the artifact "Claude dans ton monde". As built: below.

The player of a solo world asks an agent on the same computer (Claude Code, from T3 Code or a
terminal) to act in the world while they play: build a house where they stand, lay a vehicle to
try, run commands. The agent sends small JSON requests to the game's embedded server; what it
does shows at once, and each build is one step of the player's own undo.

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

## Safety

The bridge is off until the player of the solo world types `/agent on`; nobody else may open it,
and a server that is not a solo world's never does. It listens on `127.0.0.1` only, and refuses
a request without the token (128 random bits), written in a file only its owner reads. The agent
acts as the player, with the player's rights: in a solo world, every command.

## Next

- The rest of lot 1: a badge on the screen while an agent may act.
- Lot 2: the TypeScript library (`Bun`) over these requests, with shapes (walls, floors, roofs)
  and the blueprints of the vehicles.
- Then, as the study lists: spawning mobs and vehicles with their own requests, a full mirror of
  the mods' API, talking from the game's chat.
