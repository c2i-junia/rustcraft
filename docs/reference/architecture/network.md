# Network

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

The game goes through netcode (renet) on one UDP port, the game port (`shared::DEFAULT_PORT`,
8000, by default). The server list asks a server for its status before anyone joins it, on a
second UDP port, the game port + 1 (`shared::status::status_port`), where a thread of the
dedicated server answers (`server/src/network/status.rs`); the integrated server of solo opens
none. The status is not on the game socket because `NetcodeServerTransport` reads that socket
itself and drops whatever is not netcode: a second reader would race it for packets.

A request and a reply are both `STATUS_PACKET_LEN` = 32 bytes (`crates/protocol/src/status.rs`,
re-exported as `shared::status`): the magic `RCST`, `STATUS_FORMAT`, the kind and a nonce, and
in a reply the server's `PROTOCOL_ID`, its players, its maximum and, in the two bytes that were
padding, the hash of the changes of its protocol folded to a tag
(`ProtocolVersion::status_tag`; zero from a server older than the tag). A reply is never larger than
its request, so the port cannot amplify a spoofed request, and the server drops anything but a
well-formed request of exactly 32 bytes. The client (`client/src/network/status.rs`) asks from a
connected socket, sends a new nonce every 500 ms, takes only a reply that carries one of them,
measures the latency from the send of that nonce, and says "Offline" after 2 s, or at once when
the port is refused. The exchange is versioned by its own `STATUS_FORMAT`, not by `PROTOCOL_ID`,
which it leaves unchanged: a reply whose protocol or tag differs from the client's makes the
server "Incompatible", and the client never joins it. Netcode itself is given `PROTOCOL_HASH`
as its protocol id, so a client of other changes is refused by the handshake whatever the
status said. Format 1 never changes; a new layout gets a new
format, and servers keep answering the older ones.

A session (`client/src/network/session.rs`) goes from the Singleplayer or Multiplayer screen to
the game and back. `SessionOrigin` says where it was started from: a world, or a server with
its address as typed, which may be a hosted world of the hub (`realm`). `SessionEnd` says why it ended, and the menus read it when they open: no
error is a cancel, which lands on the list the session came from with its card selected; an
error opens the error card (`ui/menus/connect_error.rs`), with the way back to that list and,
when trying again may succeed, Try again. Every writer of an end goes through `end_session`,
which does nothing while the game state already changes in the frame: the first end of a
session wins, whatever the order of the systems.

