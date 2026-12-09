---
kind: fix
area: bedwars
---
The shop of a mod (the merchant of Bed Wars) no longer flickers and takes mouse clicks again. The server sends your inventory every tick, and the game took each copy for a change, so the shop rebuilt its cards 20 times a second: a click, pressed on one card and released on its replacement, never landed (only the keys 1 to 9 bought). The inventory now counts as changed only when it does, and the shop rebuilds its cards only when an offer becomes affordable or no longer, its header when the resources you carry change.
