# Multiplayer

There are four ways to play with others: **Invite friends**, a **server**, a **realm** and the
**official server**. What tells them apart is the machine the world runs on ("Who is what",
below). The game's own Multiplayer guide (`assets/codex/guides/multiplayer.en.md`, in the Codex)
says the same for players in the game.

## Joining a server

The Multiplayer screen lists your servers with their status: players, latency, or why they
cannot be joined. **Add server** takes an address: a host name or an IPv4 address, with or
without a port (`play.example.com`, `10.0.0.2:8000`); the port is 8000 when it is left out.
Servers, realms included, listen on IPv4 only, and the game joins them over IPv4 only: IPv6 is
for a later version.

The Realms tab lists your realms, the worlds that the hub runs for you, see [Realms](./realms.md).

Each player sets its render distance, from 1 to 64 chunks (12 by default), in Settings > Video
or with O and P; a server sends the chunks within it, up to its own maximum, and the Video tab
says when it grants less. A world of Singleplayer grants all 64.

While a world opens or a server is joined, a card shows each step and can be cancelled with
Escape. When it fails, a card says why, with the way back to the list and, when it may help,
"Try again":

- **Cannot reach "…"**: the server did not answer within 10 seconds. Check that it is running
  and that its two UDP ports, the game port and the game port + 1, are open in its firewall and
  forwarded by its router.
- **"…" runs another version**: join with the same version of Rustcraft as the server.
- **"…" is full**: the server has no room for another player; try again later.
- **"…" refused you**: the server closed the connection before letting you in, most often
  because a player with your name is already on it. Change your name with the button under the
  version on the main menu, or start the game with another one: `rustcraft --player-name <name>`.
- **Your name is not accepted**: a player name has 1 to 32 characters and no control
  characters. Change it on the main menu, or start the game with another `--player-name`.
- **Connection to "…" lost**, **"…" stopped**: the server stopped answering, or shut down.
  Check your network, or ask whoever runs the server, then try again.
- **Cannot open "…"** (a world): the world could not be loaded, and the card gives the reason,
  often its `world.ron`; or the last world played is still closing, and this one opens in a
  moment.
- **Disconnected from "…"**: the server dismissed you, and the card gives its reason: an
  operator kicked or banned you, or the server keeps a whitelist you are not on.

## Inviting friends to a world of Singleplayer

You can invite friends to a world of Singleplayer, even when neither of you can take a
connection in, as on a phone's 4G: the game goes through a relay of the hub. Both players need
an account on the hub ([Accounts](./accounts.md)).

- **Invite friends**, in the game menu of your world, gives a code such as `K7Q-4PM`, shown
  under the button with **Copy code**. Give it to your friends. **Stop inviting** closes the
  world again, and leaving the world closes it too.
- Your friends click **Join a friend** on the Multiplayer screen and type it, with or without
  the dash, in any case. The world is not added to their server list.
- The packets of the game go through the hub's relay (UDP port 24000), which forwards them
  between you without reading them; your world stays on your computer.
- Limits: the packets are not encrypted, and the code is the key: anyone who has it joins while
  the world is open, so give it only to your friends, and close the world when they have left.
  A world takes 4 friends at once. They see at most 12 chunks around them; you keep your own
  render distance. Your friends are not operators of your world and their chat has the limits
  of any server; you keep the rights of Singleplayer.

## Who is what

Rustcraft has four ways to play with others, one service behind them, and a few words that are
easy to mix up. This part says what each one is, what the game calls it, and what the code calls
it. Running a server of your own is in [Run a server](./run-a-server.md); accounts and realms in
[Accounts](./accounts.md) and [Realms](./realms.md).

### The one question

The hub is not a place to play. It is the service behind the game. Players are always in a
**world**, and what tells the ways to play apart is the machine that world runs on:

```
 YOUR COMPUTER            SOMEONE'S MACHINE        RUSTCRAFT'S MACHINES
+--------------------+   +--------------------+   +----------------------+
| Singleplayer       |   | Server             |   | Realm                |
| Invite friends     |   |                    |   | Official server      |
+--------------------+   +--------------------+   +----------------------+
+------------------------------------------------------------------------+
| THE HUB: accounts, proof of who a player is, starting the realms and   |
| the official server, the relay of Invite friends, the web admin        |
+------------------------------------------------------------------------+
```

