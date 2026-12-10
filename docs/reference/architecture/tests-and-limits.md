# End-to-end tests and known limits

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## End-to-end tests

`main.rs` builds the `App` and hands the wiring of the client to `app::add_client`
(`client/src/app.rs`). The end-to-end tests (`client/src/e2e/`, compiled for tests only) call
the same function on an `App` with a surfaceless window, so they run the client that players
run: a `Harness` finds elements by their text, `Name`, marker or accessibility role, injects the
mouse (including the window events of picking) and keyboard as messages, and draws the cameras
into an image for the golden screenshots and the review snapshots. In game, the tests go through
the integrated server, on wall-clock time; it runs no mod but those a test puts in the `packs/`
folder of its game folder (`GameFolder::with_probe`, or a `pack` line of the file of
`e2e/places.rs`, which takes pictures of any place of a seed). How to write one is in the README.

## Known limits

- Outside of the official network the transport is not authenticated
  (`ServerAuthentication::Unsecure`): a client announces its own id, which is the hash of its
  player name, and the save of a player is found by that id. This is fine among friends, not for
  a server open to anyone: such a server runs with `--auth hub`, where the id must be the one of
  the account the player proves. Even then only the handshake is checked: the packets after it
  are not authenticated, so someone who can forge the player's UDP address can speak for it,
  and since a client picks its own id, someone who connects in a loop with a player's id keeps
  the player out (each attempt is dismissed after 5 s, `AuthTimeout`). The servers of the
  official network run netcode's secure connect tokens, issued by the hub ([Network](network.md)); hosted
  worlds and dedicated servers could take them the same way, from a hub that issues tokens for
  them.
- Block interactions are processed once per input, so once per rendered frame of the client:
  a client with a higher frame rate breaks blocks faster.
- A rider is not saved on its mount: a player who joins again stands where it sat. The passenger of a
  boat is carried by the server, a tick behind its rower. A horse's coat and gifts are rolled by the
  server, so a horse of an older save gets them the first tick it moves.
- A player is not held back by the mobs it pushes; the animals of a chunk are born once, as a
  player first comes near: a herd led away is gone for good.
- What `/give` finds no room for falls at the feet of the player up to a backpack of it (36 stacks);
  the rest is lost, and the answer says so. The item browser of creative puts into the inventory
  what fits of a stack taken from it, and forgets the rest.
- A name given at an anvil is checked by nobody: a server shows any word a player writes on its items.
- A player who dies loses its inventory for good unless it comes back
  for it within the 5 minutes its items lie there, which count on even where no player is.
- The Gnawer and the Stumpling find their way to their prey (`mob::path`, an A* of at most 400
  nodes within 24 blocks, looked for again every second or when the prey moves 2 blocks, 1600
  nodes a tick for all), but a prey farther round than that is walked at straight, toward the
  nearest cell met. The Roller still rolls straight, the Drowner keeps to the water, and the
  flyers fly straight. A Stumpling opens doors and leaves them open; no hostile breaks a block.
  The spawning ignores the game mode, so hostiles still spawn around a creative player, though
  they leave it alone.
- Nothing proves who a player is: a server knows its operators, bans and whitelist by name
  only, and a player may join under the name of an operator.
- A world still loading 10 s after the quit is stopped with the process: its server cannot be
  told to stop before it accepts the player. Its files are written atomically, so the save stays
  readable.
- Chinese, Japanese and Korean characters and emoji are in neither font, the pixel font nor Fira
  Mono: they show as missing glyphs in the chat.
- An accented letter pasted into the chat field may show for one frame in the pixel font, as a
  missing glyph, before the field switches to Fira Mono.
