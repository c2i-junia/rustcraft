# Run a server

A dedicated server is `bin/rustcraft-server` of a release, or the Docker image below. Players
join it by its address ([Multiplayer](./multiplayer.md#joining-a-server)). A realm is a server
that the hub runs for you, with nothing to install: see [Realms](./realms.md).

## Ports

A dedicated server (`rustcraft-server --port 8000`) listens for the game on UDP port `port`
(8000 by default), and answers the status requests of the server list on UDP port `port + 1`.
Open both in a firewall or a router: a server whose status port cannot be reached, or an older
server that has none, shows as "Offline" in the list, and can still be joined.

Servers listen on IPv4 only: IPv6 is for a later version.

## Starting and stopping

```sh
bin/rustcraft-server --world survival --op Alice
```

The first operator is given with `--op` ("Operators, bans and the whitelist", below). Stopping a
dedicated server with Ctrl-C or SIGTERM (what `docker stop` sends) saves the world and the
connected players, then exits. A second signal while it saves exits at once, with status 130.

Each player asks for its render distance; the server sends the chunks within it, up to
`--max-render-distance` chunks (64 by default). A distance of `d` is (2d + 1)² columns of up to
17 chunks per player, so a high maximum costs the server memory and generation time.

## Running a server with Docker

The image `ghcr.io/rustcraft-dev/rustcraft/rustcraft-server` (built from `deploy/docker/Dockerfile`; `:latest`,
`:0.27` for the last release of a version and `:v0.27` for one release, `:nightly` for the [nightly](./install.md#the-nightly), `:dev-<commit>` for the commits of `main` that change the server) runs the dedicated server as the user
`rustcraft` (uid 10001). Everything it writes goes to the volume `/data`, so the container can
run with a read-only root filesystem:

```sh
docker run -d --name rustcraft --read-only \
    -v rustcraft-data:/data -p 8000:8000/udp -p 8001:8001/udp \
    ghcr.io/rustcraft-dev/rustcraft/rustcraft-server
```

Publish the game port and the status port next to it, both in UDP. The arguments after the image
name replace the default `--world world --port 8000` and are those of the server ("Options", below), e.g.
`--world survival --seed 42 --max-players 8 --op Alice`. A bind mount must be writable by uid
10001. The logs go to stdout (`docker logs`), and `docker stop` saves the world and exits with
status 0.

## Options

`rustcraft-server [OPTIONS]`. The server keeps its worlds and its lists in its game folder, the
same as the game's by default ([Saves](./saves.md#the-game-folder)).

| **Option** | **Default** | **Description** |
|------------|-------------|-----------------|
| `-p`, `--port <port>` | `8000` | The UDP port of the game. The server also answers the status requests of the server list on `port + 1` (see "Ports", above). |
| `-w`, `--world <name>` | `default` | The world to load from `saves/<name>` in the game folder, created when it does not exist yet. |
| `-g`, `--game-folder-path <path>` | see above | The game folder to use instead of the default one. |
| `--max-render-distance <chunks>` | `64` | The largest render distance a player may ask for, in chunks. |
| `--max-players <count>` | `64` | The most players connected at once, from 1 to 64. The server list shows it. |
| `--seed <number>` | random | The seed of the world, when it is created. |
| `--world-type <type>` | `default` | The type of the world, when it is created: `default`, `large-biomes`, `archipelago` or `single-biome`. |
| `--biome <key>` | | The biome of a `single-biome` world, such as `plains`. |
| `--game-mode <mode>` | `survival` | The game mode of the players, when the world is created: `survival` or `creative`. |
| `--difficulty <level>` | `normal` | The difficulty, when the world is created: `peaceful`, `easy`, `normal` or `hard`. |
| `--op <name>` | | Makes this player an operator, in `ops.ron` of the game folder, before the server starts: how a server gets its first operator. May be given several times. |
| `--auth <mode>` | `offline` | Who may join: `offline` takes anyone under the name they give; `hub` takes only the players logged in to an account of the hub, under its name. |
| `--hub <url>` | `https://hub.rustcraft.dev` | The hub whose accounts join with `--auth hub`: an `https://` URL, or `http://` to this computer only. |
| `--public-address <host[:port]>` | | An address players join this server at, as they type it (port 8000 when left out). Needed with `--auth hub`, may be given several times: a player's proof is made for the address they dialed, and one made for another is refused. |
| `--realm <uuid>` | | Runs the realm of this id of the hub, with `--auth hub`; its token is read from the environment variable `RUSTCRAFT_REALM_TOKEN`, never from an option. Not with `--op`. |

The options about the seed, type, game mode and difficulty apply only to a world that is created: a world that already exists keeps its own, and the server logs a warning.

With `--auth hub`, a player proves its account with the certificate the hub gave its game and a signature of the server's challenge, so the server calls the hub only at start, for its keys, and every hour, for the revoked certificates. The keys are kept in `hub_keys.ron` of the game folder for a start while the hub cannot be reached; a server that has neither does not start. A server in hub mode has its own key in `server_key.ron`, made at its first start. A hosted world (`--realm`) reads its members from the hub (`GET /v1/realms/<id>/config`, with `Authorization: Realm <token>`) when it starts, which it refuses to do without, and every minute: the whitelist is on and holds exactly the members, and the operators are its operator members and its owner. It reads and writes no `ops.ron`, `banned.ron` nor `whitelist.ron`, and `/op`, `/deop`, `/ban`, `/pardon` and `/whitelist` only answer that the members are managed from the Hosted worlds tab of the game. A member removed is dismissed with "You were removed from this world."; a failed read keeps the last members, and a hub that refuses the token or does not know the world (deleted, token renewed) stops the server after saving. Whatever the mode, a client that has not joined 5 seconds after connecting is let go.

## Accounts on a server

A proof is accepted for every address of `--public-address`. A loopback, private or link-local
address (`localhost`, `127.0.0.1`, `192.168.1.10`, `[fd00::1]`) is also that of servers on other
networks: listed beside a public one, it lets a server at the same address elsewhere, run by
anyone, pass this one the proofs of the players who join it, and so join here under their
accounts. List such an address only for a server reached on its own network; the server logs a
warning when local and public addresses are mixed.

## Operators, bans and the whitelist

On a dedicated server, the commands are its operators': `/gamemode`, `/give`, `/time`,
`/weather`, `/difficulty`, `/locate`, `/tp`, the commands of the mods and those below. Any other
player is answered "You must be an operator to use /…"; `/list`, the players online, is
everyone's. In Singleplayer you are always an operator.

| **Command** | **What it does** |
|-------------|------------------|
| `/op <player>`, `/deop <player>` | Makes a player an operator, or no longer one. |
| `/kick <player> [reason]` | Disconnects a player, who sees the reason. |
| `/ban <player> [reason]`, `/pardon <player>` | Bans a player, disconnected if online and refused when joining with the reason, until pardoned. |
| `/whitelist on\|off\|list`, `/whitelist add\|remove <player>` | When the whitelist is on, only the players on it, and the operators, may join. |

Names are compared without their case, and one that holds spaces is typed between quotes
(`/kick "Bad Guy"`). The lists are kept in the game folder of the server,
next to `saves/`: `ops.ron`, `banned.ron` and `whitelist.ron`, read when it starts and written
at each change; a server whose list cannot be read does not start. The first operator is made
with `rustcraft-server --op <name>`, or by writing `ops.ron` (`["name"]`) while the server is
stopped.

On a server started with `--auth hub` a player is its account, not its name: the lists hold
entries `(id: "<account uuid>", name: "<name>")`, an operator stays one when it changes its name,
and a player's file is `players/<account uuid>.ron` (one named after its id by an earlier version
is moved there). `/op`, `/ban`, `/whitelist add` and the like find the account of the name among
the players online, or ask the hub for it (`GET /v1/profiles?name=`) and answer when the hub has;
`--op <name>` asks it before the server starts, which fails when the hub does not know the name.
A plain name in a list matches the account of that name when it first joins, and is rewritten
with its account then. `/deop`, `/pardon` and `/whitelist remove` take first an entry of the name
as the list holds it, the name the account had when it was last seen on the server, which the hub
may have given to another account since; they ask the hub only when no entry has that name.

<br>

## Running a hub

The hub, which keeps the accounts and runs the realms and the official server, is a program of its
own: [`hub/README.md`](../../hub/README.md) says how to install one.
