---
kind: fix
area: official-network
protocol: true
---
The replays of the official network's mini-games look like a video of what happened, no longer like ghosts: each player is drawn as itself, opaque in its skin with its name, holding its sword, its bow, its wool or its shield, in its armour, sneaking and walking, its arm striking at each blow and each use, flashing red at each hit taken and thrown by the knock back. The blocks are drawn as they were and change as they did: the floors of Collapse crumble under the players, the walls of The Wall sweep the platform, the bridges of The Pass are built block by block, though the game cleared them since; once the replay ends, the world is as it is. Collapse and The Wall now replay their last fall before the turn about the winner, as The Cage replays its last blow; each goal of The Pass replays the same way. The ghosts of the best runs (The Maze, Trapline) stay ghosts. Mod API (0.3.0 still; the packs must be rebuilt): ghosts::play_replay, and a recording keeps the blows, the uses, the hurts and what the player holds and wears (a ghost of the first encoding still reads); the mini-game kit's Host::play_replay. Protocol 116.
