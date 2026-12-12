# Commands

Commands are typed in the chat: press **T**, or **/** to open the chat with the slash already typed. As you type, the chat suggests command names, arguments and item names: take a suggestion with **Tab**, move between them with **Up** and **Down**. A line it already knows to be wrong shows what the server would answer.

## Who can use them

- **In singleplayer** you can run every command.
- **On a server**, only */list* and */report* are open to everyone. Every other command, those added by mods included, is for **operators**; others get "You must be an operator to use /…". See [[guide:multiplayer|multiplayer]] to become one.
- The answer to a command goes only to whoever typed it.

## All commands

- */time set <dawn|day|noon|dusk|night|midnight|hours>*: jumps forward to the next time the clock shows it; */time add <hours>* lets hours go by.
- */give <item> <count> [player]*: gives items to you, or to the player named.
- */gamemode <survival|creative|adventure|spectator>*: changes your own game mode.
- */spectator*: switches you to spectator, or back to the mode you had.
- */gamerule <rule> [true|false]*: turns a rule of the world on or off, or tells it.
- */weather <clear|rain|thunder> [seconds]*: sets the weather.
- */difficulty <peaceful|easy|normal|hard>*: sets the difficulty of the world.
- */locate <place>*: finds the nearest biome, village, dungeon, shipwreck or cave biome.
- */tp <x> <y> <z>*: takes you to these coordinates; */tp <player>* takes you to a player.
- */giant <titan|wyrm|behemoth> [size]*: brings a giant in front of you; */giant kill* fells the nearest. See [[guide:giants|the giants]].
- */fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [fill] [shape] [cells]*: fills the box between two corners with a block, or *air*; */undo* and */redo* take back your last edit and do it again. See [[guide:architect|the Architect mode]].
- */setblock*, */replace*, */copy*, */cut*, */paste*, */stack*, */blueprint*: change the blocks without your hands (see Building, below).
- */summon <mob> [count] [x] [y] [z] [baby|tame|still]*: brings creatures; */kill <all|hostiles|animals|items|mob|id> [radius] [tame]* takes them away (see Creatures, below).
- */effect*, */heal*, */clear*, */enchant*, */spawnpoint*: act on you, or on a player (see Players, below).
- */explode*, */lightning*, */sound*, */title*: for a show (see below).
- */find <block> [radius]*: tells the nearest block of a kind, up to 128 blocks away; */seed* tells the seed of the world.
- */agent <on|off>*: in singleplayer, lets a program on your computer, an AI agent such as Claude Code, act in your world as you while you play: see where you are, read the blocks, build, run commands, write in the chat. Each of its builds is an edit that */undo* takes back. Off until you turn it on; */agent off*, or leaving the world, turns it off.
- */claude <message>*: in singleplayer, talks to Claude from the chat, if Claude Code is installed and signed in on your computer. Claude hands the work to agents, which act in your world as you (builds, commands, items, and what your hands do: your inventory, your armour, clicks), up to four at once; it stays free to talk, and tells you when each is done. It sees the land, draws pictures of it from any side, builds whole shapes and fills the chests from where it is: it never moves you, unless you ask it to (*/claude teleport me to the village*). Each build is an edit that */undo* takes back. A badge at the top right says what each one does: click it, press F12 or type */claude* alone to see all the threads, follow their work, write to them or stop them.
- */list*: names the players online. Open to everyone.
- */report <player> <reason>*: reports a player to the moderators of the official server. Open to everyone.
- */op <player>*, */deop <player>*: makes a player an operator, or no longer one.
- */kick <player> [reason]*: disconnects a player.
- */ban <player> [reason]*, */pardon <player>*: bans a player, or lifts the ban.
- */whitelist <on|off|list>*, */whitelist <add|remove> <player>*: manages the whitelist.

Words in *<angle brackets>* are required; *[reason]* may be left out. *a|b* means one of the words.

## /give

