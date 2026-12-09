---
kind: feature
area: ui
---
A solo world opens at once, with no loading screen. While a world stays selected on the Singleplayer screen, the game loads it in the background: its server reads the world, starts its mods and its generation, lets you join, and sends the terrain around you, which the game meshes and draws behind the screen; the world itself stays frozen (no time passes, no mob moves, nothing is saved) until you play it. Play then shows it in about a third of a second (the Abyss at Ultra: 2.8 s before), the screen staying over it until it is drawn. Selecting another world, opening a dialog, leaving the screen or turning the setting off drops what was loaded, without writing anything to the world. A new setting, Video → Preload in the background (on by default), turns this off; it uses some memory and processor time while you choose. The log and the performance report tell how long each world took to show after Play or Join.
