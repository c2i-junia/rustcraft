# Multiplayer

There are four ways to play with others. What tells them apart is the machine the world runs on:

| Way to play | Where the world runs | How others join |
|---|---|---|
| **Invite friends** | Your computer | A code |
| **Server** | The machine of whoever runs it | An address |
| **Realm** | Rustcraft's machines, for you and your members | The owner adds you |
| **Official server** | Rustcraft's machines, for everyone | One click |

All but the first are reached from **Multiplayer** on the main menu, which has two tabs: *Servers* and *Realms*. Servers that take anyone need no account; the three others need a Rustcraft account.

## Your name and skin

The game asks for your name on the first launch. The button with your name on the main menu changes it. A name has 1 to 32 characters. Other players see it, and every world keeps your inventory and position under it: a new name starts afresh.

The **Skin** button of the main menu chooses one of the 12 skins that come with the game. To wear your own, drop a 64x64 PNG on the window while the Skin screen is open. The other players see your skin, an imported one included.

## Joining a server

1. Open **Multiplayer**, then the *Servers* tab.
2. Press **Add server** (Ctrl+N), give it a name and its address: a host name or an IPv4 address, with or without a port, such as play.example.com or 10.0.0.2:8000. Without a port, 8000 is used.
3. Select the server and press **Join** (Enter).

Each server shows its status: *Online* with its players (such as 3 / 20) and its latency, *Offline*, *Unknown host*, *Bad address* or *Incompatible* (another version of the game). A server that shows Offline may still be joinable: it may only be hiding its status port. Use the Up and Down arrows to pick a server, Del to remove it, F5 to refresh the list and Esc to go back.

Servers are reached over IPv4 only.

### When joining fails

| Message | What to do |
|---|---|
| Cannot reach "…" | The server did not answer within 10 seconds. Check that it is running and that both its UDP ports are open. |
| "…" runs another version | Join with the same version of Rustcraft as the server. |
| "…" is full | The server has no room for another player. Try again later. |
| "…" refused you | Most often, a player with your name is already on the server. Change your name and try again. |
| Your name is not accepted | A name has 1 to 32 characters and no control characters. |
| Connection to "…" lost, "…" stopped | The server stopped answering, or shut down. |
| Disconnected from "…" | The server dismissed you, and says why: you were kicked or banned, or you are not on its whitelist. |

## Accounts

You do not need an account to play alone or on a server that takes anyone. A Rustcraft account reserves your name on the servers that ask for accounts, and is needed to invite friends, for realms and for the official server. Open it from the name button of the main menu:

- **Create account**: a username of 3 to 20 characters and a password of at least 10. The game then shows a **recovery code, once**. Write it down: it is the only way back into the account if you forget the password.
- **Log in**: a session lasts 90 days after its last use.
- **Recover account**: your username, the recovery code and a new password.
- **Play offline as...** changes the name you play under without an account.

On a server that takes anyone, you are a different player logged in and logged out, each with its own inventory and position.

## Inviting friends

A world of Singleplayer takes up to 4 friends, even when neither of you can open a port, as on a phone's 4G.

- **Invite friends**, in the game menu of your world, gives a code such as K7Q-4PM. **Copy code** copies it. **Stop inviting**, or leaving the world, ends it.
- Your friends press **Join a friend** on the Multiplayer screen and type the code.
- The world stays on your computer: it is there only while you play. Anyone who has the code can join, so give it to friends only.

## Realms

A realm is a world that Rustcraft keeps running for you and your members: it is there even when you are away. The *Realms* tab, once you are logged in, lists the realms you own or are a member of. You need neither a server nor an open port.

- **Join** starts a stopped realm, waits up to a minute for it, and joins. Any member can start a realm.
- Only the owner, the operators and the members can join. The owner adds players by username (**Members**), makes them operators or members again, and removes them.
- **Create a realm** (name, optional seed, game mode, difficulty, world type) is only for accounts that were given the right to; ask whoever runs Rustcraft's servers.
- **Stop** saves and stops the realm. **Delete** takes it off your list; its files are kept for 30 days.
- A realm nobody plays for 10 minutes saves and stops by itself. Rustcraft runs 3 realms at a time: when they are all taken, try again later.

## The official server

The **Official server**, at the top of the *Servers* tab, is the public server of mini-games: log in to your Rustcraft account first. You arrive in **Le Brasier**, a green island over the clouds; the jump pads take you to the islet of each game and back, its name floating high over it. Each islet holds the portal of its game, and its host shows the game's card with a right click. Walk through a portal, or type */play <game>*.

**With a friend.** Type */party invite <name>*; your friend types */party accept*. Whoever invited leads: when the leader takes a portal, the whole group goes to the same game. In the waiting room, */start* from everyone skips the countdown, and **Play again** on the results keeps you together.

**Game Night.** The leader right-clicks the host of the stage by the spawn, or types */night*: five games for the group, a vote for the next one after each, then a finale between the first two. The winner wears a crown for a week.

**Your profile.** Press **J**, or type */profile*: your level, your shards, the daily challenges, the duo challenge of the week, the trophies and your records.

**AI players.** When few people are online, players controlled by AI may fill the games and liven up Le Brasier. They earn no reward and appear in no ranking; your own rewards do not change.

