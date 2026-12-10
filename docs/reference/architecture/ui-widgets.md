# UI widgets

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

`ui/theme.rs` holds the tokens of the visual system: colours, spacing, font sizes and bevels,
read from `assets/ui/theme.ron` at start-up (a copy built into the game stands in when the file is
missing) and through a function each, `theme::accent()`. A dev build reads the file again when it
is saved (`ui/theme/watch.rs`) and rebuilds the screens shown (`RebuildScreens`).
`ui/widgets/` holds one file per widget, plus `focus.rs` (Tab navigation, the focus ring, arrow
navigation) and `scale.rs` (the UI scale that follows the window height); `widgets_plugin` adds
them all, in `app::add_client`. A widget is a headless `bevy::ui_widgets` widget, or
`EditableText` for a text field, dressed with our visuals, a `TabIndex`, an accessibility role
and a label. A text field triggers `Submit` (Enter) and `Cancel` (Escape) on its input, after
`EditableTextSystems` has applied the edits of the frame. `UIMode::Typing` means that the focus
is on an `EditableText`. `slot.rs` is an item slot: its icon at twice the size of its texture,
its count, its number in the hotbar, the durability bar of a worn tool and its selection. `tooltip.rs` is the one tooltip by the
cursor, for any hovered entity with a `Tooltip`. The inventory is one panel whose bottom row is
the hotbar, and every change to it is an `InventoryAction` predicted by the client and applied
by the server. While a chest is open, its slots take the place of the crafting row. The
gestures that last longer than a press are in `ui/hud/inventory/gestures.rs`: the drag of the
held stack over cells, sent on its release with a preview of its counts from the shared
`drag_plan`, the double clicks, and the inventory tweaks of Mouse Tweaks, Shift+drag and the
wheel, all in the `CellGestures` resource. The item
browser (`ui/hud/item_browser/`) shows beside the open inventory, in `HudBottom` with it, every
item of the game: `catalog.rs` orders and searches them, `layout.rs` gives the columns that fit
the window (8 to 4, the panel sliding left to leave them room, else a drawer of up to 6 over the
right edge). In Creative, items come out of it: `creative.rs` decides what a gesture on the
catalog does, and `catalog_actions` sends it as an `InventoryAction`, as the inventory's clicks
are sent; the observers of the panel (Enter in the search, `+ Fill grid`) leave their request in
`BrowserRequests` for it, since an observer runs outside the frame's input. It is also the recipe
book: `view.rs` shows the
recipes or the uses of an item instead of the catalog, as cards built when the view changes, from
the read-only recipe API of `shared::world::crafting` (`recipes`, `recipes_for`, `uses_of`,
`missing`, which counts the inventory and the crafting grid), with a history in
`ItemBrowserState`; `recipes.rs` holds its texts. `bookmarks.rs` keeps the items the player bookmarked with A, for the world being played: read from `item_browser.ron` in the game folder when a world is entered (keyed by `SessionOrigin`: a world by its name, a server by its address as typed), written at each change, and shown as a row of slots above the catalog that are catalog slots too (`CatalogSlot` with `BookmarkSlot`), so that every gesture of the catalog works on them. R, U and A act on the same slot, `KeyedSlot`: the focused one while its ring shows, else the hovered one. Tab walks the panel and the browser together. `dialog.rs` is a modal over the screen: its focused action (Cancel, in a
confirmation) takes the focus, Escape closes it, the focus comes back where it was, and it
closes in `PostUpdate`. `hints.rs` is the key-hint bar at the bottom of a menu and its key caps,
whose arrows are drawn in Fira Mono. `tabs.rs` and `segmented.rs` are rows of options on a
`RadioGroup`; `slider.rs` moves by 5 % steps with the arrows, and leaves the wheel to the page it
is on (`scroll.rs` turns the wheel and the trackpad into whole steps, for what does step).
`list.rs` is a scroll list with its scrollbar, shown only while the items overflow, and its
selectable cards: a card is selected by taking the focus, the list is one tab stop (the selected
card), and ↑ ↓ Home End move between the cards. A notch of the wheel moves a list by its own
`WheelStep` rather than Bevy's 100 px: one card in the world and server lists, one row in the
controls, three lines in the chat; a trackpad's pixels pass through unchanged. `dialog.rs` also
builds form dialogs, with text fields above the buttons: Enter in a field or the primary action
triggers `DialogSubmit`, and the caller confirms the submission by closing the dialog with
`close_dialog`; Escape in a field closes the dialog. Once its fields hold their first values,
and after each change, a form dialog triggers `FormChanged` with their values and which ones
were touched; the screen checks them and hands the messages and whether the form can be
submitted to `apply_form_check`. A field built with `reserve_error` (`text_field.rs`) keeps the
room of its one-line error message, so that a message appearing moves nothing. The Singleplayer
screen (`ui/menus/solo/`) rebuilds its world list from the disk after every change, with
`list_worlds`. The Multiplayer screen
(`ui/menus/multi/`) rebuilds its server list from `servers.ron` after every change, and asks the
statuses and resolves the host names on threads (`InFlight`), so a frame never waits for the
network. A dialog and a key capture take Escape through `FocusedInput<KeyboardInput>` and finish
in `PostUpdate`; the handlers that read `ButtonInput<KeyCode>` in `Update` (the Escape of the
main menu, of the world and server lists, of the settings and of the pause menu, and the New
world opener, Ctrl+N) skip while a modal is open (`modal_open`: a dialog, or the quitting card),
a text field has the focus, a key is being captured or, for the pause menu, the settings are
open. The Skin screen (`ui/menus/skins.rs`) lists the skins of the game
(`shared::players::skin::BUILT_IN_SKINS`, drawn by `tools/assetgen/generate_skins.py`) and the PNGs of
the `skins/` folder of the game folder, where a file dropped on the window is copied
(`FileDragAndDrop`); a 64x32 skin is widened to 64x64 by mirroring its right arm and leg
(`player/skin.rs`). Its preview is the player's model (`spawn_player_model`) on a layer of its own
(`PREVIEW_LAYER`), drawn by a `Camera3d` into an image the screen shows; the main menu shows it too, beside its
column of buttons, between the player's name and the Skin button (`spawn_home_preview`). The choice is saved in
`skin.ron`; `ChosenSkin` holds it with the `PlayerSkin` sent in `AuthRegisterRequest`: a name, or
the 16 KiB of RGBA of an imported skin. The server keeps the validated skin on the `Player` (not
saved) and every `PlayerSpawnEvent` carries it, so a client builds the model of each player from
the asset of a skin of the game or from an image of the pixels. What a player holds is the item
of its selected hotbar slot (`Inventory::in_hand`), which the server puts in each
`PlayerUpdateEvent` so that the others see it: `player/hand.rs` draws it in the right hand of
every model, under the arm, with the meshes of the dropped items (a block as a small cube, any
other item as its thick picture), and, for the local player in first person, in a view model
hung from its camera: its right arm, cut from its skin, and the item in the lower right, which
bobs with the walk, swings with the strike of the arm, pushes forward when a block is placed or
an item used up and goes down and up again when the item changes. Its materials are unlit copies
dimmed with the ambient light, and its frame stretches with the field of view, so that a zoom
does not enlarge it. The connecting card reads Escape the same way: no dialog or field exists there. The
settings are one screen (`ui/menus/settings/`): a `MenuState` in the menus, an overlay above the
game from the pause menu. `progress.rs` is a progress bar: a sunken track whose `OK` fill
follows the value its screen sets on `ProgressBar`, told as a percentage to accessibility. The
connecting card (`ui/menus/connecting.rs`) and the error card (`ui/menus/connect_error.rs`)
share a width and the centre of the window, so that the one takes the place of the other; the
error card is a dialog spawned with `spawn_dialog_with_hints`, whose hints replace the dialog's
own (no `Tab Move` when the card has a single action). `button.rs` builds every button, and
`set_label` changes the text of one together with its accessible label. `toast.rs` shows short
messages at the top-right of the window (`show_toast`, an `Info` or an `Error`), which go by
themselves after 3 s, take no click and no focus, and outlive the screen that showed them.

