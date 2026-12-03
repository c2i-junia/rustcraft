# Multiplayer: who is what

Rustcraft has four ways to play with others, one service behind them, and a few words that are
easy to mix up. This page says what each one is, what the game calls it, and what the code calls
it. How to use each of them is in the [README](../README.md#multiplayer) and in the game's
Multiplayer guide (`data/codex/guides/multiplayer.en.md`).

## The one question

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

## The four ways to play with others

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

## The hub

`https://hub.rustcraft.dev` by default, and replaceable by any other (`--hub`). It:

- keeps the Rustcraft accounts;
- signs the certificates that let a server know who a player is without calling the hub;
- starts and stops the realms, through its realm agent;
- runs the official server: its lobby, its game instances, the queues between them;
- relays the packets of Invite friends;
- has a web admin (`/admin/`) for all of the above.

Nobody walks around in the hub. The place where players meet is the **lobby**, and the lobby is
part of the official server.

## Words

The words players read on the left; the words of the code and of the technical documents on the
right. They name the same things.

| In the game | In the code and the technical docs | Notes |
|---|---|---|
| Rustcraft account | An account on the hub (`hub/src/accounts`, `client/src/account`) | The game does not say "hub" to players, except on the screen that updates it, which only its admins see. |
| Invite friends, Join a friend | `friends` in the client (`network/friends.rs`, `FriendsHosting`), `hosting` and `relay` in the hub (`/v1/hosting`, `hub/src/hosting/`) | `hosting` here is the host's session on the relay. It has nothing to do with realms. |
| Server | `server`, the `rustcraft-server` binary; `servers.ron` for the list | |
| Realm | `realm` (`/v1/realms`, `hub/src/realms/`, `hub/realm-agent`, `--realm`); `hosted` in the client (`network/hosted.rs`, `ui/menus/multi/hosted.rs`) | Older documents and the changelog say "hosted world". |
| Official server | `network` ("the official network": `hub/src/network/`, `data/network/`, `client/src/network/official.rs`) | "Network" is the lobby and the game instances together. |
| Lobby | `lobby`, a profile of the official network | A world of the official server. Not the hub. |
| Realm creator (web admin) | The `host` role (`rustcraft-hub admin grant <user> host`) | The right to create realms, up to a quota. Inviting friends needs no role. |

## Rules for new text

Three words used to cause most of the confusion. When writing text that players read:

- **Do not say "hub".** In other games a hub is a lobby, so players look for a place. Say
  "Rustcraft account" for what they log in to, and name what they are waiting for (the lobby,
  their realm) rather than the service that starts it.
- **Do not say "host" or "hosted".** It meant both a world that runs on Rustcraft's machines and
  a game someone runs at home. Say "realm" for the first and "invite friends" for the second.
- **Keep "server" for something joined by its address**, and for the official server. A realm
  is not called a server, even though one runs it.