| Game | At two |
|---|---|
| Replica | Copy five models on your own pad; the best total wins. |
| The Wall | Dodge the walls side by side; two rounds won take the game. |
| Collapse | Stay up on floors of snow that crumble under your feet, three rounds. |
| The Maze | Race the month's course against each other's ghost. |
| The Pass | Bridge the void and drop into the other's goal; first to 5. |
| The Cage | Knock the other off, or hold the centre; best of 7 rounds. |
| The Descent | Go down into the Abyss together and climb back with the loot. |
| Bed Wars | Guard your bed, buy at your shopkeeper, bridge over and break theirs; a duel base against base. |
| Skyblock | Grow your island from an L of grass over the void: the generator's cobblestone, challenges and the sky's orders; the highest level wins. |

## Running your own server

The release archive for Windows and Linux holds the game and the dedicated server side by side: bin/rustcraft-server (bin\rustcraft-server.exe on Windows). Keep the data folder next to bin. Start it from a terminal:

**rustcraft-server --world survival --op YourName**

The --op option makes you the first operator. Then open **two UDP ports** in the firewall and forward them on the router: the game port (8000 by default) and the next one (8001), which answers the server list. Players join at your address and game port.

Stop the server with Ctrl+C: it saves the world and the players, then exits. The world is also saved every 60 seconds and when a player leaves.

### Server options

rustcraft-server --help lists them all. The seed, world type, game mode and difficulty only apply when the world is created: an existing world keeps its own.

| Option | Default | What it does |
|---|---|---|
| --port <port> | 8000 | The UDP port of the game. The server list asks for the status on port + 1. |
| --world <name> | default | The world to load from saves/<name>, created if it does not exist. |
| --seed <number> | random | The seed of a new world. |
| --world-type <type> | default | For a new world: default, large-biomes, archipelago or single-biome. |
| --biome <key> | | The biome of a single-biome world, such as plains. |
| --game-mode <mode> | survival | The game mode of the players of a new world: survival or creative. |
| --difficulty <level> | normal | For a new world: peaceful, easy, normal or hard. |
| --max-players <count> | 64 | The most players at once, from 1 to 64. |
| --max-render-distance <chunks> | 64 | The largest render distance a player may ask for. High values cost the server memory. |
| --op <name> | | Makes this player an operator before the server starts. May be repeated. |
| --auth <mode> | offline | offline takes anyone under the name they give; hub takes only players logged in to a Rustcraft account. |
| --public-address <host[:port]> | | The address players type to join. Needed with --auth hub. |
| --game-folder-path <path> | see below | Where the server keeps its saves and lists. |

The game folder holds the saves and the lists. By default it is ~/.local/share/rustcraft on Linux, %APPDATA%\rustcraft on Windows and ~/Library/Application Support/rustcraft on macOS. Each world is a folder under saves/.

### With Docker

Each release comes with an image of the server. The world goes to the volume:

**docker run -d --name rustcraft --read-only -v rustcraft-data:/data -p 8000:8000/udp -p 8001:8001/udp ghcr.io/rustcraft-dev/rustcraft/rustcraft-server**

Arguments after the image name replace the default --world world --port 8000, for example --world survival --seed 42 --max-players 8 --op Alice. The logs go to docker logs, and docker stop saves the world before exiting.

## Operators and permissions

On a dedicated server, every command but /list is for operators, the commands of mods included. Anyone else is answered "You must be an operator to use /…". In singleplayer you are always an operator. The commands are on the [[guide:commands|commands page]].

- /op <player> and /deop <player> make a player an operator, or no longer one.
- /kick <player> [reason] disconnects a player, who sees the reason. /ban <player> [reason] also refuses them until /pardon <player>.
- /whitelist on lets only the players on the whitelist, and the operators, join. /whitelist add, remove and list manage it; /whitelist off lets anyone in again.

Names are compared without their case. A name with spaces goes between quotes: /kick "Bad Guy". The server keeps the lists in its game folder as ops.ron, banned.ron and whitelist.ron. You can also make an operator by writing ["name"] in ops.ron while the server is stopped.

On a server started with --auth hub, the lists hold accounts rather than names: an operator stays one after changing their name. On a **realm** the owner manages members and operators from the Realms tab; there, /op, /deop, /ban, /pardon and /whitelist only answer so. /kick still works.

## What players share

- **The time and the weather** are the same for everyone. /time and /weather change them for the whole server.
- **The difficulty** belongs to the world.
- **The game mode** belongs to each player: /gamemode changes only your own. New players start in the world's game mode.
- **Sleeping**: a night is skipped only once every living player online (spectators of a mini-game aside) sleeps in a [[Bedroll]] at the same time; the chat counts the sleepers, and any of them can get up before the morning by jumping or sneaking. Each player has their own respawn point.
- **Inventory, position, experience and achievements** are each player's own, kept by the world under their name (or their account on a server that asks for accounts).
- **Fighting other players**: arrows, crossbow bolts and thrown axes hurt other players; melee blows only reach creatures.
- **Chat**: press T, type, and press Enter. Every player online reads it; the answer to a command goes only to whoever typed it.

Each player picks a render distance, from 1 to 64 chunks, in Settings > Video or with O and P. A server may grant less, up to its --max-render-distance, and the Video tab says so.
