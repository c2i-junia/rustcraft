---
kind: feature
area: admin
---
The web admin's Realms page shows the capacity of the machine for realms (slots running of the most allowed, the memory if every slot ran from what the running ones take, the worlds' files and the archives on the disk), the list of realms with filters by state (All, Running, Failed, Stopped, Archived), their players, members, disk and last game, and the realm chosen: who is in it now and since when, when it saves and stops by itself, its members and their roles, its last 7 days (time played, starts, crashes), its world, files, creation and game version, with Start, Logs, Save and stop and Archive. A realm's server now tells the hub who is connected (PUT /v1/realms/\<id>/players), so the players of a realm appear by name in the admin; the hub keeps each start of a realm for 90 days (hub migration 0026).
