# World edit: the Architect mode

**Status:** v1 built on `feat/world-edit` (worktree `main-worktrees/world-edit`), 2026-12-11;
not merged. The study (needs, prior art, principles, gestures, roadmap, decisions) is the
artifact "Mode Architecte". As built: below.

Operators in Creative shape the world in large strokes: a floor, a wall, a box of stone, a dome
of glass, a hole in a hill, a building copied and laid again. The tool is a mode of the game,
not an item: one key turns it on, and while it is on the mouse draws instead of breaking and
placing.

## How it plays

- **Tab** (`GameAction::ArchitectMode`) turns the mode on and off, for a player the server told
  it may edit (`EditNews::Access`) and in Creative only. A panel at the top left shows the
  settings, the selection, the history or the progress, and the keys.
- **Two clicks draw a box** on the plane of the face clicked first (`gesture::Drawing`): right
  builds with the block in hand (green, on the cells in front of the face), left carves (red, on
  the blocks behind it), Alt and a button selects (blue). The wheel thickens it between the two
  clicks (up raises a build, deepens a carving), Ctrl moves 8 a notch; the other button drops
  it. The size and the cells show under the reticle, in red past the limit. The aim reaches
  `PORTAL_GUN_REACH` (128 blocks, `raycast_far`), the plane 256.
- **The selection** is the last box drawn. The wheel pushes or pulls the side of it the aim
  meets (`gesture::aimed_side`), marked with a cross.
- **Alt and a letter** acts, the letter being the one the player's layout types (the logical
  key, or the name learned for the key): Z undo, Y redo, F fill, D or Delete clear, R replace the
  block aimed at within the selection, C copy, X cut, V paste mode (the clipboard follows the
  aim in orange, the wheel turns it, right click lays it as often as wanted, left click ends),
  E stack mode (copies toward the axis looked along, the wheel counts 1 to 64, right click lays
  them), S shape (box, cylinder, sphere), H fill (solid, hollow, walls, edges), M mask (over
  everything, in the air only, over blocks only), B mix every block of the hotbar, A whether a
  paste lays its air, Q forget the selection.
- **In the chat**: `/fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [fill] [shape]` (corners
  relative to the feet with `~`), `/undo`, `/redo`, answered in the chat.

The mode takes the left and right buttons and the keys it reads from the game while it is on
(`world_edit::take_input`, in `PreUpdate` after Bevy's input): nothing is broken, placed or used
with them, and Alt+Z does not slide. The hotbar's wheel yields to it while it draws, pastes,
stacks or aims at the selection (`Architect::takes_the_wheel`).

## The wire

One feature message, `rustcraft:world_edit` (`shared/src/world/world_edit.rs`): the client sends
`EditOrder` (`Fill { area, shape, fill, material, mask }`, `Copy { area, cut }`,
`Paste { at, turns, skip_air }`, `Stack { area, step, count }`, `Undo`, `Redo`,
`SaveBlueprint { name, area }`, `LoadBlueprint { name, part, parts, text }`); the server answers
`EditNews` (`Access`, `Working { done, total }`, `Done { kind, changed, undo, redo }`,
`Clipboard { size }`, `Blueprint { name, text }`, `BlueprintLoaded { name, size, missing }`,
`Refused(EditRefusal)`). The shapes and fills are computed the same on both sides
(`is_filled`): the client draws what the server will lay.

## The server

`server/src/world_edit/`, a `ServerModule` (`WorldEditModule`) and two systems in the block
changes stage (`world_edit_access_system`, `world_edit_system`):

- **Rights**: every order is checked against `Permissions::may_run` (an operator, or the host of
  a solo world) when it starts, not when it is sent.
- **Limits**: at most `MAX_EDIT_CELLS` (2,097,152) cells an edit, eight orders waiting per
  author (`Busy` beyond), a box wholly loaded or refused whole (`NotLoaded`), a material of
  content blocks that fit one cell.
- **Pacing**: an edit is cut into one task per chunk; each world tick (20 a second) spends at
  most `TIME_PER_TICK` (8 ms) and `WORK_PER_TICK` (cells visited, plus `CHANGE_COST` per cell
  changed), one task of each edit in turn so that a large one does not hold the others back,
  and at least one task. Progress is told at once and every `PROGRESS_TICKS`. The ignored test
  `bench_world_edit_the_largest_fill_and_its_undo` measures the largest edit.
- **Sending**: a chunk changed in `RESEND_AT` cells or more is sent again whole to the players
  who had it (`forget_sent`) rather than as thousands of block updates; one changed in fewer
  goes through the usual block updates.
- **Undo**: each task records what it replaced (`apply::ChunkRecord`: the cells, and the
  contents of chests and furnaces), and restoring a record returns the record of what it undid,
  which is the redo. `HISTORY_STEPS` (32) edits and `HISTORY_CELLS` cells per author, not saved;
  a new edit clears the redo.
- **Clipboard**: a copy is a `SavedMap` (the capture of `/savemap`), pasted through `Placement`
  with its quarter turns, so maps and clipboards share one format.
- **Blueprints**: `SaveBlueprint` captures a box as a copy does, without touching the clipboard,
  and sends its `to_ron` text back. `LoadBlueprint` comes in parts of at most
  `BLUEPRINT_PART_BYTES` (512 KiB: a client's message is of 1 MiB at most), which
  `WorldEdits::order` joins, in turn, into one order with the last part, `MAX_BLUEPRINT_BYTES`
  (32 MiB) at most; the parts of a player who may not edit are not kept
  (`handle_feature_message`). The whole is read by `SavedMap::parse_lenient`, which lays air for
  the blocks this content lacks and names them, into the clipboard.

## Blueprints

The second study ("Plans de l'Architecte") asked for builds kept and moved between worlds. A
blueprint lives with the player, not with a world: one file per blueprint in the folder
`blueprints` of the game folder (`client/src/world_edit/library.rs`), its name as its file name
(`is_blueprint_name`: letters of any language, digits, spaces, `-`, `_`, apostrophes), its text
that of a saved map, so that a pack can place it from its `maps/`. In a page, the files are
entries of `localStorage` (`storage::files_in`).

Alt+P opens the library: a name field that saves the selection, then the blueprints by name with
their size (read from the text, `library::size_in`), Place and Delete (asked first). The client
keeps only the text of a blueprint it asked for (`Architect::saving`): a server writes no other
file. Place sends the parts one a frame (`library::Outbox`), so that the player's other messages
are not held back, and the mode pastes the blueprint once it is the clipboard.

## Not in v1

Brushes (sculpt, smooth, raise, paint), terrain-aware tools, the clipboard kept across sessions,
a menu of materials with weights, mirror and rotate on other axes, a remote selection by
coordinates, and undo saved with the world. The study orders them in waves after this one. For
the blueprints: thumbnails, a library of the server or of the account, files dropped on the
window, and other games' schematics.
