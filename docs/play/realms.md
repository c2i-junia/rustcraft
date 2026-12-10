# Realms

A realm is a world that the hub runs for you, so that you need neither a server of your own nor
an open port. Realms are on the Realms tab of the Multiplayer screen, when you are logged in:

- The list shows the realms you own and those you are a member of, with their state (stopped,
  starting, running) and your role. **Join** starts a stopped realm, waits for it, up to a minute,
  and joins it. Any member can start a realm.
- A realm has an **owner**, **operators** and **members**. Only they can join; the owner adds
  players by their username (**Members**), makes them operators or members again and removes
  them. Operators have the commands of an operator, as on any server. The owner changes the
  members from the game, not with `/op`, `/ban` or `/whitelist`.
- **Create a realm** (a name, an optional seed, a game mode, a difficulty and a world type) is for
  accounts that have been given the **host** role ("Realm creator" in the web admin), up to their quota of realms; ask whoever runs the
  hub. **Stop** has the realm save and stop, and **Delete** archives it: it leaves your list, and
  the hub keeps its files for 30 days before it removes them.
- A realm that nobody plays for 10 minutes stops by itself, after saving, and the hub runs a
  few at a time (3 on the official one): if they are all taken, starting another says so; try again
  later.

Whoever runs a hub installs it by the guide in [`hub/README.md`](../../hub/README.md).
