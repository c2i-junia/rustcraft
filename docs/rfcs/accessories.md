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
the first hour. Ids are appended (`ItemId` order is saved), names in `assets/lang/{en,fr}.ron`.

Moves now gated:

- roll: knee pads; slide and long jump: slide greaves (both still under `ForbiddenMoves::sliding`);
- mantle: grip gloves (`mantling`); wall-kick: crampon soles (`wall_kicking`);
- wall climbing: ice axes in a passive slot instead of both hands (`climbing`): press into the wall
  as today;
- glide and the species' moves: wings in the back slot instead of the chest slot (`gliding`,
  `flapping`); `Inventory::glides_on` reads the back slot;
- grapple and tether: the active slot and `V` instead of the use button with the tool in hand:
  press throws and the hook holds on its own, hold pulls, jump lets go (`grappling`, `grapple.md`);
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
| The Cage, Bed Wars | knee pads, slide greaves |
| The Pass | slide greaves: a fall hurts whole |
| The Maze | none |
| The Wall, Collapse | knee pads, slide greaves |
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
- Every lot: targeted tests in `shared`, the client's UI, `CHANGELOG.txt`, `assets/lang/{en,fr}.ron`,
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

## As built

- **A1–A2.** `shared::players::accessories`: `BACK_SLOT` 110, `ACTIVE_SLOT` 111, the passives 112
  to 115 (`accessory_slots`, `passive_slots`); an item's `accessory` in the content
  (`ItemProps::accessory`: slot kind and `AccessoryMove`s); kept at death
  (`Inventory::take_dropped_at_death`), saved and sent with the inventory. A move asks
  `Player::may(AccessoryMove)`: granted by a worn accessory in an open slot of its kind
  (`Inventory::grants`) and not forbidden (`ForbiddenMoves::forbids`). The column of the inventory
  is `client/src/ui/hud/inventory/accessories.rs`; the others see the passives on the model
  (`PlayerUpdateEvent::passives`).
- **A3.** The wings on the back (`Inventory::wings`); a save's wings in the chest slot move there at
  load (`wings_to_the_back`); no wear, no repair.
- **A4.** The active slot on `V` (`NetworkAction::UseAccessory`): a press throws the grapple (it holds
  on its own; held, it pulls; jump lets go, see `grapple.md`), a press casts a rune; the ice axes from a passive slot, biting a wall in the air
  with jump held; nothing wears; the HUD's slot right of the hotbar shows the active accessory and
  a rune's rest. An accessory used in the hand goes to its free slot.
- **A5.** The buckles (`Inventory::buckles`, `use_buckle`), the move tooltips, the new-move toast
  (`client/src/ui/hud/accessory_feedback.rs`) and the Codex's Accessories guide.
- **A6.** A game's loadout is an `AccessoryLoan` on the inventory (`Inventory::loan`, sent with it):
  `lock_accessories(loadout)` sets the player's own aside, wears the loadout (`loadout_slots`) and
  opens the passive slots it fills whatever the buckles; `unlock_accessories` gives the own back. The
  shared inventory simulation refuses the six slots while locked (`InventoryRefusal::Locked`: click,
  drag, shift-click, keys, drop, swap), a shift-click or a use in hand finds no slot
  (`accessory_slot_takes`, `Refusal::AccessoriesLocked`), and death keeps them as always; the
  client shows a padlock in each slot's corner and says why in its tooltip. A save holds the
  player's own (`server/src/world/save.rs`), so the loan lasts while the player is connected. The
  mod API: `players::accessories`, `set-accessory`, `lock-accessories`, `unlock-accessories`;
  `clear-inventory` never touches the accessory slots, and `count-item` / `take-item` see them.
  The kit lends `Settings::loadout` at each arrival and start (table in `docs/MINIGAMES.md`); The
  Skyway lends the body with each checkpoint's kit, the École the body on entry and each station's
  gear, the ice axes in place of the knee pads (four passive slots). A pack's items may be
  accessories (the probe pack's `probe_crampons`, `server/tests/mods_hooks.rs`).
