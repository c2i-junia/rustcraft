---
kind: feature
area: bedwars
---
The side panels of the mini-games are in your language: Bed Wars (the next event, the void rising, the teams, your kills, final kills and beds), the waiting room's and the podium's, and those of Collapse, The Maze, The Skyway, The Cage, The Pass, Replica, The Wall, The Descent and the lobby of the official server. So are the lines the mini-games write in the chat and over the hotbar (a player ready, the countdown, playing again, a finish and its medal, a checkpoint, a gate closing, a player out, a goal, the rounds of Replica, Collapse and The Wall, where the lobby sends you). Mods: a line of client.set-sidebar may be a text of the language files with its arguments (client::lang_line, the kit's sidebar::lang), which each client translates and then cuts to 40 characters; any other line still shows as it is. The kit has Ctx::tell_all_lang. A change of the game's protocol: servers and clients must be updated together.