The Account dialog (`ui/menus/account.rs`) is opened by the name button of the main menu, or the
name dialog when `--player-name` was given. Logged out, one form dialog has the Log in and Create
account tabs (`spawn_tabs`) over three fields, the confirmation being hidden on the first tab
(its `TabIndex` goes to -1); "Forgot password?" and "Play offline as..." close it with a `Follow`
screen, which opens on the next frame in `NextDialog`, once the focus is back. A call to the hub
(`account/hub.rs`) runs on a thread (`InFlight`) and `poll_call` takes its answer: the account
becomes `Account::LoggedIn`, is saved to `account.ron`, and the `Renewal` is asked for a
certificate at once (`ask_now`); the refusals of the hub go under their field (`FieldError`) or in
a toast. Making or recovering an account shows the recovery code in a dialog that Escape shows
again: only its button ends it. `EditableText` has no password masking in Bevy 0.19, so a password
field keeps its text transparent and a sibling `Text` draws one bullet per character over it.
Opening the dialog of a logged-in account asks the hub for `GET /v1/me`; a 401 logs the account
out. The end-to-end tests (`e2e/account.rs`) run it against the stand-in hub of
`account/test_hub.rs`, whose URL they give `Options::hub`.

The Multiplayer screen has two tabs, Servers and Hosted worlds, each a `MenuState` of its own
(`Multi`, `Hosted`) whose tab bar opens the other. The Hosted worlds tab
(`ui/menus/multi/hosted.rs`) asks the hub `GET /v1/me` then `GET /v1/realms` on a thread
(`HubCalls`, on the screen's root, which drops its calls and their answers with it) when it
opens, on Refresh (F5), when the account changes and after each change it made, and builds its
cards and its detail pane again from each answer; one listing at a time, the newest: a new one
forgets the one still waiting, and Refresh waits for it. Logged out, it offers the Account
dialog (`NextDialog`); a session the hub refuses (401) logs the account out through
`end_revoked_session`, as at start, and the dialogs of the tab (`HostedDialog`) close when the
account changes, without their action (`dismiss_dialog`, as Escape). The buttons follow what the player is to the world (`standing`): Join for
everyone but while the world stops, Members for the owner and the operators (read-only for
them), Stop and Delete for the owner, after a confirmation; Create a world shows when the
account has the `host` role and room in its `realm_quota`. The form and the Members dialog wait
for their call (`busy`), and say under their field why the hub refused. Its dialogs are in `hosted_dialogs.rs`: the form of a new world sends the
names of `GameMode`, `Difficulty` and `WorldPreset` (kebab-case, no single biome) as the
server's flags take them, which a test checks against the hub's allowlist
(`hub/agent-protocol/src/allowlist.rs`). Joining a hosted world (`network/hosted.rs`) opens a
session whose `SessionOrigin::Server` has its `realm`, and an empty `ip` and an unspecified
`address` until they are known: `HostedStart` asks the hub to start the world (`POST
/v1/realms/{id}/start`, which only says where a running world is; up to 200 s, above the 3
minutes the hub gives its agent), then asks its status port (`StatusProbe`) every 500 ms for 60 s
at most from the hub's answer, on a thread that stops asking once a cancel dropped
`HostedStart`, while the connecting card shows Starting the world...
(`ConnectStep::StartingHostedWorld`, the first row as for the closing of the last world). The
launch of a local server and the connection stand down meanwhile; `wait_for_hosted_world` then
hands the address over to `init_server_connection`, or ends the session with
`ConnectError::HostedWorldFailed` and the hub's message on the error card, whose Try again starts
the world again and whose way back is the Hosted worlds tab (`list_of`); a refused session ends
it with `ConnectError::HubSessionEnded`, which logs the account out and has no Try again. `TestHub::routes`
answers by method and path, for the end-to-end tests of the tab (`e2e/hosted.rs`).

The pause menu (`ui/menus/pause.rs`) is a modal, spawned when Escape opens it in the game and
despawned when it closes, so that it always opens on Back to game and Tab stays inside it. Its
title is "Game menu", not "Paused": the server keeps ticking beneath it. A world has Back to
game, Settings, Save now and Save and quit to title; a server has Back to game, Settings and
Disconnect, as a server is not the player's to save. The hotbar, its item name and the reticle
are hidden beneath it and beneath the settings it opens over the game. Save now sends the save
request and waits for the embedded server's `SaveCounter` to move, then says "World saved" in
a toast, or "Could not save the world" after a failure or 10 s; an autosave that fails says so
too, once. While the game is left, every button is disabled and the leaving one reads
"Saving...".

The top-right corner of the game is one column (`ui/hud/corner.rs`): the minimap, then the FPS
counter, so that they never overlap; the toasts keep below it (`ToastsBelow`). The minimap
(`ui/hud/minimap/`) is drawn on the CPU from `ClientWorldMap`, with no message of its own:
`MinimapSurface` keeps the top visible block of each column (glass and plants are seen through,
water keeps its depth over its floor), one tile of 16 × 16 per column of chunks. A column is
scanned again when one of its chunks arrives or goes (`ChunkLoadEvent`, written by
`network/world.rs`), at most `COLUMNS_PER_FRAME` columns a frame and the nearest to the player
first; a `BlockChanged` scans its own cell only. `compose` turns the surface into the 128 × 128
pixels of an `Image`, a block per pixel (or 2, or 4, zoomed out), north up, in the colours of the
top textures of the blocks (`MinimapColors`), the relief shaded from the north; it is drawn again
only when the player steps onto another column, the zoom changes or the surface does. The arrow
of the player, turned by the camera, the dots of the other players and of the mobs and the
coordinates are UI nodes over it. Like the hotbar, it hides under the pause menu and the
settings; the Interface tab shows or hides it (`InterfaceSettings::minimap`).

`ViewSettings` (`camera/settings.rs`, saved in `view.ron`) holds the mouse sensitivity, set on the
Controls tab, the field of view and the fullscreen, set on the Video tab. `fov_system`
(`player/stance.rs`) eases the camera to that field of view, which the sprint and the zoom
scale.

The Journal (`ui/menus/journal.rs`) is one screen over the game whose tabs are the progress
(`ui/menus/progress.rs`), the Codex (`ui/hud/codex`), the world map and the rules of the world
(`ui/menus/rules.rs`): each draws its content under the parent the Journal gives it. Its key
(`GameAction::OpenCodex`, F1) opens it on the tab seen last (`JournalState`) and closes it, and
the pause menu, the links of the item browser and anything else open it on a tab with the
command `OpenJournal`.

`M` opens the Journal on the world map (`ui/hud/minimap/world_map.rs`): the
same surface, all of it, drawn by `compose_world` tile by tile into one image at a block a pixel,
again at most every 250 ms while the surface changes. The UI scales that image (1 to 8 px a
block) and moves it, so that dragging, the wheel (around the cursor) and `=` / `-` never draw it
again; the arrow and the dots are its children, placed in percent of it. It follows the player
until dragged, and Space centres it again. It joins `Overlays`, so the HUD hides under it, and
closes on `M` or Escape.

The waypoints and the paper maps (`ui/hud/minimap/cartography.rs`) come from the server
(`Cartography`, filled by `network/world.rs`). The waypoints are marks over the minimap (home and
the last death held at its edge) and on the world map with their names: home (the bedroll, or the
spawn of the world), the last death, the villages, dungeons and lair found, and the markers named
by the player. A click on the world map that ends no drag (`WorldMap::dragged`) opens the editor of
a marker, a name and one of `MARKER_COLORS`, sent as `PlaceMarker`; a right click on a marker sends
`RemoveMarker`. Each paper map received is drawn into an image of 128 × 128 (`paper_pixels`: the
minimap's colours on paper), shown at the bottom right while it is in the selected slot, with the
arrow of the player, and on the front of the frames of maps as an unlit quad. The compass
(`player/compass.rs`, `HomeNeedle`) points home as the depths compass points to the lair.

The chat (`ui/hud/chat.rs`) is a log of the last 100 messages with their times, over the field
to write in, at the bottom-left above the hotbar; closed, the recent lines stay over the game
for 7 s, then fade. The pixel font lacks many accented letters (é, è...): a message with a
character the pixel font lacks is drawn whole in Fira Mono, never with a missing letter in the
middle, and so is the text being written (`font_for`, `match_the_field_font`).

A command being typed is completed (`ui/hud/chat_completion.rs`): a panel over the field shows
the usage of the command with the argument being typed, or what the server would answer to a
wrong line, and lists the values the word may become; the field shows the rest of the chosen
one, or the arguments left, in grey after the caret. Tab takes it, Up and Down choose another
while the panel lists some (else they recall the sent messages), and Escape hides the panel
before it closes the chat. The panel is spawned once and only written to: a node spawned in
`PostUpdate` is laid out a frame late, and the panel would flicker at each letter.