- */give oak_log 64*
- */give iron_ingot 10*
- */give diamond_sword 1*

The count is required, and must be a whole number above 0. The items go to you, the player who typed the command, or to the player you name after it: */give oak_log 64 Alice*. What does not fit in your inventory falls at your feet, up to another 36 stacks; anything beyond that is lost, and the answer says how many.

### Item names

An item's name is its English name in lower case, with underscores for spaces: [[OakLog]] is *oak_log*, [[IronIngot]] is *iron_ingot*. Case does not matter, and *OakLog* works too. The chat suggests names as you type them.

A few items have a command name that differs from the name you see:

{{table commands.renamed | Item | Command name}}

Every item is on the [[page:items|items page]].

## /time

*/time set day* (or *noon*) jumps to the next noon, */time set night* (or *midnight*) to the next midnight, *dawn* and *dusk* to 6 and 18 hours; a number is an hour of the day: */time set 7.5*. */time add 3* lets three hours go by. The clock never goes back, and on a server the time changes for everyone. See [[guide:weather|day, night and weather]].

## /weather

*/weather clear*, */weather rain* or */weather thunder* starts that weather for the length it would last on its own, or for the seconds you say (*/weather rain 600*), then the cycle goes on as usual. It applies to the whole world.

## /gamemode

*/gamemode creative*, */gamemode survival* or */gamemode adventure* changes your own game mode only. Case does not matter. Leaving creative while flying lands you. */spectator* switches you to spectator, where you fly through blocks unseen and touch nothing; typed again, it gives back the mode you had. See [[guide:game-modes|game modes]].

## /gamerule

*/gamerule hunger false* turns a rule of the world off, *true* on again; */gamerule hunger* tells it. Every rule but *keep_inventory* is on in a new world, unless its Rules panel set them otherwise, and the world keeps them when it is saved.

- *hunger*: food goes down. Off, it stays full.
- *natural_regen*: health comes back on its own. Off, only potions heal.
- *fall_damage*: falls hurt.
- *mob_spawning*: creatures come by themselves. Off, only spawn eggs bring them.
- *item_drops*: what is broken or killed drops its items, and the dead drop theirs. Off, nothing drops, and the dead keep their inventory.
- *keep_inventory*: off by default. On, the dead keep their inventory and their experience; what is broken or killed still drops: */gamerule keep_inventory true*.
- *daylight_cycle*: the day goes by. Off, the time of day stands still.
- *weather*: the weather changes on its own. Off, it stays as it is.
- *pvp*: players may hurt each other.
- *combat*: how players fight with their weapons, *crossed* (crossing blades, the default) or *classic*: */gamerule combat classic*. Classic keeps the old rules: hurried blows, jump crits, a moment untouchable after each hit, and an axe that knocks a shield down.

One rule per family of moves, which the games of the official network set for theirs (no mantle on a parkour course, nothing that saves a player knocked off an arena):

