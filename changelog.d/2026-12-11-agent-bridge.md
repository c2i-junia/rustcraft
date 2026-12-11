---
kind: feature
area: game
---
In singleplayer, `/agent on` lets an AI agent on your computer, such as Claude Code, act in your world as you while you play: it sees where you stand and what you aim at, reads the blocks around, builds, runs commands and writes in the chat. Each of its builds is one edit that `/undo` takes back. It talks to the game on `127.0.0.1` with a token the game writes in `agent/session.json` of the game folder. It is off until you turn it on; `/agent off`, or leaving the world, turns it off.
