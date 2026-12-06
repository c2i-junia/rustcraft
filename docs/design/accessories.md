# Movement accessories

Design of the movement rework on `feat/accessories`. Proposal artifact (French, with a playable
equipment panel): https://claude.ai/artifact/TUMJdX5JDebERCwZ5jf9QS. The owner approved it as
proposed on 2026-12-06 ("c'est bien, fais ça"), so every recommendation of the artifact is a
decision below.

## Why

The mobility overhaul ([`mobility.md`](mobility.md)) added fourteen moves. Four of them (roll,
slide with long jump, mantle, wall-kick) are given to every player without a word, the wings sit in
the chest slot, and the grapple, the ice axes and the runes are tools held in hand. A player cannot
tell what its body can do, and nothing marks a step forward.

Rule of the rework: **every move beyond the base body comes from one accessory that the player
wears**, in Terraria-like accessory slots that open with progression. The accessory's tooltip says
which move it gives and which key triggers it.

## What stays as it is

- **The base body**, for everyone: walk, sprint, sneak, jump, swim, ladders, creative flight, and
  momentum (`Élan`: the kept horizontal velocity, coyote time, jump buffer). Momentum is physics,
  not a move: without it the bounce mushrooms, the ziplines and the wings' exit speed no longer
  chain.
- **The world**: thermals, wind rivers, bounce mushrooms, ziplines, gravity crystals, the rising
  column once cast, and the tamed wyvern (a mount) keep working for everyone, with or without
  accessories.
- Potions and effects (swiftness, slowness…) and armour enchantments stay as they are.
- `WorldRules` and `ForbiddenMoves` stay: they remain the server's lock (`/gamerule`, mods,
  kits). A move is allowed when an accessory **grants** it **and** no rule **forbids** it.

## Slots

Six new inventory slots, appended after `OFFHAND_SLOT` in the numbering of the inventory actions
(so no existing slot number moves):

| Slot | Count | Takes | Input |
|---|---|---|---|
| Back | 1 | the three wings | jump while falling, as today |
| Active | 1 | chain grapple, light tether, the three ether runes | **new key `V`** (`GameAction::UseAccessory`, rebindable) |
| Passive | 4, of which 2 open at the start | knee pads, grip gloves, slide greaves, crampon soles, ice axes | the existing keys |

- A slot takes only an accessory of its kind; an accessory can be worn once (no two of the same
  item in the passive slots).
- Passive slots open with **harness buckles** (below): 2 open at the start, 3 after the iron
  buckle, 4 after the ember buckle. Closed slots show a padlock and take nothing. Creative players
  have all four open.
- Accessory slots are **kept at death** (armour still drops). They are saved and sent with the
  inventory, as the armour and the off hand.
- Accessories **do not wear**. The wings lose their wear and their anvil repair; the grapple, the
  tether, the runes and the ice axes no longer lose a point per use. Old durability on saved items
  is ignored.
- An accessory **works only from its slot**. A grapple, a rune or an ice axe held in hand does
  nothing; using it in hand puts it in its slot if that slot is free (as armour today).
- The others see the worn accessories on the player model (small boxes: knee pads, gloves,
  greaves, soles, ice axes at the belt), as they see the wings.

## Accessories

| Accessory (fr) | Item | Slot | Grants | Obtained |
|---|---|---|---|---|
| Knee pads (Genouillères) | new | passive | roll | leather + wool, crafting table |
| Grip gloves (Gants d'agrippe) | new | passive | mantle | leather + string |
| Slide greaves (Jambières de glisse) | new | passive | slide and long jump | iron ingots + leather |
| Crampon soles (Semelles à crampons) | new | passive | wall-kick | iron ingots + leather |
| Ice axes (Piolets) | `ice_axe` (one item = the pair) | passive | wall climbing (`ice_axes.rs`) | existing recipe |
| Ember Wings | `elytra` | back | glide, 3 flaps, ember dive | Ember Mother, as today |
| Storm Wings | `storm_wings` | back | glide, storm dash | lightning on the Ember Wings, as today |
| Veil Wings | `veil_wings` | back | slow glide, hover | the Old One, as today |
| Chain grapple | `chain_grapple` | active | grapple, 18 blocks | existing recipe |
| Light tether | `light_tether` | active | grapple, 28 blocks | existing recipe |
| Ether step / rising column / ether bridge runes | existing runes | active | blink / column / bridge | existing recipes |

Recipes for the new items are starting points: early ones need no iron, so the first move comes in
the first hour. Ids are appended (`ItemId` order is saved), names in `data/lang/{en,fr}.ron`.

Moves now gated:

- roll: knee pads; slide and long jump: slide greaves (both still under `ForbiddenMoves::sliding`);
- mantle: grip gloves (`mantling`); wall-kick: crampon soles (`wall_kicking`);
- wall climbing: ice axes in a passive slot instead of both hands (`climbing`): press into the wall
  as today;
- glide and the species' moves: wings in the back slot instead of the chest slot (`gliding`,
  `flapping`); `Inventory::glides_on` reads the back slot;
