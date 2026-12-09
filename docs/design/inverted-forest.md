# The Forêt renversée: the Abyss under the Lagoon

Spec of the Abyss's third stage, under the Lagoon (y -256) of the Green Deep
(`docs/design/abyss-depths.md`). The owner approved the concept artifact "La Forêt renversée"
(https://claude.ai/artifact/CBxx9Rh6WtDjooM1RQTirE) and its six recommendations on 2026-12-08
("très bien, tu vas implémenter tout ça"), asking that it be truly majestic. Its renders, from a
voxel prototype in Blender, are in `inverted-forest/`: `eye.webp` (a blue hole in the Lagoon),
`caves.webp` (the drowned caves), `window.webp` (looking through la Fenêtre from the hall),
`forest.webp` (the hero: the forest under la Dalle, the rising fall, the lake overhead).

## Intent

Under the Lagoon's water, much more depth. Blue holes, les Yeux, one in each of the Lagoon's
bodies of water, open on a web of wide drowned caverns lit by light crystals. After a swim through them, the player comes out in a dry
hall, la Salle du Seuil, standing on a slab of rock, la Dalle, pierced by a hole 60 blocks wide,
la Fenêtre. Gravity crystals round its rim turn the player from the hall's floor down the hole's
side and onto la Dalle's underside: from there the gravity pulls up, and a dark, deep green,
dangerous and majestic forest hangs under la Dalle with the player standing in it. Overhead (in
the world, far below), past a void, a great lake glows: the next stage. The stream of the hall
falls through la Fenêtre all the way down to the lake: seen from the forest, a fall that rises.

## Decisions taken with the owner

| | Question | Answer |
|---|---|---|
| D1 | The passage | La Fenêtre (not an outer ledge, not a spiral tunnel) |
| D2 | Depths | Lake at y -780: about 370 blocks of void under the forest |
| D3 | A jump into la Fenêtre | Left open at first (the jumper fell into the lake); since 2026-12-08 ("le champ gravitationnel devrait s'appliquer totalement sans trou au milieu") the window's column pulls onto the hole's side: no jump skips the forest |
| D4 | The crystals | Colour code (teal way, amber air, violet dead end), breakable |
| D5 | Light colour | One tint per zone, not coloured light per block |
| D6 | Creatures | After the landscape: not in this work |
| D7 | Les Yeux (asked after a first look, 2026-12-08: "les caves d'eau sont beaucoup trop serrées") | One eye in each body of water of the Lagoon (pools, channels, the plunge pool), all joined to the caves, which are wider |
| D8 | The caves' shape (2026-12-08: "les cavernes d'eau sont beaucoup trop fermés et linéaire, j'imaginais des cavernes aquatiques beaucoup plus extensives et larges") | The galleries become naves, drowned halls 26 to 48 across with bays, pillars and stalactites, joining the eyes' chambers in a web (loops), their air up to 14 high |
| D9 | Flying in Creative (2026-12-08) | A flyer turns with the gravity (crystals and zones) as a walker does |
| D10 | Finding the way (2026-12-09: "c'est pas clair du tout où on devrait aller, fais en sorte que ça soit super clair d'où faut aller pour arriver à la forêt inversée") | Waymarks: lines of warm light (`abyss_waymark`) with an arrow's head every 8 blocks, on the ceilings and floors of the whole network, each pointing the shortest way on to the hall's door, as exit signs do; in the loops and the dead ends too, which they lead back out of |

## The drowned caves' network

- The bodies of water (`drowned/bodies.rs`): the Lagoon's wet columns that no needle's rock or
  basin hides, joined along x and z, each column with its distance to the shore. A body of 20
  columns or more gets an eye where it is deepest from its shore, a bigger one one more per 9000
  columns, 70 apart; the hole as wide as the water round it allows (radius 2 to 14), clear of the
  needles, the curtains, the basins, the aerial roots, the wall and the other eyes.
- Under each eye a shaft, straight down a while then leaning, into a water chamber at y -291
  (radius 24 to 32) whose flat ceiling is the eyes' one water line (-277), with up to six domes
  of air over that line and one by the shaft's foot (the dive down the shaft and to the air stays
  under 40). An eye near the chamber of the eye it joins opens into that chamber; farther from
  its middle than its own shaft would lean, into a lobe of it (radius 14, all water up to the
  line) under the eye, with its dome.