A server sends a player to another server with `ServerToClientMessage::Transfer { address,
connect_token }` (`host:port`), on the authentication channel: `/transfer <player> <host:port>`
(an operator's) or any system pushes into `PendingTransfers` (`server/src/network/transfer.rs`),
sent at the end of the tick; the server does not disconnect the player itself. On a server of
the official network a transfer needs the connect token the hub issued with the place it gave
(see the authenticated transport below), and `/transfer`, which has none, is refused. The client
(`client/src/network/transfer.rs`) follows it only in a session of the official network,
opened by `open_network_session` (`SessionOrigin::Server::network`: the host the hub announced,
the lobby, and how the current server was reached, `Hop`), and only to a port of that host
(Decision 3); anywhere else it logs and ignores it. Following leaves the game for the menus,
which open no screen while a `PendingTransfer` waits and open the new session at once: its
start waits for the status port as a hosted world's (`HostedStart::waiting`, `TransferTimeout`),
the card says Changing servers, and the join signs the usual proof for the new address, over a
connection opened with the transfer's token when it has one. A session that fails after a
transfer goes back to its lobby once (`retry_the_lobby`, before the menus read the end), and a
failure there shows the error card; with an account the hub is asked for a lobby again
(`official::lobby_start`), since the lobby's token was used.

**The authenticated transport of the official network** (`rustcraft_protocol::netcode`). A
lobby or a game runs netcode with `ServerAuthentication::Secure`: the `netcode` of its realm's
config holds a private key, new at each start of the realm (the hub derives it from the hash of
the realm token of that start, `hub/src/network/netcode.rs`, and stores nothing), and the
addresses (`ip:port`) the hub's tokens name, which the server answers at beside its socket's
(`init::secure_transport`). The hub issues a connect token (60 s, for the player id of one
account and that server's addresses) with the lobby of `GET /v1/network` and with the places of
`POST /v1/network/queue` and `/lobby` (`RealmAddress::connect_token`, URL-safe base64); the
client connects with it (`setup::open_connection_with`, `TargetServer::connect_token`, used by
one connection), and a server of the network hands the token of a place to its player in the
`Transfer`. A client without a token, or with a token of another key, never completes the
handshake; one with the token of another account connects as that account's id, which its proof
does not match (`WRONG_ID`). The proof of identity stays: the token says the hub sent this
account here, the proof that the player holds the account. The packets after the handshake are
encrypted and authenticated with the keys of the token. A hub that cannot resolve
`--realm-host` as it starts (`Hosting::ips`) gives no key and no token, and its servers run with
the unauthenticated transport, which it warns about. Every other server (hosted worlds,
dedicated, solo) is unchanged.

**The relay of friends' worlds** (`rustcraft_protocol::relay`, `hub/src/hosting/`). A world of
solo opened to friends keeps its integrated server on 127.0.0.1; two players who can take no
connection in (both on a phone's 4G) meet through a UDP relay that the hub runs (`--relay-port`,
24000, announced as `--relay-public`). The host asks `POST /v1/hosting` for a session: a code
(`XXX-XXX`, of an alphabet without 0, O, 1, I, L) and a host token; a friend gives the code to
`POST /v1/hosting/join` for a guest token (4 guests a session). On the host, a bridge links the
relay to the local server with one local socket per guest, so the server sees each guest as an
address of its own on 127.0.0.1; on a guest, a bridge opens a socket on 127.0.0.1 which the
client's netcode connects to as to any server. The netcode packets cross unchanged, so the
protocol of the game is not involved and `PROTOCOL_ID` does not move.

A relay packet is the token (16 bytes), a kind (`Data` 0, `Hello` 1, `Close` 2), then for
`Data` one netcode packet as it is (1 to 1400 bytes, renetcode's `NETCODE_MAX_PACKET_BYTES`):
17 to 1417 bytes, anything else is dropped. A guest's packets carry its guest token both ways:
the relay forwards them to the host with it, the host's bridge sorts its guests by it, and
sends back with it what goes to that guest, whose bridge takes the header off. The host's
bridge says `Hello` with the host token every 10 s, which tells the relay where the host is;
the relay answers each `Hello` it accepts with one. A guest's address is the source of its
first packet, for good, and the host's packets go to a guest only from the host's address.
`Close` ends a guest (either side), or the session (the host's token, from the host). The relay
keeps everything in memory (`hosting::relay::Sessions`, pure and tested without a socket): a
session ends after 60 s without the host's `Hello`, a guest after 60 s of silence; each session
forwards 1 MiB/s at most (bursts of 512 KiB), the hub holds 50 at most.

The bridges are `rustcraft_protocol::relay::bridge`, in std alone (blocking sockets with a
250 ms read timeout, a thread per socket) so that they are tested without the game:
`HostBridge` (one socket to the relay, a socket on 127.0.0.1 per guest token, 4 at most,
connected to the integrated server) and `GuestBridge` (a socket on 127.0.0.1 for the client, one
to the relay, never changed). Both say `Hello` at once and every 10 s, end when the relay sends
their token's `Close`, and send it when stopped; the relay's host is resolved to IPv4. The game
(`client/src/network/friends.rs`) runs them: the pause menu of a world opens it to friends
(`FriendsHosting`: the hub's `POST /v1/hosting`, then the host bridge, both on a thread), shows
its code and closes it (the bridge's `Close`, then `DELETE /v1/hosting`), as leaving the game
does; Join with a code on the Multiplayer screen (`ui/menus/multi/friends.rs`) turns a code into
a guest token and a `GuestBridge` (`FriendBridge`, dropped back in the menus), and joins its local
address as a server, without writing it to `servers.ron`. The integrated server knows its player
by `GameServerConfig::solo_host` (`shared::SoloHost`, the hash of the player's name and a shared
flag the client sets while the world is open, as `SaveCounter` nothing goes over the network):
only that player has the rights of solo (`is_owner`: an operator, stops and saves the server, no
chat limit), others join only while the world is open (`admits`) and get at most
`FRIEND_RENDER_DISTANCE` (12) chunks (`max_render_distance_of`). A guest's `Exit` only
disconnects it.

While the connecting card shows (`GameState::PreGameLoading`), `ConnectWatch` holds the step of
the session: Starting the world (the local server loads, then accepts the player) or Connecting
(netcode, then the authentication), then Loading chunks `n / 27`, then Spawning (the textures
and the local player). The authentication is sent as soon as netcode is connected. From then
on, the client reads the server's messages and
counts the chunks within `shared::SPAWN_CHUNK_RADIUS` (1) of the local player's chunk, the
(2r + 1)³ = 27 chunks nearest to it; it enters the game once all of them are in, so a player
never spawns over the void. Every render distance reaches that radius and the server sends the
nearest chunks first, so they come before the rest. The radius is therefore part of the
protocol: a change of it bumps `PROTOCOL_ID`. Entering the game asks a mesh for every chunk held, and a
cancel forgets them. The mobs that arrive while loading are kept in `ClientMobs` and drawn
on entering the game, as the server sends a mob only when it comes within reach or changes.
The player updates and the `BlockChanged` messages that arrive while loading are dropped: the
server sends the players again on every broadcast, and a changed block is written into the map
anyway, only its sound and particles are lost.

A failure is read from what netcode and the status already say, without a protocol change
(`failure_of`). Before the authentication, a denied connection is a full server; a disconnect by
the server is a refusal (the server drops a player whose name is in use), or an invalid name
when `sanitize_username` refuses ours; anything else is no answer, after which the status of a
server is asked once, and a server of another protocol says so. After the authentication and
before the game, a dropped connection is lost while loading; in the game, a disconnect by the
server is a server that stopped (a dedicated server only disconnects a player when it shuts
down), anything else a lost connection. A name no server accepts ends the session before a local
server starts or a packet leaves. `CONNECT_TIMEOUT` (10 s) without a new step ends a session
that is Connecting or Loading chunks. It counts from the last change of step, not from the start:
a busy server may send the chunks of other players first, and each chunk that comes in is a new
step. Netcode itself gives up on a silent server only after 15 s, the timeout of renetcode's
unsecure connect token, so the 10 s are what end a silent connect. Starting the world and
Spawning have no timeout.

The local server of a world runs on a thread of the client (`LocalServerHandle`), which is the
watchdog of Starting the world: a thread that finishes says why the world could not be opened,
and, in the game, that the world stopped (with its error, if any) without waiting for netcode;
a connection that gives up while the thread still loads (a world slower than netcode's
15 s) is opened again, and the authentication sent again. A local server is told to stop
whenever its session ends: on Cancel, on an error, and when the player leaves the game. One that
cannot be told yet, because its connection is not up, is stopped from the menus, the error card
included, once it is (`finish_stopping_local_server`). Opening a world while the server of the
last one, told to stop, still saves waits for it on the connecting card ("Closing the last
world...") up to `STOP_TIMEOUT` (10 s), then says so (`WorldBusy`) rather than starting a second
server on the same save; one never told to stop says so at once.

Leaving a world never blocks a frame (`client/src/network/leave.rs`). Save and quit to title
triggers `LeaveGame`: `Exit` is sent to the local server at once, `ExitSent` records it so that
the end of the session does not send it again, and `Leaving` keeps the game running behind the
pause menu's "Saving..." until the server has saved and stopped, or for `STOP_TIMEOUT`, when the
title opens anyway and the server finishes in the background. Quitting saves a world first: the
window's close button and the main menu's Quit trigger `QuitRequested` (`ui/quit.rs`), and with
a world being played or still starting, a card says the world is being saved, the world is left
as by `LeaveGame` (a world still starting is cancelled, then told to stop once it accepts the
connection), and the app exits once its server stopped, or after `STOP_TIMEOUT`. A second close
quits at once. "Save now" knows when the world is written from a `SaveCounter`
(`shared/src/lib.rs`), counters of the saves written and failed that the embedded server bumps
and the client of the same process reads: nothing goes over the network, so the protocol is
unchanged, and a dedicated server's saves are not counted.