- grapple and tether: the active slot and `V` instead of the use button with the tool in hand:
  press throws, hold stays hooked, release lets go (`grappling`);
- runes: the active slot and a press of `V` (`blinking`).

The wall-kick, the climb and the wings keep their order in `move_in_frame`; what changes is only
whether each is granted. The ice-axe climb's kick off the wall stays part of the climb (it is not
the crampon soles' wall-kick).

## Harness buckles

Single-use items, used with the use button, that open one passive slot for good (per player,
saved, sent in the `MovementState` or the inventory state the client needs):

- **Iron buckle** (Boucle de fer): iron ingots + leather. Opens the 3rd slot.
- **Ember buckle** (Boucle de braise): a Mother's Ember + leather (the Ember Mother leaves 10 to
  12, enough for a group). Opens the 4th slot.

Each kind opens its own slot once, in any order (the count is the number of distinct buckles
used); a buckle of a kind already used is refused and not consumed.

## Feedback

- Inventory screen: an accessory column beside the armour (back, active with a `V` badge, four
  passives with padlocks). The tooltip of an accessory names its move and its input.
- Equipping an accessory shows a toast "New move: Roll — sneak just before a hard landing".
- HUD: the worn active accessory beside the hotbar with its key and its cooldown (runes).
- The Codex gets an Accessories page, and each move's page names its accessory; the wiki follows.

## Le Brasier and mods

A kit gives a **fixed accessory loadout** for the game and **locks** the accessory slots (no taking
out or putting in) until the player leaves; what the player wore is given back afterwards. The
`WorldRules` of each kit stay as the lock behind it.

| Kit | Loadout |
|---|---|
| The Cage, The Pass, Bed Wars | knee pads, slide greaves |
| The Maze | none |
| The Wall, Collapse | knee pads, slide greaves |
| Trapline | knee pads, slide greaves, grip gloves, crampon soles |
| The Descent, Replica, the lobby | the player's own, unlocked |

The lobby's École and La Haute Voie lend the chain grapple in the active slot instead of the hand,
taken back as they take it back today. The wasm mod API gains: read a player's accessories, set an
accessory slot, lock/unlock the accessory slots. Mods may declare accessories in data that grant
engine moves (`accessory` in the content registry).

## Constraints (all lots)

- Everything that moves the player stays in the shared simulation, deterministic, predicted by the
  client and checked by the server (see `mobility.md`).
- Saves of existing worlds load: wings found in the chest slot move to the back slot; nothing else
  is given (existing players lose roll, slide, mantle and wall-kick until they craft them).
- Every lot: targeted tests in `shared`, the client's UI, `CHANGELOG.txt`, `data/lang/{en,fr}.ron`,
  the Codex/wiki pages it changes, and `just check` green at the end.
- `PROTOCOL_ID` is bumped once for the whole branch, on top of main's value at merge time; the save
  format version once if a lot changes it.

## Lots

1. **A1 Slots and UI.** The six slots, their saving, sending and dropping rules (kept at death),
   the slot kind of an item (`accessory` in the content registry: slot kind and granted moves), the
   accessory column in the inventory with padlocks, the open passive count (2, 4 in Creative), the
   `V` key binding. Accessories are inert.
2. **A2 The body.** Gate roll, slide/long jump, mantle and wall-kick on the granted moves; the four
   new items, recipes, textures, model boxes; tests of each move with and without its accessory.
3. **A3 Wings on the back.** `glides_on` reads the back slot, save migration from the chest slot,
   no wear and no repair for the wings.
4. **A4 Active slot and ice axes.** Grapple, tether and runes from the active slot on `V`
   (`NetworkAction` for press/hold), no wear; ice axes from a passive slot; HUD active icon with
   cooldown.
5. **A5 Buckles and feedback.** The two buckles, the per-player count, the "new move" toast,
   Codex and wiki pages, tooltips naming moves.
6. **A6 Le Brasier and mods.** Kit loadouts and locked slots, the lobby's lent grapple, the mod
   API and data-declared accessories.