- *sliding*: the slide, the long jump out of it and the roll. Off, Slide / roll does nothing, and a hard landing hurts at once.
- *mantling*: a ledge one or two blocks high is climbed. Off, it stops you.
- *wall_kicking*: Jump in the air against a wall kicks off it.
- *gliding*: the wings open. Off, they do not, and a glide folds them.
- *flapping*: the wings' powers: the flaps, the dash of the [[StormWings]], the hover of the [[VeilWings]], and the wingbeats of a ridden wyvern. Off, the wings only glide, and a wyvern glides down.
- *grappling*: the hook of a chain grapple or a light tether catches. Off, it is not thrown, and a chain out is let go.
- *ziplining*: the players hang from the ziplines. Off, a cable is not caught, and a rider lets go.
- *bouncing*: the bounce mushrooms throw you back up. Off, their caps only take the fall.
- *blinking*: the ether runes (the ether step, the rising column and the ether bridge). Off, no rune is cast; a column or a bridge already cast runs its course.
- *climbing*: the [[IceAxe|ice axes]] bite into walls. Off, they do not, and a climber lets go.
- *air_jumping*: the [[GustAnklet|Gust Anklet]] jumps once more in the air. Off, a press of Jump in the air does not.
- *rocketing*: the [[RocketBoots|Rocket Boots]] thrust while Jump is held in the air. Off, they push nothing.
- *slow_falling*: the [[DownCape|Down Cape]] holds a fall while Jump is held. Off, it holds nothing.
- *charged_jumping*: the [[SpringSoles|Spring Soles]] charge a jump while Sneak is held on the ground, and raise a bounce. Off, the jump is a plain one.
- *slamming*: the [[AnvilHeels|Anvil Heels]] slam down on a press of Sneak in the air. Off, they do not.
- *gusting*: the [[GustBellows|Gust Bellows]] blow on a press of the accessory key. Off, they blow nothing.
- *dashing*: the [[DashBracer|Dash Bracer]] dashes on a press of the accessory key. Off, it does not.
- *jetpacking*: the [[Jetpack|jetpack]] thrusts and brakes where you weigh little. Off, it pushes nothing.
- *magnetising*: the [[MagneticBoots|magnetic boots]] hold you to what you drift against. Off, they catch nothing and let go.

## /difficulty

*/difficulty peaceful*, *easy*, *normal* or *hard* sets the difficulty of the world. Peaceful removes every hostile creature on the next tick. How difficulty changes the damage of hostiles is on the [[guide:combat|combat page]].

## /locate

*/locate* finds the nearest place of a kind to you and answers with its coordinates and distance, for example "The nearest village is at 412 -880, 976 blocks away". A search may take a moment; the answer comes when it is done.

| Command | Finds | The coordinates of |
|---|---|---|
| */locate biome <biome>* | A biome, within 4096 blocks | A column of it (X and Z) |
| */locate village* | A village, within 4096 blocks | Its centre (X and Z) |
| */locate ruin* | A ruin, within 2048 blocks | Its door (X, Y and Z) |
| */locate crypt* | A crypt, within 2048 blocks | Its door (X, Y and Z) |
| */locate sanctuary* | A sanctuary, within 2048 blocks | Its door (X, Y and Z) |
| */locate shipwreck* | A shipwreck, within 2048 blocks | Its chest (X, Y and Z) |
| */locate lush_caves* | Lush caves, within 2048 blocks | A spot in them (X, Y and Z) |
| */locate crystal_caves* | Crystal caves, within 2048 blocks | A spot in them (X, Y and Z) |
| */locate basalt_galleries* | Basalt galleries, within 2048 blocks | A spot in them (X, Y and Z) |

- Lush caves, crystal caves and basalt galleries exist only in deep worlds.
- A world created without villages or dungeons answers that it has none.
- See [[guide:structures|structures]] for what villages and dungeons hold.

### Biome keys

*/locate biome* takes the key of a biome, such as */locate biome jungle*. A biome added by a mod is written with its namespace, such as *mymod:name*; the base game's can also be written *rustcraft:jungle*.

{{table commands.biomes | Biome | Key}}

## /tp

*/tp 412 70 -880* takes you there, your feet at height 70: a whole X or Z is the middle of its block. A coordinate written *~* is where you are, and *~10* or *~-10* so many blocks from it: */tp ~ ~50 ~* lifts you 50 blocks. Pick a height above the ground, or you land inside it; the coordinates */locate* answers are a good start.

*/tp Alice* takes you where Alice stands, on a wall too if she walks on one; a name with spaces goes between quotes: */tp "Bad Guy"*.

## Building

These commands change the blocks as the [[guide:architect|Architect mode]] does, without its tools: each is one edit, which */undo* takes back. Coordinates may be written *~*, as for */tp*.