- The chambers are joined in a tree (nearest first, from the cathedral), and each to its two
  nearest within 140 that the tree does not join (loops: a web, not a tree), by naves: strings
  of wide blobs (radius 13 to 20, a blob every 0.8 of it), each a bell at the water line, its
  air up to 14 high, its water 14 to 24 deep with a bumpy floor, a bay to one side of two in
  five, a pillar of rock (a stalagmite meeting a stalactite) in some, up to three stalactites
  over the air. A nave bows aside and swerves round the shafts it would pass under; a blob whose
  air would still come near a shaft's water is all water up to the line. A blob that meets
  another line (the cathedral, a route's station; 6 more off a route's tunnel), a basin or the
  region's edge narrows, else is left out, and a gallery (11 to 15 wide, on the line) goes along
  that nave too: a bead by another line or a tunnel sinks under it, all water (a sump, three
  times at most, a shaft of beads down to it), else is left out.
- One eye, at least 170 away and not on the last bell's side, joins the cathedral (y -334): a
  route of bell chambers and tunnels 11 to 15 wide going down; a route is drawn again, bowing
  aside and with more stations, while a leg would swim too long or the sump of a leg's higher
  station would go down by the lower one's air. A station that meets a bell whose line is more
  than 12 over its own goes down under it (6 at a time, three times at most) before it shares
  that line. The routes are drawn before the naves, which make way for them. The cathedral joins the last bell the same way, then the dry
  passage leads to the door. The naves' pillars and stalactites are left out where a tunnel goes by.
