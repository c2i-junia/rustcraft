# The agent bridge: an AI agent acting in a solo world

**Status:** lot 1 (the bridge, on the server) on `main` since 2026-12-11; `/claude` (talking to
Claude from the game's chat, over an MCP endpoint of the bridge), its thread on the screen and the
player's hands (`inventory`, `act`) on `main` since 2026-12-11; Claude as the director of agents,
with the drawer of their threads, on `main` since 2026-12-11; the tools that work at a distance,
the pictures and the rule that the player is never moved unasked, 2026-12-12. The study (needs, approaches measured, lots L0–L6, decisions D1–D6) is the artifact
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

Claude directs: it never does the work of the world itself. It hands each task to an **agent**, a
conversation of its own with Claude Code, and ends its answer at once; so the player can always
talk to it, ask how it goes or ask for something else, while up to four agents work side by side
(`threads::MAX_AGENTS`). The server tells Claude when an agent ends, with its report, and Claude
tells the player, or goes on with the next task.

1. The first `/claude` opens the bridge, as `/agent on` does, and tells the player.
2. The server writes the message in the chat of every player, under the player's name
   (`@Claude build me a house`), and hands it to the process of Claude, which it starts in
   `<game folder>/agent/` with the first message:

   ```sh
   claude --print --input-format stream-json --output-format stream-json \
          --replay-user-messages --verbose --restricted --tools "" \
          --strict-mcp-config --allowedTools mcp__rustcraft --disable-slash-commands \
          --system-prompt <guide> --mcp-config agent/threads/<thread>.json \
          [--resume <conversation>]
   ```

   Each message is a JSON line on its input. `--restricted --tools ""` leaves it no shell, no
   file, no web, and none of the player's settings, hooks or plugins; `--strict-mcp-config` none
   of the player's MCP servers: its only tools are the bridge's (below).
3. Each text Claude writes goes to the chat of every player under the name `Claude`, cut in lines
   of the chat. What the agents write stays in their threads. A failure (not installed, not
   signed in, a CLI too old for the options, its limits reached) is told to the player alone, in
   their language (`claude.*` in `assets/lang/`).
4. The conversation goes on until the world closes, and after (below). `/agent off` stops every
   thread at once and closes the bridge.

### The parts and their models

Each thread plays a part (`agent::roles::Role`): Claude, an agent, or an inspector.
`<game folder>/agent/claude.json`, written with its defaults the first time the bridge opens for
Claude and read again as each thread starts, sets what the player may change without building
the game again:

```json
{ "models": { "claude": null, "agents": "sonnet", "inspector": "haiku" }, "inspection": true }
```

A model is what `claude --model` takes (`opus`, `sonnet`, `haiku` or a full name), passed as
`--model`; `null`, a missing field or a value that is no name of a model (told in the log) leaves
the default of the CLI. A file that cannot be read gives the defaults.

### The inspector

When an agent that edited the world (at least one `build`, `terraform`, `path` or `scatter`
ended) is done, and `inspection` is on, an inspector starts (`Threads::inspect`): a thread titled
"Inspection: <title>", given the task of the agent, its report and the box of its edits, with the
agent's anchor and `[Game]` line. Its guide (`guide::inspector`) tells it to look at the work
from 2 or 3 points, to compare it with the task, and to look for holes, floating blocks, stairs
the wrong way, doors, light and proportions.

- Its tools (`/mcp/<id>/inspect`, `mcp::inspector_tools`) are those that read, and `tell_agent`
  to the agent it inspects only; the server refuses it anything else (`Request::only_reads`).
- Its corrections resume the agent (`[The inspector of your work: ...]`); once the agent ends
  again, the same inspector is told to look again. Two rounds at most (`MAX_CORRECTIONS`): the
  third `tell_agent` is refused, and it ends with its verdict.
- Claude is told the agent's report with a word that an inspector looks, then the verdict
  (`[Inspection ...]`) when the inspector ends without sending corrections.
- It does not count in `MAX_AGENTS`: it changes nothing in the world and uses no hands, there is
  one per agent at most, and a builder never waits behind a check. It does not refuse `undo` to
  the others either.

### The memory of a world

What Claude remembers of a world stays in the folder of the world (`agent::memory`):

- `saves/<world>/claude/memory.md`, a Markdown file the player reads and edits: `## Places` (a
  line `- name: x y z note` per place the player named), `## Tastes`, `## Ongoing` (`- name:
  text`) and `## Journal`. It is read again before each change, so that the player's edits are
  kept, and written whole through a file renamed over it. A section keeps its last 40 entries,
  the journal its last 40 lines (`MOST_ENTRIES`, `JOURNAL_LINES`).
- Claude writes it with `remember` (`section`: `places`, `tastes`, `ongoing`; `key`; `text`; `at`
  for a place, where the player stood as they wrote by default; `forget`). The journal writes
  itself: each agent that ends, stops or fails adds a line (the time in UTC, its title, how it
  ended, the box of its edits and the blocks they changed).
- Claude is given the memory at the end of its system prompt as its process starts, 8 000
  characters at most, the oldest lines of the journal left out first (`PROMPT_CHARS`). An agent
  gets the places and the tastes in the `[Game]` line of its task (`memory`), and `here` lists
  the places to every thread (`places`).
- `saves/<world>/claude/session.json` keeps the conversation of Claude: the first `/claude` after
  the world opened again runs it with `--resume`. A conversation the CLI no longer has (the
  process ends without telling one) is forgotten without a word: a new one takes the messages
  at once, with the memory. The first message after the world opened, when there is a memory or
  a conversation, tells Claude so, for it to recall where things stand if that helps; it never
  speaks unasked.

### The threads

A thread is a conversation with Claude Code and its process (`agent::threads`, `agent::claude`):
number 0 is Claude's, the agents' follow as they start.

- The process of Claude stays between its answers (about 150 MB): the next one starts in 0.5 s
  instead of the 1.1 s of a new process. That of an agent ends with its task; a message to an
  agent that ended resumes its conversation (`--resume`).
- A message written to a thread at work waits on its input: Claude Code reads it between two
  calls of its tools. `--replay-user-messages` tells when; several at once come back as one.
- Stop kills the process; the next message resumes the conversation.
- Each thread has its own configuration of the bridge, whose endpoint is `/mcp/<thread>`: the
  server knows who calls, and refuses the calls of a thread it stopped. Claude's tools are those
  that read, `command`, `undo`, `redo`, `teleport`, `remember`, and `start_agent` (a title and a
  task), `tell_agent`, `stop_agent`; it has none of the tools of the work (`build`, `terraform`,
  `path`, `scatter`, `furnish`, `act`), so that it hands the work over. An agent has the tools of the world and `teleport`, and no agent of its own.
- Each message to Claude ends with a line of the game: where the player is and looks, and the
  agents with their states (`[Game: {"here": ..., "agents": [...]}]`). An agent gets `here` with
  its task, and with each message the player writes to it. What the player does past Claude (a thread stopped, a message to an agent) is told to
  it with its next message.
- `undo` and `redo` take back the last edit of the player, whoever ordered it: they are refused to
  a thread while another agent works.

The guides (`agent::guide`) tell Claude and the agents their parts, to be brief, in the player's
language; that of the agents says how to build (read the `terrain`, draw with `shapes`, `look` at
the result, then `furnish`), and lists the commands, the blocks an edit may lay and the mobs,
read from the game.

### The player stays where they are

The player plays while the threads work: being carried beside each building is the last thing
they want. So nothing the threads do moves them:

- `command` refuses `/tp` and `/transfer` to every thread (`MOVES_PLAYERS`), in a list of lines
  too, none of which runs then.
- `teleport` (`to`, what follows `/tp`; `asked`, the player's words that ask for it) moves them,
  and only when the player wrote these words to that very thread in their last messages
  (`Threads::was_asked`). The task Claude gives an agent is not one of them.
- Nothing needs it: the land, the blocks, the chests and the mobs are read, changed and seen at
  a distance (below), and the guides say never to move the player.

An outside agent (`/agent on`) keeps `/tp`: its player talks to it elsewhere, where the game
hears nothing.

### The work is placed from where the player asked

The player writes a message and walks on: what they asked for is built from where they stood and
looked as they wrote it, not from where they are once the agent gets to it. Each thread keeps an
anchor (`threads::Anchor`): where the body and the eyes of the player were, and what `here` told
then.

- Claude's is that of the player's last message to it; an agent starts with Claude's of the
  moment `start_agent` is called, and takes a new one each time the player writes to it directly.
  That message carries its own `[Game: {"here": ...}]` line.
- `command` runs the lines of a thread with the body and the eyes of the player put at the anchor
  for the time of the dispatcher's call (`agent::stand_at`, `stand_back`): `~` in `/fill`,
  `/summon`, `/clone` and the others, what is ahead (a mob summoned without coordinates), and the
  start of a `/locate` are taken from there, without rewriting the line. The player is put back
  where they are, unless the command moved them (`teleport`, which keeps their current place).
- `here` answers where the player is now and adds `asked`: `feet`, `block`, `eyes`, `look`,
  `facing` and `target` as they were at the anchor.
- `look` without `from` nor `at` takes its picture from the eyes of the anchor, toward its look.
- `act` stays where the player is: hands are those of the body.
- The guides say that "here", "in front of me", "to my left" and `~` are taken from the `[Game]`
  line of the message, never from where the player is now.

### Where the threads work

The game shows where each thread of `/claude` works (Claude's spark, the builder of an agent):
the server tells the player of the solo world `ClaudeNews::Activity` (`thread`, `kind`, `at`,
`area`) as a thread calls a tool that names a place (`agent::activity`), one for each call at
most:

| Tool | `kind` | `at` | `area` |
|---|---|---|---|
| `look` | `Look` | the point aimed at (ahead of the eyes of the anchor by default) | |
| `blocks`, `copy_style` | `Read` | the middle of the box | the box |
| `terrain` | `Read` | the middle, on the ground there (else at the feet of the anchor) | the columns, at that height |
| `find`, `mobs` | `Read` | `near`, else where the search starts | |
| `inspect` | `Read` | the block | |
| `build`, `terraform`, `path`, `scatter` | `Build`, at each layer laid | the middle of the layer | the box of the whole edit |
| `furnish` | `Furnish` | the block | |
| `act` | `Hands` | the first block or mob a step aims at | |

An outside agent (`/agent on`) tells none.

### A build rises layer by layer

A `build` of a thread of `/claude` does not appear at once: the server lays it a layer of y at a
time, from the bottom up (`CellEdit::rising`, `world_edit::Rise`), so that what stands is real
(it collides) while it rises. The first layer is laid as the edit starts, the next ones
`layer_ticks` world ticks apart: `RISE_TICKS / (layers - 1)`, at most `LAYER_TICKS`, at least one,
so that a build rises in about 1 to 3 seconds and a very tall one a layer each tick. A build of
one layer is laid at once.

- An edit that clears more cells than it fills (a `build` of air, a `terraform` that digs) sinks
  instead, from the top down (`CellEdit::sinking`, chosen by `CellEdit::layered`): a hollow reads
  as it goes deeper, where a dig from the bottom would show nothing until its top went last.
- It stays one edit and one step of the undo; its answer comes once its last layer is laid; each
  layer laid is told as an `Activity` (`WorldEdits::agent_layers`). It sends no progress news
  (`EditNews::Working`): it shows itself.
- Its tasks are a layer within a chunk each, so a chunk changed in `RESEND_AT` cells of a layer
  or more is sent again whole at that layer: at most once per chunk and per tick.
- The next orders of the player (an `undo`, a `/fill`) wait behind it, as behind any edit.
- Stopping its thread does not stop it: it rises to its end, a whole step of the undo. A layer in
  a chunk that is no longer loaded is skipped, and the undo takes back what was laid.
- The builds of an outside agent (`/agent on`), the edits of the operators and `/fill` are laid at
  once, as before.

### On the screen

`client/src/ui/hud/claude/`, for the player of the solo world alone:

- **A badge** at the top right for each thread at work (`badges`): a beating light, the task, the
  time it has taken at the right edge and what it does (the tool it called and waits for, by its
  name in the language files and what it asked in words, else its last text; a failed thread
  says why). Under it, a thin bar while a build rises (see below). It lingers a few seconds at the
  end. A click on it, the cursor free (the chat open), opens the thread.
- **A drawer** (`panel`), the one of the friends (`ui::widgets::drawer`): Claude's plan if it wrote
  one (`plan`), then the threads as cards, Claude first, then the agents at work, then those that
  ended, each with its light, what it does or its report (or why it failed), its time, its bar and
  its Stop. Enter or a click opens a thread; Escape goes back, then closes. `/claude` alone or F12
  (`GameAction::OpenThreads`) opens it.
- **The plan** (`plan`): Claude calls `plan` (its tool alone, `server/src/agent/plan.rs`) for a
  request of several tasks, with its steps, each naming the agent that does it by number or title;
  the game is told `ClaudeNews::Plan { steps }`, whole each time. A box a step: empty, under way,
  ticked or failed, with its time. A step with an agent follows the agent (a stopped one counts as
  failed) unless Claude set its `state`; the others take the state Claude gives.
- **The progress of a thread**, on its card and its badge: only while it lays a build, from the
  `Build` Activity of each layer (`at`) and the box of the build (`area`): the part of its layers
  laid, which only rises, until the build is answered. No bar rather than a wrong one.
- **A transcript** (`transcript`), as Claude Code's: what the thread was asked, its texts, each
  tool called on one line (`tools`: a dot that turns from waiting to done or refused, the tool's
  name, what it asked in words rather than JSON, cut to the width), which a click unfolds with its
  answer; a refusal shows under it, folded or not. Then the agents that ended, the end of each
  answer with its time and turns over a rule. An empty thread says so. It follows its end unless
  the player scrolled up.
- **Pictures** (`gallery`): the game keeps a smaller copy (512 x 320) of the last pictures of each
  thread (`picture::Gallery`, 6 a thread and 24 in all), told by `ClaudeNews::Look { thread }`;
  the transcript shows a thumbnail in place of the call of `look`, the n-th picture of a thread
  for its n-th call. A click shows it large over the game; a click or Escape closes it.
- **A toast** as an agent ends (`notices`): its title, how it ended, and where it worked from the
  player ("40 m north"), from its last Activity.
- **A field** at the foot of the drawer, which writes to the thread shown, and to Claude from the
  list.
- **A word to Claude** without the drawer (`ask`): Talk to Claude (`GameAction::TalkToClaude`,
  the period by default) opens a field over the hotbar, under a line that tells the block aimed at
  and its distance, as `here` will. Enter writes to Claude (`ClaudeOrder::Tell` to `MAIN_THREAD`,
  which the server anchors where the player is as it takes it, as `/claude`), Escape closes; the
  game goes on behind.

Their work shows in the world too (`scene`, `builders`, `marks`, from the state of `crew`), as the
server tells it with `ClaudeNews::Activity { thread, kind, at, area }` at each tool that names a
place (Look, Read, Build, Furnish, Hands) and at each layer of a build:

- **Claude's spark**: a small amber diamond with a faint halo, over the right shoulder of the
  player once it talked to Claude in this world, behind the eye in first person. It follows the
  turns of the player eased, bobs, beats while Claude works, lights up at each of its texts, and
  turns and slides a little toward the `at` of its last Look while at work.
- **A builder** for each agent at work: a small cyan block with two eyes that leaves the spark,
  flies (eased, its speed bounded) to the `at` of the last Activity of its agent and hovers over
  it facing the player, over the layer it lays for a Build with a ray down to it. Once its agent
  ended (Done, Failed or Stopped) it flies back to the spark and fades. The Activity of a thread
  unknown or ended is ignored.
- **A beam** over the `area` of the last Build of each agent at work, pale, cyan and seen from
  afar, and the outline of that `area`; both go as the agent ends.
- **A mark** on the minimap for each of these sites, held at its edge toward one beyond it. The
  compass has none: its needle is a picture of the item, with no room for a mark.
- **A soft sound** at the builder at each layer: the placing of a wooden block, low, on the bus of
  the effects.

All of it is on a render layer of its own (`CLAUDE_LAYER`) that the player's camera alone draws:
the pictures of `look` and the portals never show it. Its materials are unlit, cast no shadow,
and no light is added. Settings → Interface → "Claude in the world" (on by default) hides the
spark, the builders, the beams, the outlines, the marks and the sounds. With a server that sends
no Activity, the spark still beats and lights up, and the builders wait beside it.

The server tells them through the feature message `rustcraft:claude` (`shared::claude`):
`ClaudeNews::Thread(ThreadHead)` as a thread starts or changes state, `Line { thread, line }`,
and `Show`; the game sends `ClaudeOrder::Stop(thread)` and `Tell { thread, message }`, which the
server takes from that player only. The lines are read from the JSON lines of Claude Code
(`assistant` text and `tool_use`, the `tool_result`s of the `user` messages, the `result`), cut to
240 characters, the long arrays of an answer (the cells of a read) as their count. The game keeps
the last 400 lines of each thread.

Only the player of a solo world talks to Claude: a friend's `/claude` is refused, so nobody else
drives the player's Claude, and the `command` of the threads refuses `/claude`. Timings measured
with the default model, for "a small wooden house behind me, and a stone tower at my left": both
agents at work within a few seconds, "how is it going?" answered in 1 to 2 s while they built, the
tower told done after 29 s and the house after 51 s (323 blocks in all).

## The MCP endpoint

While the bridge is open, `<game folder>/agent/mcp.json` (readable by its owner only) configures
an MCP client for it, which any Claude Code may use too:
`claude --mcp-config .run/client-1/agent/mcp.json`. The endpoint is `POST /mcp` with the same
token: the Streamable HTTP transport of MCP, each JSON-RPC request answered in the body of its
POST (`initialize`, `ping`, `tools/list`, `tools/call`; a notification gets 202; no `GET`
stream, no session id). Its tools are the requests below but `ping` and `say`, and `teleport`,
which the threads of `/claude` alone have (those of their part, at `/mcp/<thread>`). A tool's
result is the request's JSON answer as text, an error of the tool when it is `"ok": false`; that
of `look` is an image.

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
| `here` | | `name`, `feet` (x, y, z), `block` (the cell of the feet), `eyes`, `look` (a unit vector), `facing` (`north` is -z, `east` +x), `target` (`at`, `block`, `face`, `place`: the empty cell before the face; `null` past 96 blocks), `mode`, `flying`, `health`, `food`, `effects`, `time`, `hour`, `weather`, `biome`, `difficulty`, `others` (`name`, `feet`) |
| `look` | `from`, `at` (points), both optional | a picture of the world drawn by the game of the player, from any place toward any other; what the player sees without them (`jpeg`, in base64) |
| `terrain` | `min`, `max` (`x, z`), `step`, `top` | `ground` (the height of each column, rows from the north), `surface` (a letter for its block, told by `legend`), `over` (how high what stands on it reaches: trees, plants); 4 096 columns at most, read from the sky or from `top` down |
| `find` | `block` (a name or words of it), `radius`, `count` | `found`: the nearest blocks of that name (`at`, `block`, `distance`), 128 blocks away at most |
| `mobs` | `kind`, `radius` | `mobs`: those around the player, the nearest first, with their health, owner, and whether they are young or still |
| `inspect` | `at` | `block`, and what it `holds` (a chest), smelts (`furnace`), says (`sign`) or `shows` (a frame, a pot) |
| `search` | `what` (`blocks`, `items`, `mobs`, `sounds`, `effects`, `enchantments`, `biomes`, `blueprints`), `text` | `names` of the game that hold every word of `text` |
| `recipe` | `item` | how it is `crafted` and smelted, what it burns, what it goes into, the enchantments it takes |
| `wait` | `seconds` | once they went by, 120 at most |
| `blocks` | `min`, `max` (corners, both included) | `min`, `size`, `palette` (`"air"` first), `cells`: an index of the palette per cell, -1 where no chunk is loaded, x first, then z, then y; 262 144 cells at most |
| `build` | `shapes` (below), then `palette` (block names) and `cells` (`x, y, z, index` per cell), laid over them | `changed`, `undo`, `redo` (the steps of the history), once the edit ended |
| `terraform` | `brush` (`raise`, `lower`, `flatten`, `smooth`, `carve`, `paint`); the zone: `min`, `max` (`x, z`), or `radius` around `center` (the anchor by default), 32 768 columns at most; `amount`, `height`, `soft`, `block`; for `carve`, `points`, `width`, `depth`, `water`, `level` | as `build`, with `columns` (changed), `kept` (built on, left alone), `trees_moved`, `trees_removed`, `ground` (the lowest and highest top laid). Only natural ground under nothing but plants and trees is reshaped; refused whole when a column of the zone is not loaded |
| `path` | `points` (`[x, z]` or `[x, y, z]`; one: from the anchor), `width` (1 to 9), `block`, `border`, `stairs`, `water` (`avoid`, `bridge`), `bridge`, `rails`, `tunnel`, `lanterns` (every so many cells), `lantern` | as `build`, with `route` (`[x, y, z]` of each cell of its middle, y the top of the road), `length`, `stairs`, `bridge`, `lanterns`, `kept`. Its line is an A* over the columns, side by side, a block up or down at most from one to the next, around buildings and water (or over water on a bridge whose deck goes level or a block up or down); a tunnel goes straight at an even slope, 3 blocks of room under the hill |
| `scatter` | the zone (as `terraform`); `kinds` (the trees, bushes and spikes of the generator, `rock`, `boulder`, or a plant by its block), `weights`, `density` (0 to 1, the share of the columns tried), `spacing`, `on` (grounds), `seed` | as `build`, with `grown` (a count by kind) and `placed` (`kind`, `at`, the cell over the ground). Only on natural ground, out of water, into air and plants only, nothing resting on a block a player laid |
| `copy_style` | `min`, `max` (corners) | the palette of the building in the box by use: `walls`, `floor`, `roof`, `frames` (around the openings, the corners), `openings` (doors, glass, panes), `details` (what is no whole block), `fill`; each `[block, share]`, the most used first, the land under and around it left out. Plans need no tool of their own: `/blueprint save`, `/blueprint load` then `/paste x y z <turn>` save one and stamp it turned (not mirrored) |
| `furnish` | `at`; `items` (`item`, `count`), `empty`, `sign`, `show`, `switch` | fills or empties a chest or a furnace, writes a sign, sets what a frame or a pot shows, opens a door, switches a lever; then as `inspect`, with what did not fit in `left`. Nothing is done when a part is wrong |
| `undo`, `redo` | | as `build` |
| `command` | `line` (with or without `/`), or `lines` (64 at most, run in order) | `answer`, or `answers`: what the server answers the player who types it, the outcome of the edit or of the search it orders included (the chat does not show it) |
| `teleport` | `to`, `asked` | as `command`; for the threads of `/claude`, only what the player asked for (above) |
| `say` | `text`, `name` (default `Claude`) | |
| `inventory` | | `selected` (the hotbar slot in hand), `in_hand`, `cursor` (the stack picked up), `open` (`what`, `at`: the table, chest, furnace... open), `mode`, `slots` (`[slot, "item xN"]` of the slots that hold something) |
| `act` | `steps` (1 to 32) | once done: `changed` (`[slot, before, after]`), `selected`, `in_hand`, `cursor`, `notes` (what a ray met before the block aimed at) |

`here` also lists the `mobs` within 24 blocks (`id`, `kind`, `at`, `distance`), the nearest
first, for `act` to aim at.

### Shapes

A `build` draws its `shapes` one over the other, so that a house is a dozen of them and not
thousands of cells (`agent::shapes`). Each has a `shape` (`box`, `cylinder`, `sphere`, `dome`,
`cone`, `pyramid`, `line`, `roof`), two corners `from` and `to`, a `block` (or a mix,
`stone,stone,cobblestone`), and optionally:

- `fill`: `solid`, `hollow`, `walls` or `outline`, as `/fill`. A hollow dome, cone or pyramid has
  no floor.
- `axis`: that of a cylinder, or of the ridge of a roof (the longest side by default). The stairs
  of a roof and of a pyramid are turned down its slopes.
- `gable` and `ridge`, for a roof: what closes its two ends, and what its ridge is made of.
- `only`: the only block it lays over, `air` for the empty cells.
- `repeat`: `dx, dy, dz, times`, for pillars, windows or floors.

A door, a bed or a wide canvas is laid whole. The shapes of a build span 2^19 cells at most.

### Pictures

`look` is drawn by the game of the player, whose world it is: the server asks it
(`ClaudeNews::Look`), it sets a camera of its own there, draws a few frames off the screen and
sends a JPEG of 1024 by 640 (`ClaudeOrder::Picture`, `client/src/ui/hud/claude/picture.rs`),
which the MCP endpoint gives as an image. The player sees nothing of it. It shows the chunks the
game has; without an answer after 20 s the request fails.

### The player's hands

`act` does what the player does with their hands, under the rules of the game: each step is
merged into the player's own inputs as its client sends them, before the server simulates them
(`agent::hands::Hands::lend`, in `handle_player_inputs_system`), so that the server checks it as
it checks a click of the player. A step holds, all optional but one at least:

- `inventory`: the actions of the open inventory, as the game sends them (`{"QuickMoveSlot":
  75}`, `{"SwapWithHotbar": {"slot": 12, "hotbar": 0}}`, `{"LeftClickSlot": 3}`, `"Close"`,
  `{"OpenChest": [x, y, z]}`), in the slot numbering the guide and the tools' descriptions spell
  out (`api::slot_layout`). A quick move of a piece of armour puts it on.
- `hotbar`: the slot in hand while the step holds.
- `click` (`use`, the right button: place, eat, open, ride, sleep; `hit`, the left: break,
  strike), aimed at a `block` (and its `face`), a `mob` (its `id`) or a `look` (a way).
- `keys` (`forward`, `back`, `left`, `right`, `jump`, `sneak`, `sprint`, `toggle_fly`, `glide`,
  `use_accessory`, `slide`, `toggle_dampeners`) and `hold`, the seconds the buttons and keys are
  held (0 to 10; one tick when 0).

Each input takes one part of a step: its inventory actions first, as many as an input carries,
then its buttons held `hold` seconds. The aim turns the camera the server simulates with, not
the player's view. A step is refused before anything is done when its block or mob is farther
than the reach of the hand: what is farther is done with the other requests. The answer comes at
the first input after the last step; an `act` whose player sends no input for 15 s (a paused
game) is given up.

Block names are those of the vehicles' blueprints: `oak_planks`, `brick_stairs@east`,
`vehicle_flap@up@east`; `air` empties a cell. The names `blocks` returns are names `build` takes.
A cell given twice takes its last block. A build is refused whole when a cell lies in a chunk
not loaded, or when it holds more than `MAX_EDIT_CELLS`.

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
  (`handlers::chat_message`, which returns the command's answer), at its next update. Its line
  ends with the edit it ordered (`WorldEdits::claim`) or the search of its `/locate`, then the
  next one runs (`errands.rs`).
- `survey.rs` reads the world and the catalogues, `shapes.rs` draws the shapes in the edit of a
  build, `furnish.rs` changes what a block holds, says and shows.
- `land.rs` holds what the tools of the landscape share: the zone, the ground of a column under
  its water, the natural ground (the rocks and the grounds of the biomes), the trees that move
  with their ground. `terraform.rs` draws the brushes, `roads.rs` finds the line of a road and
  lays it, `scatter.rs` grows the trees of the world's generator (`world::generation::grown`),
  rocks and plants: each makes a `CellEdit`, ordered as a `build` is. `style.rs` reads the
  palette of a building.
- `roles.rs` reads the settings of the parts; `memory.rs` reads and writes the memory of the world and the conversation Claude resumes.
- `hands.rs` holds the steps of the `act`s and lends them to the player's inputs; their answer
  is written by `agent_replies_system`, from the slots before and after.
- `mcp.rs` reads the JSON-RPC of `/mcp` into the same requests, with the tools of each thread;
  `claude.rs` holds a conversation with Claude Code (`Talk`: its process, killed when dropped, a
  thread reading its output, the messages it has not read yet) and reads its JSON lines;
  `threads.rs` holds the threads: it starts the agents, tells Claude their reports and gives the
  news of all; `guide.rs` writes their guides. `claude_system`, after `agent_switch_system`,
  takes the `/claude` of the tick and the `ClaudeOrder`s of the game (`AgentModule`), writes in
  the chat what Claude said, and sends its player the news.

## Safety

The bridge is off until the player of the solo world types `/agent on`; nobody else may open it,
and a server that is not a solo world's never does. It listens on `127.0.0.1` only, and refuses
a request without the token (128 random bits), written in a file only its owner reads. The agent
acts as the player, with the player's rights: in a solo world, every command.

## Next

- What the player does that no request does yet: the offers of a villager (`Trade`), the spells
  (`cast`), the respawn after a death. Walking with `keys` fights the prediction of the player's
  own client, which sends the same inputs.
- The vehicles' blueprints as builds, and a full mirror of the mods' API.
