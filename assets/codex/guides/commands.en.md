# Commands

Commands are typed in the chat: press **T**, or **/** to open the chat with the slash already typed. As you type, the chat suggests command names, arguments and item names: take a suggestion with **Tab**, move between them with **Up** and **Down**. A line it already knows to be wrong shows what the server would answer.

## Who can use them

- **In singleplayer** you can run every command.
- **On a server**, only */list* and */report* are open to everyone. Every other command, those added by mods included, is for **operators**; others get "You must be an operator to use /…". See [[guide:multiplayer|multiplayer]] to become one.
- The answer to a command goes only to whoever typed it.

## All commands

- */time set <day|night>*: jumps forward to the next noon or midnight.
- */give <item> <count>*: gives you items.
- */gamemode <survival|creative|adventure>*: changes your own game mode.
- */gamerule <rule> [true|false]*: turns a rule of the world on or off, or tells it.
- */weather <clear|rain|thunder>*: sets the weather.
- */difficulty <peaceful|easy|normal|hard>*: sets the difficulty of the world.
- */locate <place>*: finds the nearest biome, village, dungeon, shipwreck or cave biome.
- */tp <x> <y> <z>*: takes you to these coordinates; */tp <player>* takes you to a player.
- */giant <titan|wyrm|behemoth> [size]*: brings a giant in front of you; */giant kill* fells the nearest. See [[guide:giants|the giants]].
- */fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [fill] [shape]*: fills the box between two corners with a block, or *air*; */undo* and */redo* take back your last edit and do it again. See [[guide:architect|the Architect mode]].
- */agent <on|off>*: in singleplayer, lets a program on your computer, an AI agent such as Claude Code, act in your world as you while you play: see where you are, read the blocks, build, run commands, write in the chat. Each of its builds is an edit that */undo* takes back. Off until you turn it on; */agent off*, or leaving the world, turns it off.
- */claude <message>*: in singleplayer, talks to Claude from the chat, if Claude Code is installed and signed in on your computer. Claude hands the work to agents, which act in your world as you (builds, commands, items, and what your hands do: your inventory, your armour, clicks), up to four at once; it stays free to talk, and tells you when each is done. Each build is an edit that */undo* takes back. A badge at the top right says what each one does: click it, press F12 or type */claude* alone to see all the threads, follow their work, write to them or stop them.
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

The count is required, and must be a whole number above 0. The items go to you, the player who typed the command. What does not fit in your inventory falls at your feet, up to another 36 stacks; anything beyond that is lost, and the answer says how many.

### Item names

An item's name is its English name in lower case, with underscores for spaces: [[OakLog]] is *oak_log*, [[IronIngot]] is *iron_ingot*. Case does not matter, and *OakLog* works too. The chat suggests names as you type them.

A few items have a command name that differs from the name you see:

{{table commands.renamed | Item | Command name}}

Every item is on the [[page:items|items page]].

## /time

*/time set day* jumps to the next noon, */time set night* to the next midnight. The clock never goes back, and on a server the time changes for everyone. See [[guide:weather|day, night and weather]].

## /weather

*/weather clear*, */weather rain* or */weather thunder* starts that weather for the length it would last on its own, then the cycle goes on as usual. It applies to the whole world.

## /gamemode

*/gamemode creative*, */gamemode survival* or */gamemode adventure* changes your own game mode only. Case does not matter. Leaving creative while flying lands you. See [[guide:game-modes|game modes]].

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