- */fill 0 64 0 10 70 10 stone hollow*: after the block, in this order and each if you want it, the cells filled (*solid*, *hollow*, *walls*, *outline*), the shape (*cuboid*, *cylinder*, *sphere*) and the cells that may change (*all*, *empty* for those that hold nothing, *blocks* for those that hold something).
- */setblock ~ ~ ~5 oak_door@south*: lays one block; a door or a bed comes whole.
- */replace 0 64 0 10 70 10 stone glass*: changes every block of a kind for another in a box; *air* works on both sides.
- */copy 0 64 0 10 70 10*, then */paste 40 64 0 90 skip_air*: copies a box, then lays it with its lowest corner there, turned by 90, 180 or 270 degrees, its empty cells left out if you say *skip_air*. */cut* copies, then empties.
- */stack 0 64 0 10 70 10 east 3*: repeats a box three times to the *north*, *south*, *east*, *west*, *up* or *down*.
- */blueprint save hut 0 64 0 10 70 10* keeps a box in your game folder, */blueprint load hut* copies it, ready to */paste* in any world, and */blueprint list* names them.

A block is named as in */give*, with its facing after an *@* if it has one: *oak_stairs@north*. Several separated by commas make a mix: *stone,stone,cobblestone* is two thirds stone.

## Creatures

- */summon sheep*: a sheep where you aim, or just ahead. */summon wolf 3 ~ ~ ~10 tame*: three tame wolves ten blocks south. *baby* makes it young, and *still* keeps it where it stands. Up to 64 at once; the bosses come their own way, and the giants with */giant*.
- */kill hostiles*: takes away the hostile creatures within 64 blocks, or the radius you give: */kill sheep 20*. *items* clears what lies on the ground. Bosses, mounts with a rider and tame creatures stay, and the answer says how many were spared and why. To take away your own tame creatures too, name their kind and add *tame*: */kill wolf 8 tame*. Those of other players always stay. The id of a creature, which Claude can read, takes away that one alone.

## Players

- */effect swiftness 60 2*: the effect, its seconds, its level, and a player if it is not for you: */effect swiftness 60 2 Alice*. */effect clear* ends them all.
- */heal*: gives back all the health and food.
- */clear dirt*: takes an item away from you, */clear all* everything but the accessories you wear.
- */enchant sharpness 3*: enchants the item in your hand, at its highest level if you say none.
- */spawnpoint*: you come back here when you die, until you sleep in a bed; */spawnpoint 0 64 0* for another place.

## For a show

- */explode ~ ~ ~20 6*: a blast of this power there, 4 for that of a TNT, 12 at most. */undo* does not mend it.
- */lightning ~10 ~*: strikes the highest block of a column.
- */sound mob/sheep/cry1*: plays a sound for the players around you, with a volume from 0 to 4 if you like.
- */title The gates open | at midnight*: shows a title on every screen, and after the *|* a line under it.

## /list

*/list* answers with the players online, in alphabetical order: "2 players online: Alex, Steve". Anyone can run it.

## /report

On the official server, */report Alex insults in the chat* sends a report about Alex, who must be online, to its moderators; the reason is required, up to 200 characters. Anyone can run it, a few times an hour. Elsewhere it answers that it is only available on the official server. On every server, the chat takes 5 messages in 10 seconds from a player at most.

## Operator commands

These manage who may play on a dedicated server.

- */op Alex*, */deop Alex*: make Alex an operator, or no longer one.
- */kick Alex too loud*: disconnects Alex, who sees "You were kicked from the server: too loud".
- */ban Alex griefing*: disconnects Alex and refuses them from then on, with the reason. */pardon Alex* lifts the ban.
- */whitelist on* and */whitelist off*: when on, only the players on the whitelist and the operators can join. */whitelist add Alex*, */whitelist remove Alex* and */whitelist list* manage it.

Names are compared without their case. Except for */kick*, the player need not be online. A name that holds spaces goes between quotes: */ban "Bad Guy"*. On a realm, members are managed from the Realms tab instead, and only */kick* works.
