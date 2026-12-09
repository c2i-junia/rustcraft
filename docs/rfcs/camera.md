# The camera ("La Chambre claire")

**Status:** the playable proof of concept (lot L0) built on `feat/camera` (worktree
`main-worktrees/camera`), 2026-12-10; not merged. The study (vision, concept art, roadmap,
decisions) is the artifact "La Chambre claire". As built: below.

A photo camera players craft, raise, frame and fire. Each shot becomes a real print: an item of
its own that carries its picture, its author, its day and hour, its lens, its film and the
creatures the server saw in it. Prints are held, given, hung over photo frames, and the full
picture of each shot is saved beside the game as a negative.

## How it plays

1. Craft a **Camera** (iron, glass, a copper ingot for the lens). It is a tool, one a slot.
2. Right click raises it: the hand, the off hand and the hotbar's keys step aside, and a 3:2
   viewfinder shows (thirds, corners, the lens, the film, the paper left, the keys).
3. The wheel turns the lens through ten focal lengths, 18 to 200 mm; keys 1 to 6 pick one of
   six films. The game's field of view follows the lens (`Zoom::lens`), and the mouse slows
   with it (`Zoom::look_scale`).
4. Left click fires: the screen goes dark for a frame (the shutter), the HUD hides, the
   player's camera is captured, and the shot is developed off the main thread.
5. The server prints it on a **Paper** of the inventory (none needed in Creative), which turns
   into a **Photo**. Its icon is its own picture; its tooltip shows the picture and its lines;
   held, it shows large at the bottom right.
6. Right click on a **Photo Frame** with a photo hangs it over the whole rectangle of free
   frames around the one clicked, up to 8×8. Right click again takes it back; breaking a frame
   drops it.

## The pipeline

Client (`client/src/photo/`):

- `viewfinder.rs`: raising, the rings (lens, film), the overlay, hiding the HUD for the
  capture (the root UI nodes are hidden before visibility propagates, shown again next frame).
- `capture.rs`: `Screenshot` of the eye camera's render target, kept by an observer; the frame
  (`frame_rect`) is cut out, shrunk to 768×512 by area average, developed (`film.rs`), encoded
  as JPEG at the first quality from 88 down to 50 that fits 384 KiB, and sent as
  `PhotoRequest::Print` (with the film, the lens, the eye and the rotation). The full-size
  picture is developed too and saved as a PNG in `<game folder>/photos/`.
- `film.rs`: the six films (Colour, Vivid, Silver, Sepia, Cyanotype, Infrared): a tone curve on
  the sRGB values, a vignette, a fixed grain (the same on the print and on its negative).
- `prints.rs`: the prints the server sends, decoded once into a picture and a 32×32 icon; the
  held print; the hung prints (unlit quads over the frames, cropped to the wall's shape).

Server (`server/src/photos/`):

- `mod.rs`: a print is refused when the rule `photography` is off, the player holds no camera,
  has no paper outside Creative, fired less than 0.75 s ago, or sent a picture that is not a
  768×512 JPEG of 384 KiB at most. Otherwise it gets a `PhotoId`, its JPEG is saved under
  `<world>/photos/`, and a paper becomes `Photo { id }`. Other players near hear the shutter.
  Each player is sent the pictures of the prints it holds or may see hung (within 160 blocks).
- `subjects.rs`: the creatures in the frame, by the share of the picture they fill (3 % at
  least), within 160 blocks and in sight, nearest first, eight at most.
- `frames.rs`: the rectangle of free frames a print spans; `hung.ron` keeps the hung prints.

Shared (`shared/src/world/photos.rs`): the ids, the films, the messages (`PhotoRequest`,
`PhotoNews`), the sizes, `focal_fov` (a 24×36 frame: `2·atan(12 / f)`), the frames' geometry.
The feature `rustcraft:camera/photos` goes over the chunks' channel when it is heavier than 4 KiB
(`shared/src/channels.rs`), so that a picture never holds up the world's messages.

Content (`assets/content/rustcraft/photography.ron`): the block `photo_frame`, the items `camera`
and `photo`, two recipes. The rule `photography` is a setting of the core module, so every
world, old ones too, has it, on by default.

## Tests

- `client`: films, frame, icon, prints' lines, the develop-and-encode path
  (`photo::capture::tests`), and one end-to-end test from raising the camera to the photo in
  hand (`e2e::photo`).
- `server`: subjects, frames, saving the prints; `server/tests/photos.rs` for printing, the
  refusals, two shots at once, hanging and dropping a print.
- `shared`: the messages, the JPEG header, the frames, the channel of a heavy print.

## Next (from the study)

L1 tripod, self-timer, flash; L2 long exposures and panoramas; L3 lenses as items and depth of
field; L4 the Codex bestiary of best shots and an album; L5 a photo hunt mini-game (the print
knows where it was taken); L6 a gallery in the hub. Open decisions D1–D8 are in the study.
