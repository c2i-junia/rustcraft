---
kind: fix
area: network
---
Joining a server more than 15 seconds after leaving another one no longer fails with "Cannot reach" (at once on the official server after a minute in the menus) until Try again: the time spent in the menus was counted on the new connection, which then gave up before sending anything.