### The four ways to play with others

| | Where in the game | How others join | Who must be online | What it is for |
|---|---|---|---|---|
| **Invite friends** | Game menu of a world of Singleplayer | A code of 6 characters, typed in **Join a friend** | You, the whole time | An evening with a few friends, with nothing to install. Works when nobody can open a port, as on a phone's 4G. |
| **Server** | Multiplayer, **Servers** tab | An address, added with **Add server** | The machine of whoever runs it | Players who want their own server and their own rules. |
| **Realm** | Multiplayer, **Realms** tab | The owner adds you as a member; the realm then shows in your list | Nobody: the hub starts it when a member joins | A lasting world between friends. Creating one is a right that an admin of the hub gives. |
| **Official server** | A card already in the **Servers** tab | One click | Nobody: its lobby starts when a player joins | Meeting other players and playing the mini-games. |

A server that takes anyone needs no account. Inviting friends, realms and the official server
need a Rustcraft account.

- **Invite friends.** The world stays on the host's computer, which runs the same integrated
  server as Singleplayer. The packets go through a relay of the hub, so neither side has to
  take a connection in. It ends when the host stops inviting or leaves the world. Up to 4
  friends.
- **Server.** Someone runs `rustcraft-server` at home or on a rented machine. It may take
  anyone (`--auth offline`) or only Rustcraft accounts (`--auth hub`). The hub does not run it.
- **Realm.** A private world that the hub runs in a container, for its owner, operators and
  members. It stops by itself after 10 minutes with nobody in it, and the hub runs a few at a
  time.
- **Official server.** The public server of the game: a lobby and the instances of the
  mini-games, which the hub starts and stops. A player is sent from one to another without going
  back to the menu.

### The hub

`https://hub.rustcraft.dev` by default, and replaceable by any other (`--hub`). It:

- keeps the Rustcraft accounts;
- signs the certificates that let a server know who a player is without calling the hub;
- starts and stops the realms, through its realm agent;
- runs the official server: its lobby, its game instances, the queues between them;
- relays the packets of Invite friends;
- has a web admin (`/admin/`) for all of the above.

Nobody walks around in the hub. The place where players meet is the **lobby**, and the lobby is
part of the official server.

### Words (for contributors)

The words players read on the left; the words of the code and of the technical documents on the
right. They name the same things.

| In the game | In the code and the technical docs | Notes |
|---|---|---|
| Rustcraft account | An account on the hub (`hub/src/accounts`, `client/src/account`) | The game does not say "hub" to players, except on the screen that updates it, which only its admins see. |
| Invite friends, Join a friend | `friends` in the client (`network/friends.rs`, `FriendsHosting`), `hosting` and `relay` in the hub (`/v1/hosting`, `hub/src/hosting/`) | `hosting` here is the host's session on the relay. It has nothing to do with realms. |
| Server | `server`, the `rustcraft-server` binary; `servers.ron` for the list | |
| Realm | `realm` (`/v1/realms`, `hub/src/realms/`, `hub/realm-agent`, `--realm`); `hosted` in the client (`network/hosted.rs`, `ui/menus/multi/hosted.rs`) | Older documents and the changelog say "hosted world". |
| Official server | `network` ("the official network": `hub/src/network/`, `games/`, `client/src/network/official.rs`) | "Network" is the lobby and the game instances together. |
| Lobby | `lobby`, a profile of the official network | A world of the official server. Not the hub. |
| Realm creator (web admin) | The `host` role (`rustcraft-hub admin grant <user> host`) | The right to create realms, up to a quota. Inviting friends needs no role. |

#### Rules for new text

Three words used to cause most of the confusion. When writing text that players read:

- **Do not say "hub".** In other games a hub is a lobby, so players look for a place. Say
  "Rustcraft account" for what they log in to, and name what they are waiting for (the lobby,
  their realm) rather than the service that starts it.
- **Do not say "host" or "hosted".** It meant both a world that runs on Rustcraft's machines and
  a game someone runs at home. Say "realm" for the first and "invite friends" for the second.
- **Keep "server" for something joined by its address**, and for the official server. A realm
  is not called a server, even though one runs it.