- The waymarks (`drowned/guide.rs`): the forms that carve cells together (or a row apart) are
  joined, and the shortest way from each to the dry passage is found over them, a swim with no
  air over it counting 1.6 times its length. Each form of the way or of a dead end gets a line
  across its ceiling and its floor, toward the form 7 blocks on along its way at least, and a
  cell of rock just over or under a carved cell is a waymark on that line (a thread of light, 1
  or 2 wide, to follow where the water's haze hides the rest) or on an arrow's head along it (a
  `>` 5 wide every 8 blocks, its tip toward the door), the line being that of the form nearest
  the door among those the cell borders. In the air they read from afar; under water the haze
  leaves 8 to 10 blocks of them.
- The plan takes about 120 ms natively (the bodies about 100 of it, the waymarks under 10),
  once per site.

## The layout

All heights absolute (`common/src/lib.rs`). `W` is la Fenêtre's centre column
(`window_centre`, 60 blocks from the centre column at an angle drawn from the site).

| y | What | Module |
|---|---|---|
| -252 / -256 | The Lagoon's water top / its plunge pool's bottom (`WATER_TOP`, `FLOOR_Y`) | `lagoon` |
| -256 to -391 | The drowned caves: les Yeux, the naves, the air bells, the routes down, the dry passage to the hall's door | `drowned` |
| -391 up to about -350 | La Salle du Seuil, a dome of radius `HALL_RADIUS` (44) around `W` | `threshold` |
| -392 (`SLAB_TOP`) | La Dalle's top: the hall's floor | `threshold` |
| -392 to -408 (`SLAB_BOTTOM`) | La Dalle at la Fenêtre: the hole, radius `WINDOW_RADIUS` (30), its gravity crystals | `threshold` |
| -408 to about -460 | La Dalle's underside away from the window, rolling (inverted hills and dells), the forest's ground | `inverted` |
| down to about -520 | The forest: trees hanging 20 to 90 blocks, pillars, the cavern's walls | `inverted` |
| -620 (`DIVIDE_Y`) | La Ligne de partage: over it the gravity pulls up, under it down | (engine zones) |
| -780 (`LAKE_TOP`) | The great lake's water top, 2 to 4 over its glowing bed | `inverted` |
| -816 (`DEEP_FLOOR_Y`) | The region's bottom | |

The cavern under la Dalle stays within `CAVERN_RADIUS` (300) of the centre column. The hall's
door (`hall_door`) is 47 blocks from `W` toward the centre column, its floor la Dalle's top: the
door's air is from `SLAB_TOP + 1` to `SLAB_TOP + 4`.

## The gravity

The worldgen declares zones to the engine (a new export of the mod API, done apart from the
shape): from `DIVIDE_Y` to `SLAB_TOP`, within `CAVERN_RADIUS` of the centre column, the gravity
pulls up (+y); in la Fenêtre's column (radius `WINDOW_RADIUS` round `W`, same heights) it pulls
away from `W` along x or z, whichever the body is farther from it along (`ZoneGravity::Outward`:
a body keeps its way past a diagonal while it is 0.6 as far along it as along the other, and any
way across within 2 of the axis), the way of the four pivot bays. So a jump down the middle of
the hole lands on its side (a fall of up to 30 blocks, sideways) and walks on round the bottom
edge as from the bays; under la Dalle, out of the column, the zone's up. A gravity crystal's
field wins over a zone; a liquid always flows down, and a body in a liquid falls down (the hall's
fall, entered on purpose, still carries a swimmer down to the lake). Out of every zone, the
world's gravity. A flyer in Creative turns as a walker does, round its centre where its body has
no room (it flies through blocks).

So the walk through la Fenêtre is: on the hall's floor (down) → over the rim onto the hole's
side (a crystal's horizontal pull, 90°) → round the bottom edge onto la Dalle's underside (a
crystal pulling up, 90°) → out of the crystals' fields, the zone's up keeps the player there.
Back the same way. Gravity crystals: `shared/src/world/crystals.rs` and
`docs/superpowers/specs/2026-12-04-gravity-crystals-design.md`. A crystal pulls toward the block
that holds it; its field is 9×9 cells across the pull, 4 deep away from its holder; a body keeps
its gravity while a field of that pull holds it (the sticky rule), else takes the nearest field's.
In the shape, a crystal is `Material::GravityCrystal(Pull)`, put in an air cell beside its holder
the `Pull` way.

## Rules (as `abyss-depths.md`'s five, and these)

1. Everything is carried, nothing flat over 20 blocks, no fixed spacing or angle, one hero per
   view: the forest's hero is the rising fall with the lake behind it.
2. No bedrock shows: under -64 the engine's rock is bedrock (`Cell::Keep`); every cell of air or
   water the deep carves is skinned with at least 3 of breakable rock (`Face(Gloomrock)` in the
   caves, `Face(Stone(Slate))` for la Dalle and the cavern) before bedrock.
3. The caves are swum through: no more than 40 blocks of swimming between two air (the air lasts
   15 s, `shared/src/players/air.rs`), every passage at least 3 wide and 3 high, and the way is
   told by the waymarks (lines of light and arrows pointing on to the door, D10) and the crystals'
   colours (teal on the way, amber within 12 of an air bell, violet in a dead end). An air bell is a dome over the water whose air a player can stand or tread in.
4. The water stays put: a water cell touches air only through its top (as the Lagoon's), and the
   bells' water lines are flat.
5. The forest is dark but readable: glowing moss, lanterns of light (crystals, the lantern
   fruits), and the lake's light; its greens deeper than the Green Deep's.
6. Every cell stays a pure function of the shape and `(x, y, z)`, worked out per column
   (`Column`'s `OnceCell`s) then per y, and the worldgen stays within its budgets
   (`filling_a_thousand_region_chunks_takes_under_two_seconds`, a chunk under 100 ms).

## What the engine does (not the shape)

- The zones: gravity, a tint of the light of what nothing lights per zone (the caves teal, the
  forest deep green), the chunks seen from top to bottom within the forest's zone, and a backdrop
  where nothing is loaded: the lake's glow under, la Dalle's dark over.
- The gravity crystals' facing set by the worldgen (`Cells::set_facing` of the mod API).
- The bands' titles: "The Drowned Caves", "The Inverted Forest".

## What the polish settled (in-game pictures)

The deep's stands are at the end of `data/content/abyss/mod/places.txt` (seed 42); the forest's
shots are upside down (`up -1`), as its player sees it.

- The look of each zone (`worldgen::zones`): the forest deep green, brightness 9, a pale mint
  haze from 40 blocks out, thick by 620 (`underwater.rs`, `ZONE_FOG_*`), so that the lake reads
  as a pale glow overhead and the near trees stay dark against it; the hall its own, between the
  caves' and the forest's (brightness 12), and a reach zone, so that the forest shows through
  la Fenêtre from it; the caves teal, brightness 12, still dark but for their crystals. The
  brightness is a share of a cave's darkest light, which is faint: under 5 it barely shows.
- With the physical sky the chunks fade into the atmosphere's sky, not the fog: inside a zone
  the zone's fog wins (`shaders::sky_fog`), its colour passed through the tone curve as the
  sky's fog is, and so are the backdrop's colours. The seas of the Veil are not drawn from inside
  a zone: where the chunks between are not loaded, nothing stood in front of them.
- The fall is 5 by 5 round a core of lake light 3 by 3, which shows through its water: a
  ribbon of light rising from the forest to the lake, as in the concept, where the plain water
  read as a dark stick. The lake is 2 to 4 deep over its bed of lake light, which then shows.
- The sun's reflection in the lake shows as a soft glow under it, seen from the forest; it is
  kept.

## Non-goals

The creatures (D6), the lake's own stage, coloured block light (D5), the Codex pages.
