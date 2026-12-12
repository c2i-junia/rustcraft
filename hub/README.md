# Rustcraft hub

The hub is the central service of Rustcraft, served at `https://hub.rustcraft.dev` and
replaceable by any other. It keeps the players' accounts, signs the short-lived certificates
that let a game server recognise a player without calling the hub, and starts hosted worlds
(**realms** in the game and in the web admin; `docs/play/multiplayer.md` says who is what). It is a separate Cargo project: its own workspace and `Cargo.lock`, excluded
from the game's workspace, but it builds with the repository's nightly toolchain and
`.cargo/config.toml`, and it uses the `crates/protocol` crate shared with the game, and
`crates/habitants`, the habitants of the official network ("Habitants" below).

So far it serves the `/.well-known/rustcraft-hub` document, `/healthz`, the accounts (sign-up,
login and logout, recovery codes, `GET /v1/me`, password change and account deletion), device
certificates, the list of revoked ones, public profiles and hosted worlds, which its realm agent
runs in Docker containers. Its admins update it from the game (`/v1/update`, "Updates from the
game" below). The game in a browser calls it from its own site and reaches the game servers
through its gateway ("The browser game").
The design, with the routes and their limits, is in
`docs/rfcs/hub.md`.

## Accounts

- Passwords and recovery codes are hashed with Argon2id (`m = 19456 KiB, t = 2, p = 1`), on
  blocking threads, at most half the cores at a time.
- A session is a bearer token (`Authorization: Bearer <token>`) of which the hub keeps the
  SHA-256 only. It lasts 90 days after its last use.
- Changing the password or using the recovery code ends every other session and revokes every
  certificate of the account. A deleted account keeps its row and, for 30 days, its name.
- The name of a habitant of the official network ("Habitants") is taken, in any case: a sign-up
  with it is refused as one with a name taken (409 `username_taken`). There is no renaming.
- Sign-ups are counted in the `signups` table by a keyed hash of the IPv4 address or IPv6 /64
  (never the address itself): 10 an hour and 30 a day per address, 60 an hour from a trusted
  range, 200 an hour on the whole hub. Failed logins are counted in memory: 5 per name and
  address and 30 per address in 15 minutes.
- The client's address is the TCP peer, or the last address of `X-Forwarded-For` when the peer
  is in `--trusted-proxies` (`HUB_TRUSTED_PROXIES`, comma-separated CIDRs, default
  `127.0.0.1/32,::1/128`: Caddy on the same machine). Do not publish the hub's port anywhere else.
- Every hour the hub forgets sign-ups older than 30 days and expired sessions; every day it
  frees the names of accounts deleted 30 days before (they become `deleted-<id>`).
- `audit_log` records sign-ups, logins and failed ones, password changes, recoveries and
  deletions.

## Certificates and administration

- `POST /v1/certificates` signs a certificate of 7 days for a device key (hex), 30 an hour per
  account (429 beyond). `GET /v1/revoked` lists the ids of revoked certificates that have not
  expired; `GET /v1/profiles?name=` gives `{id, username}` of an active account.
- A suspended account gets 403 `forbidden` with the reason, at login (once the password is right)
  and on any route; suspending, like a password change, ends its sessions and revokes its
  certificates. A game server in hub mode reads the revoked certificates every hour: it then
  refuses the account and dismisses it if it is playing. A hosted world reads its members every
  minute, of active accounts only: a suspended member leaves its whitelist. A suspended owner's
  worlds stay as they are, and their members can still start and play them; the owner, whose
  certificates are revoked, cannot join them, nor manage them, until unsuspended.
- Admin commands take the database options of `serve` and write `audit_log` rows as `admin-cli`.
  Like `serve`, they apply the migrations of their build when they connect: on an update or a
  roll back, the admin command of the new or old image migrates the database as the hub would.

```sh
rustcraft-hub admin users
rustcraft-hub admin grant <user> host [--realms N]   # 1 world by default
rustcraft-hub admin grant <user> admin
rustcraft-hub admin grant <user> moderator           # the web admin's Players page, see below
rustcraft-hub admin revoke <user> <host|admin|moderator>  # a host's quota is kept
rustcraft-hub admin suspend <user> --reason "<text>"
rustcraft-hub admin unsuspend <user>
rustcraft-hub admin reset-password <user>            # prints a 16-character password
rustcraft-hub admin realms                           # id, name, owner, state, slot, players, last played
```

## Web admin

The web admin, `https://hub.rustcraft.dev/admin/`, does what the admin commands do. Its sidebar
groups its pages in four: **Overview** → Map (`/`); **Where players are** → Official server
(`/official`), Habitants (`/habitants`), Realms (`/realms`), Friend invites (`/invites`); **People** → Players (`/players`,
each player's file at `/players/<id>`), Moderation (`/moderation`: the inbox of reports and the
mutes), Staff and rights (`/staff`); **The hub** → Machine (`/machine`), Releases (`/releases`),
Performance (`/performance`, "Performance telemetry"), Log (`/log`). A moderator sees the Map,
the Official server, the Habitants, Players and Moderation only. The addresses before this rework (`/network`, `/worlds`, `/accounts`, `/accounts/<id>`, `/audit`)
lead to the new ones. Each entry of the sidebar has the dot of its mode (gold for friend invites,
jade for the official server, amethyst for realms, blue for the hub, pink for performance) and, when the API gives it,
a badge: the players on the official server and in realms, the open reports, and on Releases the
CI of `main` failing, the hub behind `main` or an update that failed. Its foot says whether the
page is live, the build of the hub and who is signed in. The pages are listed in
`web/admin/src/lib/nav.ts`, the components they share are in `web/admin/src/lib/ui/` and the calls
of the API in `web/admin/src/lib/api/`, one module per zone. Dark only, in the Brasier palette,
square, with Pixelify Sans and Rubik served from the admin's own files. `Ctrl K` (`Cmd K`), or
the search field, opens a palette of commands: the pages, the players by name (`mute <name>`
opens their file on the mute dialog, `open <name>` their file), and what the page shown adds
(`web/admin/src/lib/palette.svelte.ts`, `useCommands`); a command that changes something asks
first, as its button does.
The Log (`GET /v1/admin/audit`, `?account=`, `?action=`, `?actor=`, `?area=`, `?before=`)
holds every action written in `audit_log`, the newest first, by pages of ids (`next_before`),
with how many rows the filters match (`matching`) and how many the session may read (`total`).
Each row has its area (`area`: `official`, `realms`, `invites`, `players`, `moderation`, `staff`,
`machine` or `performance`), from the table `audit::ACTIONS`, which lists every action the hub writes: a new
action goes there with its area, or the tests fail (`record` checks it in debug builds, and a
test reads the actions written in `src/`). `GET /v1/admin/audit/facets` gives the actions the log
holds and its actors, the latest to act first, for its filters, and a publication of the
network's configuration shows its diff (`details.diff`, a unified diff) in a row that opens. A
moderator reads the Log too, but only their own actions (`moderator:<name>`): the actor is
theirs whatever the query asks, and their facets are their own.
Log in with the username and password of an account that holds `admin` or `moderator`; give the
first admin with `rustcraft-hub admin grant <user> admin`. An admin cannot revoke their own
`admin`, suspend themselves, reset their own password or end their own sessions there: the
commands still can.

- **Moderators** (`rustcraft-hub admin grant <user> moderator`, or Grant in a player's file, by
  an admin only) read the Map (what needs attention keeps the reports and the official server),
  the official server, the Players page with the files, Moderation and the Log of their own actions, and sanction players: warn, mute,
  suspend and unsuspend, dismiss reports. They do not sanction an admin or a moderator, and nobody
  sanctions themselves (403). The rest is an admin's, and the hub refuses a moderator there with
  403 `forbidden` ("Only an admin can do this.", the `AdminSession` extractor; the routes a
  moderator may use take a `StaffSession`): the roles and quotas, passwords and sessions of
  accounts, the hosted worlds, the overview, stopping an instance; the admin's pages hide
  it. A moderator's actions are written as `moderator:<username>`.

- Its source is `web/admin/`, a SvelteKit app built to static files (`bun install && bun run
  build` writes `web/admin/build/`). The image builds it in its `admin-ui` stage and puts it in
  `/usr/share/rustcraft-hub/admin`, which compose gives as `HUB_ADMIN_DIR`. Without
  `--admin-dir`, the hub serves no `/admin`.
- The hub reads `index.html` at startup, for the hashes of its policy: restart it after replacing
  the build.
- Its API is under `/v1/admin`, on a session cookie of its own (`__Host-rustcraft-admin`, 12 hours
  idle, 24 at most), and needs the header `X-Rustcraft-Admin: 1`. Its actions are written in
  `audit_log` as `admin:<username>`.
- The Map (`/`) reads `GET /v1/admin/pulse`, `/presence`, `/metrics?range=24h` and `/today`.
  "Online now": the players online by mode, the worlds they are in, and the curve of the last 24
  hours with its peak (read again at most once a minute). Three tiles, one per mode, each a link
  to its page: Friend invites (the invitations open and their players, the rate the relay
  forwards, the first three by their host with how many friends and for how long, and the
  relay's sessions), the official server (its lobby, players, games, slots, who is in the lobby
  and in which game) and Realms (failed in warning, players, running, slots, which run). The
  band of the hub: the accounts and sessions, the relay, the build against `main`, the CI of
  `main`, the memory, the disk and the last backup. Then three columns: what needs attention, the
  gravest first, each with a button to the page that deals with it; who is where (the first 8,
  and all of them on Players); and the day (`GET /v1/admin/today`, StaffSession: the last 24
  hours, the latest first: the feed of the network, `admin_feed`, new records of the Hall, Game
  Nights over, peaks of the day, kept 30 days; the lobby waking; for an admin also the realms
  started or failed as they stand, the deployments, the invitations open now by their host and
  those over today as totals, never who joined whom). It updates on the topics `pulse`,
  `network`, `realms`, `invites`, `accounts` and `update`.
  The pulse gives the hub's commit (`RUSTCRAFT_HUB_COMMIT` at build time, which the updater and
  the CI pass to the Dockerfile), how far it is behind `main` and the CI of `main` (GitHub's
  public API without a token, kept 5 minutes, nothing shown when GitHub does not answer), the
  official server and the hosted worlds, what needs attention and the feed; and, for an admin
  only (null for a moderator), `machine` (memory, disk, last daily backup and how many are kept,
  from the probe; null without it), `accounts` (not deleted, and the sessions not expired) and
  `relay` (on or off, its address, the invitations open of its sessions, their friends, the rate).
  A moderator's Map has no Friend invites tile, no invitations in the counts nor in who is where,
  and a day of the feed and the lobby only. The alerts of the releases (the CI red on `main`, the
  hub behind `main`, an update that failed) lead to the Releases page, those of the machine (the
  disk of Docker's data over 85 %, the last daily backup older than 36 hours or none, both only
  with the probe) to the Machine page.
- The Machine page (`GET /v1/admin/machine`, admins only) shows the machine's resources, not
  its releases: a read-only band of the build it runs (from `GET /v1/admin/releases`, with a link
  to Releases, where Deploy and Roll back are); from the machine's probe ("The machine's probe"
  in "Deploy"), the processor's load, the memory, the disk; what the machine sent since midnight
  UTC (`traffic`: the sum of `metrics_minute.net_sent`, and of `relay_bytes` for the friend
  invites; null before the probe tells its network bytes); the memory by what uses it (the
  containers of the project, the worlds by name from `worlds`, the realms of the hub that are not
  archived, then the system), with an estimate if every slot were taken (`slots`: the realms and
  the official server's instances that may run; each world counted as those running now);
  the containers with a viewer of their logs (`GET
  /v1/admin/machine/logs/<container>?tail=&level=&q=`: 200 lines by default, 2000 at most, a
  level or a text); the latest rows of the Log; the CI of `main`; the backups and the sites.
  Without the probe, the page says so and shows the rest. The palette opens the logs of a
  container. `POST /v1/admin/machine/update` and `/rollback` stay, as those of Releases, for the
  pages of an older admin. The slots of the Official
  server link to the logs of their containers.
- The Players page (`/players`, `src/admin_web/players.rs`, admins and moderators). `GET
  /v1/admin/players/summary` gives its tiles: the accounts (new this week, suspended, deleted),
  who is online by mode (the presence, without the invites for a moderator), the open reports,
  and the games older than the hub's `PROTOCOL_ID` among those used in the last 30 days (a game
  too old to tell its version is counted apart, not as old); the numbers of its filters; the
  staff (admins and moderators by name, the realm creators with their realms used of their
  quotas); and the door of the last 24 hours: sign-ups, failed logins, and the addresses whose
  logins are refused now (the login limiter keeps no history, so this one is now). `GET
  /v1/admin/accounts` lists the online first, then the newest, takes `show=online|staff|muted`,
  and tells for each account the realms it owns (`realms_owned`) and whether it is muted. A
  player's file (`GET /v1/admin/accounts/<id>/file`) adds where they are now (`now`, the
  presence), their time by mode over 7 days (`time`, from `presence_spans`: never with whom),
  the realms they are a member of (`member_of`) and their access (`failed_logins_24h`,
  `certificate_expires_at`). A moderator sees no friend invite there: no time with invites, and
  no row of the log about them (`invite_*`), in the file and the account's detail.
  The account's detail (`GET /v1/admin/accounts/<id>`) tells its friends (`friends`,
  `src/admin_web/friends.rs`): how many friends, requests sent and received, and players blocked
  it has (active accounts only, as its game shows them), how many accounts blocked it
  (`blocked_by`, suspended ones included) and its settings; `lists` names those players, the 200
  first of each, for an admin only (none for a moderator, who sees no one's friends).
- The Realms page (`/realms`, `src/admin_web/realms.rs`, admins only). `GET
  /v1/admin/realms?state=` lists the hosted worlds of a state (all but the archived ones without
  one), each with its owner, state, players, `member_count` (the owner included), `disk` (its
  volume, from the probe) and last game; `counts` of each state, for the filters; and
  `capacity`: the slots used of `--max-running`, the memory if every slot ran (the mean of what
  the running worlds' containers take now, from the probe, times the slots, against the
  machine's available memory), and the worlds' files and the archives left on the disk (count,
  size, the oldest). `GET /v1/admin/realms/<id>` adds its settings, its members and their roles
  (read-only: the owner changes them from the game), who is in it now and since when (the
  presence), `stops_at` (`last_empty_at` plus the 10 minutes of the idle timeout, while nobody is
  in it), the memory of its container, the `PROTOCOL_ID` it answered with, when it was
  archived, its last start (`last_start`: when, by whom, how it ended, its peak of players) and
  its last 7 days (`week`: time played, starts and crashes per day, each run on the day it
  started). Its actions: **Start** a stopped or failed world (`POST
  /v1/admin/realms/<id>/start`, as its owner would, audited `realm_started`), **Save and stop**
  (`…/stop`, audited `realm_stopped`), **Archive** (`DELETE /v1/admin/realms/<id>`, audited
  `realm_archived`), and its logs. An archive is not deleted by the hub: the agent's daily purge
  removes it after its `archive_days` (30 by default), which the hub does not know, so the page
  says so rather than a date.
- The Releases page (`GET /v1/admin/releases`, admins only) goes from the code on `main` to what
  the players run. `chain`: `main` on GitHub (its commit, title and date), its CI (the state of
  the workflows of that commit, how many fail or run), the hub (its commit and `PROTOCOL_ID`,
  since when it runs, how far behind `main`, when its deployment ended and who asked), and the
  players' games (the accounts seen in the last 7 days, how many on the hub's protocol, how many
  on an older one or one too old to tell). `actions`: what **Deploy** (`POST
  /v1/admin/releases/deploy`, the request of `POST /v1/update`, audited `hub_update_requested`)
  and **Roll back** (`POST /v1/admin/releases/rollback`, `{"confirm": "rollback"}`, the word typed
  in the dialog, audited `hub_rollback_requested` with both commits) need; the page's header has
  both, and its palette too, and the deployment under way shows its step and its log as it goes
  (the `update` topic).
  `deployments`: the 20 latest, from the table `deployments` (`src/deployments.rs`), each with who
  asked (the audit row of `hub_update_requested` or `hub_rollback_requested` whose `details.id` is
  the request's id), from and to which commit and protocol, its steps and how long each took, and
  its `result`: `in_progress`, `stalled` (running for 3 hours: the updater died), `running` (the
  hub runs it), `replaced`, `up_to_date`, `went_back` (failed once the new hub ran, and went back
  by itself) or `failed` (failed before, nothing changed). The hub writes them from the updater's
  `status.json` at its start and each time it changes (step 13), so the hub that comes up at the
  end of an update writes its own; a status of an older updater, without `kind` or `steps`, still
  makes one. The protocol of a commit the updater did not read (a rollback) comes from
  `hub_versions`, where each hub writes its commit and protocol at its start. `workflows`: the
  last run of each workflow of `main`. `protocols`: the hub's, the servers' (the official
  server's and the realms' image, built with the hub from the same commit) and the active
  players' games by protocol.
- The game tells its version on each of its requests: `X-Rustcraft-Game: <PROTOCOL_ID>` or
  `<PROTOCOL_ID>/<commit>` (the commit embedded by `crates/game/build.rs` in `play` and release
  builds; `rustcraft_protocol::api::GAME_HEADER`). The hub keeps it on the game session the request uses
  (`sessions.game_protocol`, `game_commit`) as it extends it. Without the header, or with a
  protocol that does not read (not 1 to 9 digits), the session keeps what it had and the request
  goes on; a commit that does not read is dropped alone. An account's game is that of its game
  session used last: `game` in `GET /v1/admin/accounts` and `/v1/admin/accounts/<id>`
  (`{"protocol", "commit", "current", "seen_at"}`, `protocol` null for a game older than the
  header, `game` null without a game session), and `game_protocol` on each session of the
  detail. A session gone (logged out, expired) takes its game with it.
- The pages update by themselves: `GET /v1/admin/stream` is a stream of Server-Sent Events, on the
  session cookie, that only names what changed (`event: pulse`, `network`, `realms`, `reports`,
  `accounts`, `update`, `config`, `invites` or `habitants`, `data: {}`), and the page reads it again
  (`web/admin/src/lib/live.svelte.ts`, `onTopics`). A comment `: keepalive` goes every 25 s, and
  a stream ends after 15 minutes, which the browser opens again through the session check. In the
  hub, `AppState::notify(Topic)` tells the streams (`src/live.rs`); what changes outside its
  routes (the worlds' states and players, the feed, the reports) is seen by the realm monitor at
  each of its checks.
- Locally: `bun run build` in `web/admin`, then `serve --admin-dir web/admin/build --public-url
  http://localhost:<port>` and open `http://localhost:<port>/admin/` (a browser keeps the
  `Secure` cookie of `localhost`).

- **Who is where** (`GET /v1/admin/presence`, admins and moderators, `src/presence.rs`): every
  player online with their mode (`official`, `realm`, `invite_host`, `invite_guest`), a place in
  English ("Lobby", "Arena, playing", "Inviting 2 friends", "Friend of tob") and since when; the
  realms that run with their number of players (the realms do not tell the hub who plays yet);
  and the totals by mode. A moderator gets neither the invites nor their totals. Sources: the
  network's presence (a player its server told within 15 s), the realms, the relay's sessions.
- **Presence over time**: every 30 s a task of the hub brings `presence_spans` (account, mode,
  start, end) in line with who is where: it opens the stretches that start and closes those that
  end; when the hub starts, it closes those left open at the last minute of metrics written.
  Kept 90 days after their end. `presence::time_by_mode(db, account, days, now)` gives a player's
  time in each mode, never where nor with whom.
- **Metrics** (`metrics_minute`, `src/metrics.rs`): one row a minute with the players by mode, the
  realms and the network's instances that run, the bytes the relay forwarded during the minute,
  the machine's memory in use and the bytes it sent during the minute (from the probe's `GET
  /v1/host`, NULL without it), and the sessions of accounts not expired. Kept 30 days. `GET
  /v1/admin/metrics?range=24h|7d|30d` (24h by default) answers `{range, step_secs, points, peak}`:
  each minute over 24 hours, averaged by 5 minutes over 7 days and by the hour over 30, and the
  peak of players of a single minute with when. A moderator gets the invites, the relay and the
  machine as `null`, and a peak without the invites.

- **Staff and rights** (`/staff`, admins only, `src/admin_web/staff.rs`): `GET /v1/admin/staff`
  gives who holds each role (`roles.admin`, `.moderator`, `.host`: the account, since when, and
  who gave it, from the log's `role_granted`), the realm creators (`creators`: their realms not
  archived, used of their quota, since when) with `totals` (realms, quotas together,
  `--max-running`), and the `sessions` signed in to the web admin (who, with which role, opened,
  last active, ends, and `current` for the session asking). `DELETE /v1/admin/sessions/{id}` ends
  one, never the admin's own (403: log out instead; 404 for no session of the web admin),
  audited `admin_session_ended` on its account. Giving and taking back a role and the quota are
  the routes of the accounts, as before; an admin cannot take their own `admin`. The page's
  table of what each role opens is read from the sidebar's pages (`web/admin/src/lib/nav.ts`).

## Hosted worlds

- An account with the `host` role creates worlds (`POST /v1/realms`, `{name, settings}`) while it
  owns fewer than its quota, archived ones not counted. A name has 1 to 32 characters and no
  control character; the settings (`seed` up to 4294967295, `world_type`, `game_mode`,
  `difficulty`, all optional) are checked against the names of the game's server
  (`agent-protocol/src/allowlist.rs`, shared with the agent; no `single-biome`).
- A world is seen by its owner and its members only (`GET /v1/realms`); to anyone else every
  route of the world answers 404. The owner adds members by username, as `member` or
  `operator` (`PUT /v1/realms/{id}/members/{username}`), removes them, stops the world
  (`POST …/stop`, 202: it is `stopping` until its server has saved) and archives it
  (`DELETE /v1/realms/{id}`). Any member starts it.
- `POST /v1/realms/{id}/start` takes the lowest free slot, at most `--max-running` worlds at once
  (503 `no_free_slot` beyond), at most 10 starts of a world an hour (429), issues a new realm
  token (32 random bytes, base64url; the hub keeps its SHA-256) and asks the agent to start the
  container with it. It answers `{state: "starting", host: --realm-host, port}`, the port of
  slot `n` being `--realm-base-port + 2n`. A world starting or running already gets its address
  again.
- The world's server reads `GET /v1/realms/{id}/config` with `Authorization: Realm <token>`: the
  owner and the members with their roles. A wrong token, a stopped or archived world and an
  unknown one all get 401. A stop ends the token.
- The world's server tells who is connected to it, `PUT /v1/realms/{id}/players` with
  `{"accounts": [...]}` (256 at most) and its realm token, every 30 s and when its players
  change (`server/src/network/realm_players.rs`); accounts the hub does not know are left out,
  a list older than 90 s is not believed, and a stop forgets it. The presence lists them in the
  mode `realm` (`crate::presence`), and their stretches follow. A realm of the official network
  gets 403: its players come with its groups (`PUT /v1/network/parties`).
- Each start is a run (`realm_runs`, `src/realms/runs.rs`): opened when the start takes its slot,
  with who asked (a member, an admin; none for the network's instances), told when the world
  answers, then at each check of the monitor its peak of players and the time played (the time
  between two checks that found players, 2 minutes at most), and closed when the world has no
  container any more: `stopped`, `idle` (stopped for want of players), `failed` with its reason,
  or `archived`. Runs are kept 90 days after their end. The status probe also keeps the
  `PROTOCOL_ID` a world answers with (`realms.protocol`).
- The monitor probes each starting world's status port every 5 s: the world is `running` when
  it answers, `failed` (and stopped) after 60 s without an answer or when its container ends. It
  looks at each running world every 30 s: 10 minutes at 0 players (or without an answer) stop
  it, and a container that ended makes it `stopped` (exit code 0) or `failed`. A world the agent
  did not stop stays `stopping` and is stopped again. When the hub starts, and every day, it
  takes the agent's view of the worlds it thought had a container, and stops a running
  container of a world it thought had none (a start cut short while the agent carried it out).
- An archived world leaves the lists at once and its token ends; the agent then moves its volume
  aside, and the world keeps its slot until it has. Deleting an account archives the worlds it
  owns and takes it out of the others. Every day the hub archives again what the agent did not,
  and asks it to purge the archives older than its `archive_days`.
- The hub probes the worlds over UDP on the status port of their slot, at `--realm-probe-host`
  (`--realm-host` by default). In Compose, set it to the gateway of the hub's network, so that
  the probes reach the published ports without going out through the public address.
- The config of a world lists its active members only: a suspended member stays in the owner's
  list, to be removed, but not in the world's whitelist.
- The **Official server** page (`/network`, `src/admin_web/network.rs`) shows, above its slots,
  reports and mutes: the card of the lobby (asleep, starting, open, stopping or failed, since
  when, its players, the slots used of `--network-max-running`, and why it sleeps: "stopped at
  13:33 after 10 min without a player"), with **Wake it now** (`POST
  /v1/admin/network/lobby/wake`: a lobby starts with no player, under the slots' lock, unless
  one is starting or running; audited `network_lobby_woken`) and when the network sleeps (`PUT
  /v1/admin/network/settings {"idle_seconds", "ending_grace_seconds"}`, below); the season, its
  six weeks with their featured mode, and a season planned in the draft; the games, with
  their kill switch (`PUT /v1/admin/network/games/{id}/enabled {"enabled"}`), players, coins and
  rounds of the last 7 days, each edited in the draft; and the configuration below, its draft,
  diff and history. `GET /v1/admin/network/overview` reads all of it. The palette wakes the
  lobby, turns a game off or on, and publishes the draft.
- That page (`/official`) has five tabs: **Live** (the lobby, since when and who woke it or put it
  to sleep, its players and the peak of the day, the slots, one card each with its world, state,
  memory from the probe (`memory` of `GET /v1/admin/network`, by instance, admins only), Logs and
  Stop, the queue, the games now with their average wait, and cards that open the other tabs),
  **Games** (each game, its switch and Edit, and the Hall of Records), **Season and events** (the
  season, the announcements), **Economy** (admins only) and **Configuration
  · vN** (the version published, its draft, diff and history, and the lobby's sleep). A moderator
  reads Live, Games, Season and Configuration without their controls.
- **Put the lobby to sleep** (`POST /v1/admin/network/lobby/sleep {"force"}`, admins only): every
  lobby starting or running stops now, as the monitor stops one after its time without a player.
  With players in it, 400 `invalid_request` ("The lobby has 2 players: confirm…") unless
  `force`, which disconnects them; the next player who comes wakes a lobby again. Audited
  `network_lobby_slept` (`realm_ids`, `players`) when one stopped. The overview says who woke the
  lobby (`lobby.woken_by`, from `network_lobby_woken`) or put it to sleep (`lobby.slept_by`).
- **The queue** (`queue` of the overview): the game instances that wait for players (`phase`
  waiting or none) with their players, what their round needs (`min_players`) and since when the
  first was placed; and the longest wait of the day (UTC). When the queue places a player in an
  instance, the time goes to `realms.queued_at` (the leader and the members who follow it there);
  when the instance's server says its round plays (`PUT /v1/network/phase` `playing`), each time
  becomes a row of `network_waits` (game, seconds, when; no account; migration
  `0028_network_waits.sql`, kept 30 days), and `games[].avg_wait_secs` and `waits_week` give
  each game's average over 7 days. The time a player asked while an instance started is not
  counted.

## Friends' worlds

A player opens a world of solo to friends ("Open to friends") and gives them a code; they join
with it. As either side may be unable to take a connection in (a phone's 4G behind its carrier's
NAT), the game's packets cross a UDP relay run by the hub. Its sessions are in memory only: a
restart of the hub ends them all. The packets and the bridges of the game are in
`docs/reference/architecture/network.md`; the code in `src/hosting/`.

- `POST /v1/hosting` (logged in) opens a session for the account and answers
  `{code, host_token, relay}`: the code, 6 characters of `23456789ABCDEFGHJKMNPQRSTUVWXYZ` (no
  0, O, 1, I or L) shown as `XXX-XXX`, the host's token (16 random bytes, hex) and the relay's
  `host:port` (`--relay-public`). An account has one session: opening again ends the old one.
  At most `--relay-max-sessions` (50) on the hub, 503 `full` beyond.
- `POST /v1/hosting/join` (logged in) `{code}`, the code with or without its dash, in any case,
  answers `{guest_token, relay}`. An unknown code is 404 `not_found`; a session takes 4 guests,
  tokens not used yet counted, 503 `full` beyond. 10 wrong codes per address (IPv4, or IPv6
  /64) in 10 minutes, then 429.
- `DELETE /v1/hosting` (logged in) ends the account's session: its tokens die, and the relay
  sends a `Close` to its peers. 204, with a session or without.
- Without `--relay-public` there is no relay, and the three answer 503 `relay_unavailable`.
- The relay (`--relay-port`, UDP 24000) takes only packets of a live token. The host's address is
  the source of its last `Hello` (sent every 10 s); a guest's, the source of its first packet,
  for good. A guest's packets go to the host, and the host's packets naming a guest go to that
  guest, only from the host's address; anything else is dropped without an answer. A session
  without a `Hello` of its host for 60 s ends, a guest silent for 60 s (or a token unused for
  60 s) is forgotten. Each session forwards 1 MiB/s at most, both ways together, with bursts of
  512 KiB (`src/hosting/relay.rs`).
- The relay is IPv4 only, as the worlds: the game must resolve the relay's host to its IPv4
  address. Docker forwards the published UDP port with NAT, which keeps the players' addresses;
  IPv6 would go through its userland proxy, where every peer has the proxy's address.
- The relay only needs its socket and the hub's memory: to run it on another machine one day,
  it is enough to move `src/hosting/` behind a service of its own and announce its address.
- It counts, in memory, without ever reading a packet: per session, when it opened, its guests
  (their account, when each was given its token and sent its first packet), the bytes and
  packets forwarded each way, those dropped over the rate, its rate over the last 10 s and the
  last `Hello` of its host; since the hub started, the bytes forwarded, the sessions opened and
  the refusals by cause (an unknown code, an address refused with 429, a session full, the relay
  full). `Relay::snapshot()` reads them for the web admin, never with a code nor a token. A
  session that ends is written to `relay_sessions` (`src/hosting/history.rs`): when it opened
  and closed, the friends that came and its bytes, **without an account nor a code**, kept 90
  days, for the totals of the Friend invites page (`history::summary`). The sessions open when
  the hub stops are not written.
- Its limits change while it runs (`src/hosting/limits.rs`): whether new invites are paused
  (`POST /v1/hosting` then answers 503 `relay_unavailable`; the invites open go on and their
  friends still join), the invites at once (1 to 500, `--relay-max-sessions` by default), the
  friends per world (1 to 4: the host's bridge serves 4), the rate of an invite (128 to 8192
  KiB/s, 1024 by default, its burst half of it) and how long an invite lasts without its host
  (30 to 600 s, 60 by default). An admin's are kept in `hub_settings` (`relay.limits`, the whole
  set), which a hub that starts takes over the command line's. New limits apply to the invites
  open too; those over a lower most keep their friends.
- **The Friend invites page** (`/invites`, admins only; a moderator gets 403,
  `src/admin_web/invites.rs`): `GET /v1/admin/invites` gives the invites open (their host, their
  friends with when each was invited and came, when it opened, its host last heard, its rate over
  10 s, its bytes, its packets over the cap; never a code), the tiles (invites open of the most,
  the rate now, the bytes relayed today, from `metrics_minute`, with the minute of the peak, the
  hosts and the friends now), the last 7 days (`history::summary`), the limits with their
  defaults, bounds and who set them, and the refusals since the hub started. `PUT
  /v1/admin/invites/limits` takes the whole set (audited `relay_limits_set` with before and
  after, or `relay_paused` / `relay_resumed` when only the pause changes); `POST
  /v1/admin/invites/{host}/end` ends an invite as `DELETE /v1/hosting` would: its friends are
  told, the host plays on alone (audited `invite_ended` with the friends' count; 404 when the host
  has none). The `invites` topic of the live stream goes when an invite opens or ends, a friend
  comes or leaves, or the limits change, looked at every 2 s: never per packet. The page reads
  the rates again every 10 s while invites are open.

## Friends

Two accounts are friends once one sent a request and the other accepted it. The types are in
`crates/protocol/src/friends.rs`, the code in `src/friends/`, the tables in
`migrations/0033_friends.sql`. Every route takes a game session (`Authorization: Bearer`); an
`{account}` is an account id, and one that is no id is 404.

- `POST /v1/friends/sync {"activity": "menus" | "solo" | "elsewhere"}`, every 10 s while the game
  is logged in (3 s while its friends' screen is open), keeps where the game says its player is
  and answers the whole view, `FriendsView`: the friends with where each is (`presence`),
  whether the player can join it there (`joinable`), its level on the network and for how long
  they are friends, sorted joinable first, then online, then by name; the requests both ways,
  the invites to play received (with where the inviter is) and sent, the players blocked and the
  settings. `GET /v1/friends` answers the same without writing anything. The game tells what
  changed by comparing two views: the hub keeps no notifications.
- Where a friend is, the first that holds: appearing offline (`offline`, no time); on a server
  of the official network within 15 s (`lobby`, or `game` with the game's id and its phase); in a
  hosted world whose server listed it within 90 s (`realm`, named only to who may join it); in
  its world opened to friends (`hosting` with its guests and the most); a guest of a friend's
  world (`guest` with the host's name, empty unless the host is a friend of the viewer too and
  does not appear offline); what the game said within 25 s; else `offline` with how
  long ago it was last seen.
- `POST /v1/friends/requests {"name"}` (any case): `{"outcome": "sent" | "friends", "player"}`.
  `friends` when they were friends already, or when the other had asked first. 404 for an
  unknown name, 400 for oneself or a player one blocked, 403 `requests_closed` when the other
  takes no requests, 409 `too_many_friends` at 200 friends on either side or 50 requests
  unanswered. A request to a player who blocked the sender is kept as any other, and never shown
  to that player nor accepted by it, so that a block never shows; unblocking drops it as if
  declined. 20 requests per account in 10 minutes, then 429. The caps hold under concurrent
  requests: what binds an account changes under an advisory lock of its own.
- A request to the name of a habitant ("Habitants") that no account has is answered `sent`, as
  to a player that takes requests: kept in `habitant_friend_requests`
  (`migrations/0035_habitant_friend_requests.sql`), shown among those sent with an account id
  drawn for the habitant from the hub's secret (`--ip-secret`, the same for every player),
  cancelled with `DELETE /v1/friends/requests/{account}`, counted in the 50 unanswered, and
  never accepted: no friendship, no message, nothing on the habitant's side. A player of that
  name, even suspended, comes first.
- `POST /v1/friends/requests/{account}/accept`: 204, friends (404 when it sent none);
  `DELETE /v1/friends/requests/{account}`: 204, declines its request or cancels the one sent to
  it. `DELETE /v1/friends/{account}`: 204, no longer friends, their invites gone.
- `PUT /v1/friends/blocks/{account}`: 204, ends the friendship, the requests and the invites
  both ways (500 blocks at most); `DELETE /v1/friends/blocks/{account}`: 204, unblocks.
- `PUT /v1/friends/settings {"accept_requests", "appear_offline"}`: answers them. A player that
  appears offline still joins its friends, and cannot be joined nor invite; turning it on ends
  the invites it sent.
- `POST /v1/friends/{account}/invite`: 204, an invite to play for 5 minutes (a new one replaces
  the old), refused with 409 `not_joinable` and why when the friend could not join the inviter
  where it is (the menus, a solo world, a server of its own, a round under way, a hosted world
  where it is a plain member...). While both are on the official network it is also an invite
  into the inviter's group, which the friend sees in game. 30 invites per account in 10 minutes.
  Only the owner of a hosted world invites to it. The expired invites are deleted every hour.
  `DELETE /v1/friends/invites/{account}`: 204, declines that friend's invite.
- `POST /v1/friends/{account}/join` answers how to join the friend where it is, and answers its
  invite: 403 `not_friends`, 409 `not_joinable` with why (`joinable` in the view is true exactly
  when this succeeds, barring a race), else a `JoinTicket`:
  - a lobby, or a game whose instance waits for players and has room: `{"kind": "moving"}` for a
    player on a server of the network already, which that server sends there at its next
    presence (as a group follows its leader: `network_party_moves`), else `{"kind": "network",
    "address"}` with its connect token. The place is counted at once, as the queue does.
  - a hosted world the player owns or is a member of, or whose owner invited it from that world:
    `{"kind": "realm", "realm", "name", "address"}`. The invite makes it a `member` (audited
    `realm_member_invited`); an invite names the world it was sent from, and makes a member of
    that one only.
  - its world opened to friends, or the world of a friend of both it is a guest of: `{"kind":
    "hosting", "host", "guest": {"guest_token", "relay"}}`, a guest token without the code
    (`Sessions::join_host`), 503 `full` when the world has its 4 guests. A friend joining again
    gets a new token in place of the one it had, taking no more room.
- A deleted account's friends, requests, blocks, invites and settings are deleted with it; a
  suspended account is left out everywhere until it is back.

## Official network

The official network is a lobby that every account joins, and the instances of its games, which
players reach from it (the plan: `docs/reference/architecture/hub.md`). Both are realms of their own
kind (`realms.kind`: `hosted`, `lobby` or `game`, migration `0004_network.sql`), without an
owner, with the `game` of a game instance and its `phase` (`waiting`, `playing`, `ending`). They
live as hosted worlds do (the monitor stops them after 10 minutes at 0 players, or the time the
admins set, below), but they are no one's:
`/v1/realms` never lists them, and a stopped instance is started again rather than a new one
made. Their code is in `src/network/`.

- `GET /v1/network`, on a session of any active account, answers `{"lobby": {"host", "port"},
  "games": [{"id", "players", "instances"}]}`: the running lobby with the fewest players, among
  those with fewer than `--network-lobby-players`. When none runs, or all are full, it starts one
  and answers `{"lobby": "starting", …}`, as it does while one starts: ask again in a few seconds.
  Two players asking together start one lobby. When a new lobby is needed and the network's
  budget is spent, 503 `no_free_slot`; while an update switches to the new images, 503 `updating`.
- The network's realms take slots (`--realm-slots`) on a budget of their own,
  `--network-max-running`, which `--max-running` does not count, nor they it.
- `GET /v1/realms/{id}/config` of a lobby or a game answers `{"public": true, "kind", "game",
  "members", "muted", "announcements", "warnings"}` with no `owner` (the last two below,
  "Moderation" and "Announcements"): the members are the hub's active admins, as operators,
  and `muted` the accounts muted on the network (left out when none is). The server then keeps
  no whitelist: every account of the hub may join, but the suspended, whose certificates are
  revoked; it reads the config again every minute, and refuses the chat of a muted account.
- And, while a season runs (`[[seasons]]` of the catalogue, `src/network/seasons.rs`, the design
  in `docs/MINIGAMES.md`, "Seasons"), its week: `"season": {"number", "week", "featured"}`, the
  featured mode being the game of the catalogue whose rounds give twice their experience that
  week; the server's mods read it with `network.season()`. The experience of each round climbs
  the season's track too (`network_seasons`), whose tiers credit their shards with the round's.
- The authenticated transport: that config also holds `"netcode": {"private_key", "addresses"}`,
  a netcode private key of this start of the realm (derived from the hash of its realm token,
  stored nowhere) and the `ip:port` its players reach it at; the server then lets in only the
  clients with a connect token the hub made with that key. The hub hands one out, for the
  account and that server, valid 60 s, with each address it gives: the lobby of
  `GET /v1/network` and the 200 answers of the queue and of `/lobby` carry
  `"connect_token"` (URL-safe base64), which the server of the network passes on to its player
  with the transfer. The addresses are those of `--realm-host`, resolved once as the hub starts:
  when it resolves to nothing (a warning says so), there is no key and no token, and the
  network's servers take any client, as hosted worlds do. Restart the hub when the address of
  `--realm-host` changes.

The games are a catalogue: each has an `id` (its network pack, `floor`, `course`, `arena`,
`replica`, `wall`…), a `name`, `enabled` (true when left out), `min_players`, `max_players` and
the coins of a round (`rewards`, 1000 at most each); its seasons follow the games (below). A game turned off (`enabled = false`) is left out of
`GET /v1/network/games`, the queue refuses it (400 "… is closed for now"), and the Game Nights
and the season's poster skip it (its week goes to the next game on); its instances running
finish their rounds, and their results are credited as usual.

### Configuration in the database, versioned

The catalogue is kept in the database, in versions (`network_config_versions`: number, the whole
catalogue in TOML as the file writes it, author, date, note; migration
`0020_network_config.sql`, `src/network/versions.rs`). When there is none, the hub makes the
first one from `network.example.toml` (built in) or the file of `--network-config`; after that
the file is not read again, and the hub uses the last version. Publishing one puts it in use at
once, without a restart: for the queue, the rewards of the rounds reported, the seasons, the Game
Nights, and the servers of the network that start after it (those running keep the config they
read). Each publication is audited (`network_config_published`, with its note and its diff) and
tells the admin's pages (`config` and `network`).

- `GET /v1/admin/network/config`: the version in use (`config` as JSON, `toml`), the draft with
  its diff from the version in use (`stale` when a version was published since it was made), and
  the history.
- `PUT /v1/admin/network/config/draft {"config"}` or `{"toml"}`: writes the one draft, checked
  as the file is (ids, names, players, rewards, seasons on Mondays one after the other);
  refused with 400 `{"error": "invalid_request", "message", "problems": [{"field", "message"}]}`,
  `field` naming it as `games[2].max_players`. `DELETE` throws it away.
- `POST /v1/admin/network/config/publish {"note"}`: the draft becomes the next version.
- `GET /v1/admin/network/config/versions/{n}`: a version, with what it changed;
  `POST …/versions/{n}/restore {"note"}` publishes a copy of it as the next version.
- The kill switch of a game is published at once, as a version of its own, and made to the draft too when there is one.

When the network sleeps: the lobbies and games stop after `idle_seconds` without a player (600 by
default, 1 minute to 4 hours) and a game whose round ended after `ending_grace_seconds` (30, 5 to
600), kept in `hub_settings` and read by the monitor at each check; hosted worlds keep their 10
minutes. The network's servers call the hub with
their realm token (`Authorization: Realm <token>`, which names the realm; a hosted world's gets
403):

- `POST /v1/network/queue {"account", "game"}`: a place in an instance of the game for the hub
  account. 200 `{"host", "port"}` sends the player to the running instance waiting for players
  (`phase` `waiting`, or not told yet) with the most of them but full ones (`max_players`);
  the hub counts the player there at once. 202 `{"state": "starting"}` while an instance
  starts: ask again in a few seconds. When none waits or starts, one starts (202); when the
  network's budget is spent then, 503 `full`. An instance `playing`, `ending` or full takes no
  one. An unknown game is 400, an account that is not active 404. The leader of a group takes
  its group: the instance must have room for the leader and every member who follows (one
  waiting there already first), and the followers' places are kept until they arrive; when
  none has room, a new one starts: a group is never split. A member of a group led by someone
  else gets 409 `not_leader`, a group bigger than the game 400.
- `POST /v1/network/lobby {"account"}`: a lobby for a player back from a game, answered the
  same way (200, 202, 503 `full`), the one where the most members of its group are first.
- `PUT /v1/network/phase {"phase", "players", "max_players"}`, by a game instance (a lobby gets
  403): its phase, `waiting`, `playing` or `ending`, its players now and, optional, the most
  players its round takes now (an option of its waiting room may lower it). The queue, the moves
  of a game night and the joins of a friend send no more there than the lower of it and the
  catalogue's `max_players`; a group it leaves no room for goes elsewhere or to a new instance.
  Without it (an older server), the catalogue's. Each start begins with no phase and no maximum.
- `POST /v1/network/results {"results": [{"account", "placement", "won", "score", "time_ms",
  "stats"}]}`,
  by a game instance, once per start of it (the start is that of its realm token): a second
  report is 409 `already_reported`. `score` (0) and `time_ms` (none) may be left out. Each
  player gets `participation`, plus `win` when `won`, `finish` when `time_ms` is given and
  `best_time` for the round's shortest time, and `score` for each point of a positive score, at
  most `score_cap` (The Descent's loot brought up); the answer lists them, `{"credited": [{"account",
  "coins"}]}`. Unknown accounts are dropped; an account twice, a placement of 0 or more results
  than `max_players` are 400. Tables `network_rounds`, `network_results`, `network_profiles`
  and `network_stats` (migration `0005_network_profiles.sql`).
- `POST /v1/network/reports {"reporter", "reported", "reason", "chat"?}`: a player's `/report` of
  another, by their hub accounts, 201 once written in `network_reports` with the realm that sent
  it. The reason has 1 to 200 characters; reporting oneself is 400, an unknown account 404, and
  an account sends 10 reports an hour at most (429 `rate_limited`). `chat` is the last lines of
  the server's chat, `[{"author", "text", "at_ms"}]` oldest first: the server joins its last 20,
  and the hub keeps them as `rustcraft_protocol::api::chat_extract` cuts them (20 lines, 256
  characters a text, 40 an author, no control character, the oldest left out beyond 8 KiB). A
  server older than it sends none.
- `PUT /v1/network/parties {"accounts"}`, every few seconds: the accounts connected to the
  server now (256 at most). The answer, `{"players": [{"account", "party", "invited_by",
  "notices", "transfer"}]}`, names those in a group (`{"members": [{"account", "name", "leader",
  "place"}]}`, the leader first, `place` `lobby`, `game` or `offline`), invited to one, with
  something to be told (each notice once: `{"chat": {"key", "args"}, "action_bar"}`, keys of
  the game's language files), or to send where their leader took the group (`{"host", "port",
  "connect_token"}`, once). It also clears what expired: invites (60 s, their inviter told),
  kept places (60 s), and members away from the network for 5 minutes.
- `POST /v1/network/parties/command {"account", "command": {"action", "name"}}`: a player's
  `/party`, `invite`, `accept` (`name` optional: the latest invite), `leave`, `kick` or `list`;
  the answer is the lines to tell it, `{"lines": [{"key", "args"}]}`. The inviter leads the
  group an accepted invite makes; only the leader invites and kicks; the oldest member leads
  when the leader leaves; 8 members at most; a group of one ends. Tables `network_parties`,
  `network_party_members`, `network_party_invites`, `network_presence`,
  `network_party_notices` and `network_party_moves` (migration `0007_parties.sql`).
  The Game Night of a group (`hub/src/network/nights.rs`, `docs/MINIGAMES.md`) goes through the
  same command: `night` (the leader, from a lobby, with two members online at least), `night_vote`
  (`"choice"`, from 1), `night_ready` (`/start` in its standings) and `night_stop` (the leader).
  The presence moves each night on and answers each member's `"night"` (`{"stage", "game",
  "current", "multiplier", "standings": [{"account", "name", "points", "gained", "color"}],
  "options": [{"game", "votes"}], "vote", "ready", "players", "seconds", "finale", "finalists",
  "winner"}`, `stage` `moving`, `playing`, `results`, `vote`, `finale` or `podium`) and
  `"crown": true` for the winner of a night this week, also in `members`; it places the group in
  its next game with the moves of the group. The results of a round played by a night make its
  points. Tables `network_nights` and `network_crowns` (migration `0008_game_nights.sql`).
- `GET /v1/network/games`: the catalogue, `[{"id", "name", "min_players", "max_players",
  "players", "instances"}]`; `GET /v1/network/profiles/{account}`: a player's profile.

On the game's side these calls are made by the mods of the network's packs, through the
interface `network` of the mod API (`docs/MODS.md`, "The official network"): the server calls
the hub from threads, never from its tick, asks again by itself while an instance starts (every
2 s, 30 times at most), and sends the player placed with its connect token.

`GET /v1/network/profile`, on a session, answers the account's profile: `{"coins", "played",
"wins", "games": [{"game", "played", "wins", "best_score", "best_time_ms"}], "xp", "trophies",
"challenges", "crown"}`, all zero before the first round, but for the trophies to unlock and the
challenges of the day. `GET /v1/network/profiles/{account}` answers the same to a server of the
network, whose `/profile` shows it.

Progression (migration `0012_progression.sql`, `src/network/progression.rs`, the design in
`docs/MINIGAMES.md`, "Progression"): the hub counts it all from the results, nothing is bought.

- The results may carry up to 8 `"stats": {"name": value}` by player (names of 1 to 32 of
  `a-z` and `_`), which the packs report and the trophies and challenges read; they are kept in
  `network_results.stats`.
- Each result gives experience (`network_profiles.xp`, `network_results.xp`): 20 for taking
  part, up to 20 for the placement among 2 players or more, 10 for a finish, 30 for a win. The
  level follows the experience (`rustcraft_protocol::progression`, 100 to the second, 25 more
  each level, 500 at most). Each credit of the answer carries `"progress": {"xp_before",
  "xp_after", "xp_lines": [{"reason", "xp"}], "trophies", "challenges"}`, the round's.
- Trophies are data (`TROPHIES`), keyed by game: bronze, silver and gold for each game of the
  catalogue, for the Game Night, and the network's own. A rule reads the round (a win, a finish,
  a time, a stat), the wins in its game, the rounds and games played, the level, the nights
  played and won, or a duo challenge done; each is unlocked once (`network_trophies`). Those of
  a game out of the catalogue do not show.
- Challenges: 3 of the day for each player, drawn from `DAILY` by the account and the UTC day,
  and 1 of the week (`DUO`) for each pair of members of a group, drawn by the pair and the week;
  their progress is counted from the results since the day or the week began, and a challenge
  done gives its experience and shards once (`network_daily_done`, `network_duo_done`).
- A Game Night gives 75 experience to its players and 75 more to its winner, with its trophies
  (`network_profiles.nights_played`, `nights_won`), told as notices of the group.
- The presence answers `"levels": [{"account", "level"}]` for the accounts that played, and each
  member of a group its `"level"`, which the names show.

Seasons (migration `0018_seasons.sql`, `src/network/seasons.rs`, the design in
`docs/MINIGAMES.md`, "Seasons"): six weeks of UTC each, from the Monday of a `[[seasons]]`
entry of the catalogue (`number`, `start = "YYYY-MM-DD"`); the example has Season 1 from
2026-12-07. Without any, nothing of them shows.

- While one runs, the experience of each round, all its lines together, is added to the
  account's in the season (`network_seasons`), and the credit carries `"season": {"number",
  "xp_before", "xp_after"}` in its progress. Each tier of 200 passed (30 at most,
  `rustcraft_protocol::season`) adds its 10 shards to the round's coins; every fifth tier earns
  a cosmetic (`Unlock::Season`), owned as soon as it is reached, for good.
- The featured mode of the week, the games of the catalogue in its order, six a season, gives
  its rounds a line `progress.xp.featured` as large as the round's own experience, before the
  challenges.
- The profile adds `"season": {"number", "phase": "upcoming"|"running"|"over", "week", "days",
  "featured", "xp"}`: the season running, else the last one over (its track frozen), else the
  next one.

The Workshop (migration `0016_workshop.sql`, `src/network/workshop.rs`, the design in
`docs/MINIGAMES.md`, "The Workshop"): the cosmetics of `rustcraft_protocol::cosmetics`, bought
with shards or earned by a level or a trophy.

- `POST /v1/network/workshop`, by a server of the network: `{"account", "action": {"action":
  "view"}}`, `{"action": "buy", "cosmetic"}`, `{"action": "equip", "cosmetic"}` or `{"action":
  "unequip", "kind"}` (`trail`, `aura`, `feather`, `title`). It answers the Workshop as the
  player sees it after: `{"coins", "owned": [ids], "looks": {"trail", "aura", "feather",
  "title"}, "refused"}`, `refused` a key of the language files when the action could not be done
  (`workshop.refused.shards`, `owned`, `earned`, `locked`); 404 for an unknown account or
  cosmetic. A buy takes the shards only when there are enough, in the same transaction.
- What was bought is kept in `network_cosmetics` (with its price), what is worn in
  `network_equipped`, one of each kind; those earned follow from the experience, the trophies and
  the tiers of the seasons.
- The profile adds `"cosmetics"` (owned) and `"looks"`; the presence answers `"looks":
  [{"account", "looks"}]` for the accounts connected that wear something.

The Hall of Records (migration `0017_hall.sql`, `src/network/hall.rs`, the design in
`docs/MINIGAMES.md`, "The Hall of Records"):

- `GET /v1/network/hall`, by a server of the network: `{"records": [{"game", "holder":
  {"account", "name", "skin"}, "value": {"kind": "time"|"score"|"wins", "value"}}], "crowns":
  [{"account", "name", "skin"}]}`, the record of each game of the catalogue that has one (the
  shortest time, or else the best score, or else the most wins) in the catalogue's order, and the
  crowned, the last first, three at most.
- A result may carry the `"skin"` the player wore (a name of the skins of the game), which the
  hub keeps as `network_profiles.skin` for its statue.
- The profile adds `"rivals"`, the Carnet des rivalités, up to 8, those of the most rounds
  together first: `{"account", "name", "rounds", "wins", "losses", "streak", "nemesis", "bests":
  [{"game", "mine", "theirs"}]}`, read from the results of the same rounds.

Moderation (migrations `0006_moderation.sql` and `0021_players.sql`, `src/network/moderation.rs`,
`src/admin_web/players.rs`): the web admin's Official server page lists the network's instances
(kind, game, state, phase, players; Stop, for an admin, stops one as `/v1/admin/realms/{id}/stop`
does) and links to the Players page, which holds the moderation:

- The inbox (`GET /v1/admin/moderation/inbox`): `cases`, the open reports by player reported,
  `high` first (3 players reporting or 5 reports in 7 days), then `medium` (2 or 2), then `low`,
  the most recent first within each, with the account's status, its mute, the players who
  reported it, its reports of 7 days and its open reports; and `mutes`, the players muted now.
  `GET /moderation/reports/{id}/chat` gives the chat joined to a report (`[]` when none).
- Sanctions: `POST /moderation/players/{id}/warn {"reason", "resolve"?}` (201 `{"id"}`; the
  reason 1 to 200 characters) keeps a warning in `network_warnings`, with `delivered_at` empty
  until a server of the network shows it to the player (below); `PUT /network/mutes/{account}
  {"reason"?, "hours"?, "resolve"?}` mutes for 1, 24 or 168 hours, or until unmuted without
  `hours` (`network_mutes.expires_at`): a mute past its end leaves the realms' config, so the
  servers, which read it every minute, let the player chat again, and a new mute replaces it;
  `DELETE /network/mutes/{account}` unmutes; `POST /accounts/{id}/suspend` suspends, as before;
  `POST /moderation/players/{id}/resolve` dismisses every open report about the player (404 when
  none), as `resolve: true` does with a warning or a mute, and `POST
  /network/reports/{id}/resolve` one report. Written in the audit log as `network_warned`,
  `network_muted` (with `hours`), `network_unmuted`, `suspended`, `network_reports_resolved`
  (with the ids) and `network_report_resolved`, each followed by the `reports`, `accounts` and
  `pulse` events of the stream.
- The Moderation page (`/moderation`, admins and moderators): each case of the inbox also has
  `history` (when the account was made, its 5 latest warnings and how many in all, the mutes and
  suspensions it was given, from the log) and `online` (`lobby` or a game's id when it plays on
  the network now). `GET /v1/admin/moderation/overview` gives the tiles and the right column:
  `open_cases` and `open_reports`, `mutes`, `warnings` not shown yet, `suspended` (the reason, who
  and since when, from the log) and `closed`, the moderation actions of the log of the last 7
  days (`network_warned`, `network_muted`, `network_unmuted`, `network_reports_resolved`,
  `network_report_resolved`, `network_warning_withdrawn`, `network_record_removed`,
  `suspended`, `unsuspended`; 50 at most). `DELETE /v1/admin/moderation/warnings/{id}`
  withdraws a warning no server showed yet (404 once shown or withdrawn; a moderator not on an
  admin or a moderator; audited `network_warning_withdrawn` with its reason). `POST
  /accounts/{id}/suspend` takes `"resolve": true` too, which closes the open reports with the
  suspension, as a warning and a mute do: the page's choices (Warn, Mute 1 h, Mute 24 h,
  Suspend…, Dismiss the reports) all close the reports of the case.
- The file of a player (`GET /v1/admin/accounts/{id}/file`, beside `GET /accounts/{id}`): its
  profile on the network (Braise level and experience, coins, rounds and wins, Game Nights,
  trophies unlocked, cosmetics owned and worn, its group now), its mute, its warnings, the 50
  latest reports it received and sent, and a timeline of its last 100 events: the audit rows of
  the account (sanctions among them) and its reports, newest first.
- `GET /network/reports` (`?all=true` for the resolved ones) and `GET /network/mutes` stay, with
  `has_chat` on each report and `expires_at` on each mute.
- Delivering a warning: the config of a realm of the network carries `"warnings": [{"id",
  "account", "reason"}]`, those not delivered of the accounts its presence says are connected to
  it (50 at most, left out when none is). The server, which reads it every minute, shows each to
  its player in the chat, as a private message of the server (`[Warning] A moderator warns you:
  …`), once, then calls `POST /v1/network/warnings/delivered {"ids"}` with its realm token (204;
  100 ids at most), which fills `delivered_at` of those not delivered yet and sends the `accounts`
  event: the file then says when the player saw it. A call that fails is only logged by the
  server, which does not show them again; the next server the player joins does.

Announcements (migration `0023_announcements.sql`, `src/network/announcements.rs`, the
Announcements card of the Official server page, admins only): a short text of the admins, such
as "Maintenance at 21:00", told in the chat of every server of the network while it runs.

- `POST /v1/admin/network/announcements {"text", "starts_at"?, "ends_at"?}` (unix seconds; 201
  with the announcement): 1 to 200 characters on one line; from now when no start is given (or a
  start past), until stopped when no end is; a start within 30 days, and 30 days long at most.
  `GET /v1/admin/network/announcements` lists those running or to come, then the latest over (50
  in all), each with its `state` (`scheduled`, `running`, `over`), who made it and who stopped it;
  `POST …/announcements/{id}/stop` ends one now, running or to come (404 when it is over).
  Audited as `network_announcement_created` and `network_announcement_stopped`, followed by the
  `network` event.
- The config of the realms of the network carries those running, `"announcements": [{"id",
  "text"}]` (5 at most, the oldest first, left out when none runs). The server tells each once to
  every player connected, as a message of the server, `[Announcement] …`, then to each player
  who joins while it runs, again to one who left and came back; it reads the config every
  minute, so an announcement starts and stops within a minute of its times. It is not kept in
  the chat's history.

The Hall of Records and the economy, on the Official server page, for admins only:

- `GET /v1/admin/network/hall` answers the Hall as the servers read it. `POST
  /v1/admin/network/hall/remove {"game", "account", "kind": "time"|"score"}` takes a suspect
  record out of it: the account's best of that kind in the game (`network_stats.best_time_ms` or
  `best_score`), and for a time the account's ghosts of the game's courses (`network_ghosts`);
  it answers `{"value", "ghosts"}`, 404 when the account has no such best, 400 for `wins`, which
  only a suspension takes out. The Hall then shows the next best, as `network::hall` reads it,
  and a later round of the account sets its best again. Audited as `network_record_removed`
  (with the game, the kind and the value), followed by the `network` and `accounts` events.
- `GET /v1/admin/network/economy`: `days`, the coins the rounds reported credited each of the
  last 14 days of UTC (`network_results.coins`), `circulation` and `holders` (the coins of
  `network_profiles` and the accounts that hold some), `bought` and `spent` (the cosmetics of
  `network_cosmetics` and their price), and `top`, the 10 cosmetics bought the most, `{"cosmetic",
  "kind", "bought", "coins"}`. Read only.

A ban is the suspension of the account. The Worlds page and `/v1/admin/realms` list the hosted
worlds only, and the overview counts the slots of each budget apart (`running` of `max_running`,
`network_running` of `network_max_running`).

Every server, of the network or not, takes 5 chat messages in 10 seconds from a player at most
(commands are not counted, nor a solo world's player).

### Habitants

The habitants are the AI players of the official network (`docs/reference/architecture/habitants.md`): personas of
`crates/habitants`, which the servers run as players without an account. The hub
(`src/habitants.rs`):

- keeps their names from the accounts ("Accounts") and answers a friend request to one as one to
  a player that never answers ("Friends");
- holds in memory which personas each server of the network runs: `PUT /v1/network/habitants
  {"habitants": [id…]}`, on the realm token, every 30 s and at each change
  (`network.report-habitants` of the mods), forgotten 90 s after a server's last report or with a
  report of none. It answers the server's policy, `{"enabled", "population_factor",
  "excluded"}`: the admins' switch (`habitants.enabled` of `hub_settings`, on by default), the
  factor of the number of habitants a server would run (`habitants.population_factor`, 0 to 3,
  1 by default), and the personas it must not run, those another server runs and those whose
  name an account has (in any state). The mods read it with `network.habitants-policy`;
- counts them among the players of their game where the players see the games: `GET
  /v1/network/games` (the lobby's islands) and `GET /v1/network` (the game's menu). The public
  status, the live feed, the peak of the day, the queue and the web admin's figures count the
  humans only: `realms.players` never holds a habitant (the status probe and `set-phase` count no
  bot);
- shows them on the web admin's Habitants page (admins and moderators read it): `GET
  /v1/admin/habitants`, the settings, who runs where now (realm, kind and game, persona, name,
  archetype, level, since when, the friend requests it got) and the names accounts hold; `PUT
  /v1/admin/habitants/settings {"enabled", "population_factor"}`, an admin's, audited
  `habitants_set`, which the servers read at their next report. The overview of the Official
  server page gives `habitants` beside `players`, and per game. The live topic `habitants` goes
  when the habitants a server runs change, or the settings.

What the habitants say stays on their servers: the hub sees none of it.

### Deploying the official network

The network needs nothing the hub of "Deploy" lacks but the realm agent's profiles: no new
secret (the key of the authenticated transport is derived from each start's realm token), no new
port (its realms take the slots, UDP 25000 to 25039, which step 9 opens), no new DNS record (its
servers are at `play.rustcraft.dev`, as the hosted worlds). The server's image carries the
network packs (`lobby`, `floor`, `course`, `arena`, `replica`, `wall`, `pass`, `descent`, `bedwars`, `skyway`, `skyblock`, `orb`, `weightless`), their mods built from `games/` by
`tools/dev/build-mods.sh`, in `/usr/local/share/rustcraft/network/`, where `--network-pack` finds
them. `compose.yaml` sets the budgets, `HUB_NETWORK_MAX_RUNNING` (13: a lobby and one of each of the 12 games) and
`HUB_NETWORK_LOBBY_PLAYERS` (40), and gives the hub the catalogue of the games as
`HUB_NETWORK_CONFIG`: `network.example.toml` as it is versioned, or another file of `hub/` that
`HUB_NETWORK_FILE` names in `hub/.env`.

The limits of the network's realms are those of `[profiles.lobby]` and `[profiles.game]` of
`realm-agent.toml`, 512 MB and a core each (measured: 165 MB idle, 175 MB with 16 players in a
game, 195 MB with 40 in the lobby, a fifth of a core; the comment of `realm-agent.example.toml`
says how). With the hosted worlds' 3 × 1.5 GB, the worlds take 7.5 GB at most, and far less in
practice; lower `HUB_NETWORK_MAX_RUNNING` or `HUB_MAX_RUNNING` if the machine runs other services
that need more.

On a machine that runs the hub already (steps 1 to 13 done, `/srv/rustcraft-hub` following
`main`), as root, in this order: an agent older than the network refuses a configuration with
profiles (it knows no `[profiles]`), so they are added after the update.

1. The update, from the game (Update the Hub) or by hand, which builds the three images of the
   new commit, the server's with its network packs, and restarts the hub (applying the
   migrations of the network) and the agent:

   ```sh
   echo '{"id":"0000000000000000"}' > /var/lib/rustcraft-update/request/update
   journalctl -fu rustcraft-update          # until it ends; the first build with 2 jobs is long
   grep -o '"state":"[a-z_]*"' /var/lib/rustcraft-update/status.json   # "done"
   docker run --rm --entrypoint ls rustcraft-server:hub /usr/local/share/rustcraft/network/lobby
   ```

   The `ls` lists `gameplay.wasm` and `worldgen.wasm`, without `mod`.

2. The profiles, which a `realm-agent.toml` copied from an older example lacks (without them a
   lobby would take the hosted worlds' limits, 10 players and 1.5 GB, while the hub sends it
   40), then the agent restarted to read them (the worlds that run are not touched):

   ```sh
   cd /srv/rustcraft-hub/hub
   grep -q '^\[profiles\.' realm-agent.toml || printf '%s\n' '' \
       '# The realms of the official network (README.md, "Official network")' \
       '[profiles.lobby]' 'memory = "512m"' 'cpus = 1.0' 'max_render_distance = 8' \
       'max_players = 40' '' \
       '[profiles.game]' 'memory = "512m"' 'cpus = 1.0' 'max_render_distance = 8' \
       'max_players = 18' >> realm-agent.toml
   grep -A5 '^\[profiles\.' realm-agent.toml
   docker compose up -d --force-recreate realm-agent
   docker compose logs --tail 5 realm-agent           # "the realm agent is up"
   ```

3. The games (optional): their first version, read once when the database has none (after that
   they are changed on the web admin's Official server page),

   ```sh
   cd /srv/rustcraft-hub/hub
   cp network.example.toml network.toml          # git-ignored; edit it
   echo 'HUB_NETWORK_FILE=network.toml' >> .env  # read by Compose, git-ignored
   docker compose up -d hub
   ```

   Otherwise the hub reads `network.example.toml`, the catalogue of the plan. Either way:

   ```sh
   docker compose config | grep -E 'HUB_NETWORK|network.*toml'
   docker compose logs hub | grep -iE 'connect tokens|realm-host'
   ```

   The hub must log "the connect tokens of the official network name these addresses" with the
   machine's addresses; "cannot resolve --realm-host" means the network runs without its
   authenticated transport (`docker compose restart hub` once DNS answers).

4. The check: `GET /v1/network` with the session of an account (logged in and out here; the
   password is read from the terminal and goes to the hub only). The first call starts a lobby
   and answers `{"lobby":"starting",…}`; a few seconds later, `{"lobby":{"host":
   "play.rustcraft.dev","port":…,"connect_token":…},"games":[…]}`:

   ```sh
   hub=https://hub.rustcraft.dev
   read -r -p 'username: ' u; read -rs -p 'password: ' p; echo
   s=$(printf '{"username":"%s","password":"%s","device_name":"curl"}' "$u" "$p" \
       | curl -fsS "$hub/v1/sessions" -H 'content-type: application/json' --data-binary @- \
       | sed -n 's/.*"session":"\([^"]*\)".*/\1/p'); unset p
   curl -sS "$hub/v1/network" -H "Authorization: Bearer $s"; echo
   sleep 20; curl -sS "$hub/v1/network" -H "Authorization: Bearer $s"; echo
   curl -fsS -X DELETE "$hub/v1/sessions/current" -H "Authorization: Bearer $s"; unset s
   ```

   (A password with `"` or `\` needs escaping in that JSON.) The lobby is a container
   `rustcraft-realm-<uuid>` of 512 MB, whose status port answers as a hosted world's does:

   ```sh
   cd /srv/rustcraft-hub/hub
   docker ps --format '{{.Names}}\t{{.Status}}\t{{.Ports}}'
   docker stats --no-stream $(docker ps -q --filter name=rustcraft-realm-)
   nsenter -n -t "$(docker inspect -f '{{.State.Pid}}' "$(docker compose ps -q hub)")" \
       ../deploy/systemd/probe-status.sh 172.30.80.1 <the lobby's port + 1>
   ```

5. In the game: **Official server** on the main menu, with an account of this hub logged in (the
   game's default hub, `https://hub.rustcraft.dev`: no setting), lands in the lobby; its portals
   or `/play floor|course|arena|replica|wall|pass|descent|bedwars|skyway|skyblock|orb` queue for a game. The web admin, `https://hub.rustcraft.dev/admin/`,
   lists the running lobby and games on its **Network** page (kind, game, state, phase, players;
   Stop stops one), with the reports and the mutes; the Worlds page keeps the hosted worlds only,
   and the overview counts the network's slots apart (`network_running` of 6).

An instance stops after 10 minutes without players, as a hosted world does (a game that ends
empty, 30 s after its last player left; both are set on the web admin), and the next player starts one again. Rolling back is that of the hub ("Update and roll back by hand"); before
restarting an agent older than the network, remove the `[profiles.*]` tables from
`realm-agent.toml`, which it would refuse. `network.toml` and `.env` can stay.

## Worlds in the cloud

An account keeps solo worlds on the hub, to play them on another computer or a phone
(`src/cloud.rs`, types in `crates/protocol/src/cloud.rs`). In the game, a world's cloud is off
until the player turns it on, under Singleplayer: then the world is sent each time it was
played and saved, and the worlds of the cloud missing from the device are listed there, to be
downloaded. When a world changed both on the device and in the cloud since they were last synced,
the game asks which copy to keep; it never replaces one in silence.

- **Who.** Only accounts with the `admin` role upload, for now (403 `forbidden` otherwise).
  Every account lists, downloads and deletes its own worlds.
- **Where.** `--cloud-dir` (`HUB_CLOUD_DIR`), a folder per account, `<world>.rcw` and the archive
  it replaced last, `<world>.backup.rcw`. Without it, the hub keeps no world (503). An account
  deleted takes its worlds with it.
- **Limits.** 256 MiB a world, 20 worlds, 2 GiB in all per account, backups included
  (403 `quota_reached`, 413 for a world too large); 30 uploads an hour, one at a time.
- **Revisions.** Each upload makes the world's `revision` one more. The game sends the revision
  it synced last (`base`); an upload over another one is refused, 409 `cloud_conflict`, unless
  the player chose to keep the device's copy (`force=true`). An archive is written to a file of
  its own, then put in place under the lock of the account's rows.

| Route | |
|---|---|
| `GET /v1/cloud/worlds` | the worlds, `can_upload` and the limits |
| `PUT /v1/cloud/worlds/{id}?name=…&base=…&force=…&device=…` | the archive as the body (gzip) |
| `GET /v1/cloud/worlds/{id}/archive[?backup=true]` | the archive, or its backup |
| `DELETE /v1/cloud/worlds/{id}` | the world and its backup |

### The account pages of the site

`rustcraft.dev/account/` logs a player in with the game's username and password, or makes an
account (`POST /v1/account/signup`: the game's sign-up, with its rules on the name and the
password, its limits per address and on the whole hub, and the recovery code shown once), and
shows their account: name, skin, date of sign-up, roles, the official server's record, friends, and their
worlds in the cloud, to download or delete; a link to the web admin for the staff. The hub's
side is `src/account_web.rs`, under `/v1/account`: a session of kind `account_web` in the cookie
`__Host-rustcraft-account` (`HttpOnly`, `Secure`, `SameSite=Strict`, 7 days idle, 30 at most).
The site is another origin of the same site: its pages call these routes with credentials, which
the CORS allows to `--web-origins` only. Any request from another origin is refused, and any but
a GET without `X-Rustcraft-Account: 1`. Logging out (`DELETE /v1/account/session`) deletes the
session on the hub and clears the cookie. The web admin keeps its own login and cookie.

## The browser game

The game also runs in a browser, at `https://rustcraft.dev/play/`: the client built for wasm32
on WebGPU, multiplayer only. A page cannot send UDP, and it calls the hub from another origin;
the hub does both for it. The code is in `src/web.rs` (the origins and CORS) and `src/gateway/`
(the gateway); the tests in `tests/web.rs`.

- **The origins** of the game's pages are `--web-origins` (`HUB_WEB_ORIGINS`, comma-separated,
  `https://rustcraft.dev` by default), as a browser sends them in `Origin`: `scheme://host[:port]`,
  or `scheme://host:*` for any port of a host, such as `http://127.0.0.1:*` for a local test
  (never by default).
- **CORS.** Those pages may call the game's routes, those of `client/src/account/hub.rs` and of
  the telemetry (`client/src/perf_report/telemetry/send.rs`), along with the servers' routes of the
  same modules, which take a realm token: `/.well-known/rustcraft-hub`, `/healthz`,
  `/v1/accounts`, `/v1/sessions…`, `/v1/recovery`, `/v1/me…`, `/v1/certificates`, `/v1/revoked`,
  `/v1/profiles`, `/v1/realms…`, `/v1/network…`, `/v1/update`, `/v1/hosting…`, `/v1/friends…` and
  `/v1/telemetry…`. Methods `GET`, `POST`, `PUT` and `DELETE`; request headers `Authorization`,
  `Content-Type`, `Content-Encoding` (the telemetry's gzip), `X-Rustcraft-Game` and
  `X-Rustcraft-Telemetry`; `Retry-After` exposed; a preflight kept 2 hours. No credentials: each
  of these routes takes its session from `Authorization`, never from a cookie. The web admin's
  routes (`/v1/admin/…`, `/admin/`) get none, so that its cookie stays its own pages' (its guard
  refuses another origin anyway); `/v1/status` keeps its own, `--status-origins`; `/api/packs`
  has none. In production, Caddy answers `GET /v1/update` from the updater's file ("8. Caddy"):
  that `handle` adds `Access-Control-Allow-Origin: https://rustcraft.dev`, and the hub answers
  the preflight.

### The gateway

`GET /v1/gateway?to=<host>:<port>` is a WebSocket. Each binary message of the browser is one UDP
datagram to the server `to`, and each datagram of that server is one binary message back: the
game's netcode (renetcode) crosses unchanged, and its servers see a UDP client like any other.

1. **The upgrade.** `Origin` must be one of `--web-origins`, or the hub answers 403. Every other
   refusal is a close code after the upgrade, which a page can read (it cannot read the status of
   a failed upgrade).
2. **`to`** is the `host:port` the hub handed to the game, as it is (the host in any case):
   - `--realm-host` with a port of the worlds' slots, game or status, from `--realm-base-port` to
     `--realm-base-port + 2 × --realm-slots − 1` (25000 to 25039): hosted worlds, lobbies and
     games of the official network alike. The datagrams go to that port at `--realm-probe-host`,
     where the status probes reach the worlds (in Compose, the gateway of the hub's network).
   - The relay's `--relay-public`, whose datagrams go to the relay on the hub's own machine:
     `127.0.0.1`, on `--relay-port`.
   - An address of `--gateway-allow` (`HUB_GATEWAY_ALLOW`, comma-separated `ip:port` or
     `ip:port-port`), as it is: for local tests only, empty by default.

   Anything else (no `to`, another host, a port out of the slots) closes with 4003: the gateway
   is no open proxy.
3. **Its place.** At most `--gateway-max-connections` connections at once (500), and
   `--gateway-max-per-ip` (16) from an address (an IPv4 address or an IPv6 /64, the client's
   address as the accounts take it, through `--trusted-proxies`); beyond, 4008.
4. **The session.** The first message must be a text `{"session":"<game session>"}`, within 10 s,
   checked as `Authorization: Bearer` is: a game session of an active account, extended by its
   use. The hub answers a text `{"ok":true}` once the socket is ready, or closes with 4001 (no
   message in time, another first message, no such session, an account suspended); a failure of
   its database closes with 1011.
5. **The datagrams.** Then only binary messages: a text one closes with 1003, one larger than
   `--gateway-max-datagram` (1500 bytes) with 1009 (one over 64 KiB fails as it is read, and is
   closed with 1009 too). Each connection has a UDP socket of its own, bound to an ephemeral port
   and connected to the server: each browser has an address of its own, only that server's
   datagrams come back, and those larger than the most are dropped. A new connection has a new
   address: the relay locks a guest to the address of its first packet, so a guest whose
   connection ends asks `POST /v1/hosting/join` again. A send the server refuses (its port not
   open yet) is a datagram lost, as UDP loses it.
6. **Its rate.** At most `--gateway-up-packets` datagrams (2000) and `--gateway-up-bytes` (2 MiB)
   from the browser in a second, past which it closes with 4008: a game sends a few hundred small
   datagrams a second. Nothing caps the server's side, whose chunks come at several MB/s in
   bursts; the datagrams already there go to the browser in one write.
7. **Its end.** No datagram either way for `--gateway-idle-secs` (30 s) closes with 4000 (netcode
   sends a keep-alive both ways every 0.1 s); a browser that stops reading that long is dropped.
   A browser that closes or goes away ends the connection and its socket; when the hub closes,
   it waits 2 s at most for the browser's close. A restart of the hub drops every connection, as
   one of a server would.

| Close code | Why |
|---|---|
| 4000 | no datagram either way for `--gateway-idle-secs` |
| 4001 | no `{"session"}` within 10 s, another first message, or not a session of an active account |
| 4003 | `to` is not a server the gateway reaches |
| 4008 | the gateway full, too many connections from the address, or too many datagrams in a second |
| 1003 | a text message after the session |
| 1009 | a message larger than a datagram |
| 1011 | the hub failed: its database, or `to` that does not resolve |

The gateway logs each connection opened and closed (its `to`, its account, its bytes each way,
why it ended) and each refusal at `debug`, a full gateway and a server it cannot reach at
`warn`. It counts in memory the connections opened and the bytes each way since the hub started
(`Gateway::totals`). Each minute, `metrics_minute` keeps its connections open (`gateway_open`)
and the bytes of the minute both ways (`gateway_bytes`; migration `0040_gateway_metrics.sql`),
and the Machine page tells under "Sent today" what the gateway carried.

In production it needs nothing but `HUB_WEB_ORIGINS` in `compose.yaml`: Caddy passes the
WebSocket upgrade of `hub.rustcraft.dev` on to the hub with its `X-Forwarded-For`, and the
datagrams stay on the machine (from the hub's container to the worlds' published ports through
the gateway of its network, as the probes, and to the relay on its own loopback), so the
firewall opens no new port. A reload of Caddy closes the WebSockets it carries (its
`stream_close_delay`, none by default): the games in browsers reconnect.

### The gateway alone

`rustcraft-web-gateway`, a binary of the hub's crate, runs the same gateway with no database and
no account, to play the browser game against a server on this machine. It expects the same
first message, `{"session": …}`, and takes any session; it reaches only its `--allow` targets,
which `to` names as they are, and takes the pages of this machine on any port by default.

```sh
cd hub
cargo run --bin rustcraft-web-gateway -- --listen 127.0.0.1:8090 --allow 127.0.0.1:8000-8001
# the page opens ws://127.0.0.1:8090/v1/gateway?to=127.0.0.1:8000 (8001: its status port)
```

| Flag | Default |
|---|---|
| `--listen` | `127.0.0.1:8090` |
| `--allow` | (required: comma-separated `ip:port` or `ip:port-port`) |
| `--origins` | `http://localhost:*,http://127.0.0.1:*,http://[::1]:*` |
| `--gateway-…` | the hub's limits and their variables, below |

It logs at `debug` (`RUST_LOG` changes it).

## Realm agent

Hosted worlds run in Docker containers, which only the realm agent (`realm-agent/`, binary
`rustcraft-realm-agent`) creates: it is the one service with `docker.sock`, and the hub asks it
over a Unix socket (mode 0660), so that a hub taken over can start, stop and archive worlds but
not run a container of its choosing. Its configuration (`--config`, `realm-agent.example.toml`)
fixes the image, the limits, the ports and the hub of the worlds (its `base_port` and `slots` must
be the hub's `--realm-base-port` and `--realm-slots`); a request names only the world
(a UUID), its slot (below `slots`), its token and the settings of a new world, which are checked
against the game's names before they reach a command line.

The requests are newline-delimited JSON, a response per line in order (types in
`agent-protocol/`, crate `rustcraft-agent-protocol`):

| Request | Does | Response |
|---|---|---|
| `{"request":"start","realm":…,"slot":n,"token":…,"settings":{…},"kind":…,"game":…}` | creates volume and container `rustcraft-realm-<uuid>` and starts it | `done`; `refused` if it runs |
| `{"request":"stop","realm":…}` | SIGTERM, `stop_grace_seconds` (30) to save, then removes the container; the volume stays | `done` |
| `{"request":"status","realm":…}` | reads the state of the container | `status` with `absent`, `running` or `exited` and its code |
| `{"request":"archive","realm":…}` | stops the world, moves its volume to `rustcraft-realm-<uuid>-archived-<yyyymmddHHMMSS>` (UTC) | `done` |
| `{"request":"purge"}` | removes the archives older than `archive_days` (30), by the time in their name | `purged` with their names |

A malformed or out-of-bounds request gets `{"result":"refused","reason":…}`, a Docker failure
`{"result":"failed","error":…}`.

A world's container runs the configured image as user 10001 with a read-only root filesystem,
`/tmp` on a tmpfs, the world on its volume at `/data`, `cap_drop ALL`, `no-new-privileges`,
`memory` (1536m, no swap), `cpus` (1.5) and `pids` (256), on the Docker network `network`
(`bridge`; never `host`, `none` or `container:…`), its logs rotated (json-file, 3 files of
10 MB). Slot `n` publishes UDP `base_port + 2n` (game) and the next port (status) on
`0.0.0.0` and `::`, to the server's 8000 and 8001. The worlds are IPv4 only for now (the game's
server listens on IPv4, and the game joins over IPv4): on a network without IPv6, the binding on
`::` is Docker's userland proxy, which the host's firewall closes. The command is `--world world --port 8000
--auth hub --hub <hub_url> --public-address <public_host>:<game port> --realm <uuid>
--max-render-distance 12 --max-players 10` and the settings, with the token in
`RUSTCRAFT_REALM_TOKEN`.

A start of `kind` `lobby` or `game` (`hosted`, the default, when it is left out) is a realm of
the official network. It takes no settings, and a game names its `game` (`[a-z][a-z0-9_-]*`, 32
characters at most, not `lobby`). Its container runs with the limits of `[profiles.lobby]` or
`[profiles.game]` (`memory`, `cpus`, `pids`, `max_render_distance`, `max_players`, each falling
back on the hosted worlds' value), has no volume but a tmpfs of 64 MB at `/data`, and its
command ends with `--network-pack <pack> --ephemeral --world-type void`, the pack being `lobby`
for a lobby and the game's id for a game.

Docker cannot rename a volume, so `archive` copies it: it creates the archive volume, named
after the UTC second of the archive, runs a throwaway container of the configured image (`cp
-a`, user 10001, no network, the world's volume read-only, the limits of a world, 15 minutes at
most) and removes the world's volume once the copy has succeeded. The image must therefore have
`cp`, as the game's (Debian) does. Archiving a world that has no volume does nothing; an archive
of the same second is refused. Only `purge` ever removes an archive: a world archived, started
again and archived again keeps both archives, and a copy that fails or is interrupted leaves the
world as it was and a partial archive, which `purge` removes in its time. A copy container left
over by an interrupted archive is removed before the next one.

A start that fails (a port taken, say) removes the container, and the volume if the start
created it. `stop_grace_seconds` is at most 100, below the 120 s after which the agent's Docker
client gives up on a request.

The agent does not pull: `docker pull` the image on the host. As a world takes the image at each
start, a new image upgrades the worlds as they restart.

The test against Docker is ignored by default. It builds a small stand-in image of the server,
uses ports 47310 to 47313 and a random world, and removes all it made:

```sh
cargo test -p rustcraft-realm-agent --test docker -- --ignored
```

## Performance telemetry

The games whose player turned Video → "Send performance data" on, and the servers of the hub,
send what the performance report measures to the hub each minute (the design:
`docs/rfcs/2026-12-03-perf-telemetry-design.md`; the shared types:
`crates/protocol/src/telemetry.rs`; the code: `src/telemetry/`, tables of migration
`0024_telemetry.sql`). A session is one stay in a world; its batches are numbered from 0 and the
first carries its header (build, machine, kind of world, settings).

- `POST /v1/telemetry/installations` registers an anonymous installation: 201 `{"id", "key"}`, 10
  an hour per address (IPv4, or IPv6 /64; 429 beyond). The hub keeps the SHA-256 of the key. The
  other requests of the game carry `X-Rustcraft-Telemetry: <id>:<key>` (401 without a valid one).
- `POST /v1/telemetry/batches`: a `ClientBatch`, JSON with `Content-Encoding: gzip`, 512 KiB at most
  once decompressed (413 `invalid_request` beyond), of the schema the hub reads
  (`TELEMETRY_SCHEMA`, 400 with a message naming both otherwise, as for any batch that does not
  parse), 4 a minute per installation (429 with `Retry-After`). A batch holds 70 seconds, 2
  minutes and 1000 events at most; its numbers fit 32 bits (64 for `started_at_ms` and
  `visible_triangles`), and its session began within the last 31 days or the next one (400
  otherwise). An installation sends 64 MiB of batches, decompressed, a day (UTC; about 8 hours of
  play), then 429 until midnight. The answer is 200 `{"stored":
  true}`, or `false` for a batch already stored (the same session and `seq`): a batch sent again
  after a timeout is stored once. A session belongs to the installation that sent it first (403
  to another). With the game session of a logged-in player (`Authorization: Bearer`), the session
  and the installation are linked to the account; a bearer that is no session is ignored.
- `POST /v1/telemetry/snapshots?session=&t=&reason=`: a full report of the game (the report's
  JSON, gzip), 8 MiB at most as sent, 10 per installation in 24 hours, one at a time and a
  minute apart (429), 4 read and checked at once by the hub (503 after 10 s of waiting, 408 for
  a body that takes over a minute to come), written as `<id>.json.gz` in `--telemetry-dir`
  (`HUB_TELEMETRY_DIR`; without it, 503: the hub takes none). 503 too when the snapshots kept
  would pass 5 GiB. 201 `{"id"}`.
- `DELETE /v1/telemetry/installations/{id}`, with that installation's key: erases everything it
  sent, snapshots' files included, and the installation (204). Deleting an account erases the
  sessions linked to it, and unlinks its installations.
- `POST /v1/telemetry/server-batches`: a `ServerBatch` of a server of the hub, with the token of
  its realm (`Authorization: Realm <token>`) of any kind, hosted or of the network, starting or
  running; the same limits, 4 a minute per realm, but no daily share, and its session began
  within the last 90 days. The hub never stores an IP address.

The seconds (`telemetry_seconds`, `server_telemetry_seconds`, `at` = the session's start + `t`)
are partitioned by day (`<table>_pYYYYMMDD`, UTC): a batch makes the partitions of its days when
they are missing, and a second, minute or event older than 29 days or more than 3 days ahead (a
clock far off) is left out. Every hour, the retention (`telemetry::run_retention`) makes the partitions of the
last 30 days and the next 3, drops the older ones (30 days kept), deletes the minutes, events and
sessions after 90 days, the installations unseen for 90 days with no session left, the
snapshots after 14 days or past 5 GiB in all (the oldest first) and the files of the snapshots'
folder left behind for an hour (no row, or a `.part` never renamed), and sums each finished day into `telemetry_daily` (per day, commit, GPU and kind of session: hours,
sessions, players, median frame, 95th percentile, share of seconds under 30 FPS, hitches per
minute), kept forever: the last 3 days again at each run, for late batches.

The web admin's **Performance** pages read it (admins only, `GET /v1/admin/telemetry/...`,
`src/telemetry/admin.rs`; `?days=` 1 to 90, 14 by default; the charts are uPlot,
`web/admin/src/lib/components/TimeChart.svelte`):

- Overview (`overview`): the totals of the period, each day, and each commit against the one
  played before it on the same GPUs and kinds of world (`src/telemetry/stats.rs`): a commit is
  worse when its frame p95, time under 30 FPS or hitches a minute are over 10 % worse, with half
  an hour played on each side at least. Finished days come from `telemetry_daily`, today live.
- Sessions (`sessions?player=&gpu=&commit=&kind=`, the latest 200) and a session
  (`sessions/{id}`): its timeline (frames, GPU, the server's ticks, hitches, the player's marks,
  its full reports, loading shaded), a click opening its minute (`sessions/{id}/minute?at=`: the
  systems, zones and GPU passes of that minute), its machine and settings, its events.
- Hitches (`culprits`): what made the hitches, ranked by the time they cost past 16.7 ms, over
  all players: hitches, players, sessions, GPUs, the first commit seen, the worst ones, and the
  full reports sent near one.
- Machines (`machines`): each GPU and system in game; "behind" over 20 % of the time under 30 FPS
  or a typical frame slower than 45 FPS.
- Servers (`servers`, `servers/{id}`): the servers' runs, their ticks, slow ticks (over 50 ms)
  and their work, their systems, their mods' hooks.
- A full report (`snapshots/{id}`, its gzip with `Content-Encoding: gzip` to a client that takes
  it) opens in the perf viewer, `tools/perf-viewer/` copied into the image as
  `/admin/perf-viewer/`, at `/admin/perf-viewer/?url=/v1/admin/telemetry/snapshots/<id>` (the
  viewer reads a report of the same site given by `?url=`).

For an agent, `GET /v1/admin/telemetry/digest?since=<RFC 3339>` (the last 24 hours by default;
`src/telemetry/digest.rs`) is the period in English text: how to read it; the verdict against
the period as long before it, on the GPUs and kinds of world both had; the levers in the game
(the causes of the hitches, ranked by the time they took past the 16.7 ms frame over all
players) and on the servers (the work that took most of each tick over 50 ms, ranked by the ms
past 50 times the players online), each with who it hit, the machines, the first build it was
seen in, the worst moments, the full reports near one and where it is in the code; the builds
worse than the one before; the machines left behind; the servers. `GET
/v1/admin/telemetry/export?day=YYYY-MM-DD` (yesterday by default; a day of the last 90 or the next
3, 400 otherwise) streams that day's sessions
(without their account), seconds, minutes and events, of the games and of the servers, as JSON
lines with a `type`.

The Staff and rights page makes read-only tokens for that (`rct_...`, shown once; the hub keeps their
SHA-256 in `telemetry_api_tokens`; `GET`, `POST {"name"}` and `DELETE
/v1/admin/telemetry/tokens[/{id}]`, admins only, audited `telemetry_token_created` and
`telemetry_token_revoked`). With `Authorization: Bearer rct_...` a token reads the telemetry's
GET routes, and nothing else of the hub (401; a revoked token too). `just telemetry-digest
[YYYY-MM-DD]` at the root of the repository prints the digest, everything since that day, with
the token in `RUSTCRAFT_TELEMETRY_TOKEN` from `RUSTCRAFT_HUB` (`https://hub.rustcraft.dev` by
default). The tokens are kept by the backups.

The other pages of the admin show the telemetry where an admin already looks (admins only, the
same `Reader` as the Performance pages; `src/telemetry/bridges.rs`):

- `GET /v1/admin/telemetry/health`: the week's play (`week`: hours, FPS from the typical frame,
  share under 30 FPS) for the hub's band of the Map, and the health of the build (`build`): the
  one the hub runs when it was played half an hour, else the latest that was, with its verdict
  against the commit played before it (`state`: `ok`, `worse`, `too_early`, `no_data`, its
  `changes`) and, when worse, the cause of most of its hitches (`cause`: the culprit, on how many
  of its GPUs). A worse build is a warning of the Map's "Needs attention", and the build in
  service marked worse puts an alert on Performance in the sidebar. `snapshot_budget` is the cap
  of the volume of the full reports, which the Machine page puts beside its size when the probe
  measures `telemetry-snapshots`.
- `GET /v1/admin/telemetry/ticks`: each world that runs (a realm, a lobby, a game) whose server
  sends its telemetry, with the tick p95 of the latest session of its server over its last 10
  minutes; the Official server's slots and Realms show it, warn above 50 ms, with a link to the
  server's page.
- `GET /v1/admin/telemetry/players/<account>`: what a linked account's game sent (`sends`,
  since when, its machines, its median FPS and share under 30 FPS over 7 days, its sessions);
  a player's file shows it as "Their game runs" when it sends. An anonymous installation is
  never linked to anyone.
- `GET /v1/admin/releases` gives `performance`, by deployment: the verdict of the commit it
  brought (the updater's short sha matched with the telemetry's longer one by its start).

To look at the pages without players, `scripts/seed-telemetry.sh` fills a database of the test
Postgres with a week of made-up telemetry (six players, five GPUs, two commits, a cluster of
`portal_image` hitches on the newer one, `collect_ready` slow ticks on the lobby; with
a report's `.json` as its argument its full reports are that report) and prints how to serve it
(copy `tools/perf-viewer/` to `web/admin/build/perf-viewer/` to open them locally).

The nightly backup leaves out the data of the telemetry's tables but `telemetry_installations`
and `telemetry_daily` ("Backups"): a restored hub starts its telemetry empty, the installations'
keys still good.

## Running it locally

You need Postgres 17 (the extension `citext` comes with it). The test database script starts
one in Docker:

```sh
cd hub
export HUB_DATABASE_URL=$(scripts/test-db.sh start)
cargo run -- generate-key signing.key          # a hex seed, mode 0600
openssl rand -hex 32 > ip-secret               # keys the sign-up address hashes
cargo run -- serve --public-url http://127.0.0.1:8080 \
    --signing-key-file signing.key --ip-secret-file ip-secret
curl http://127.0.0.1:8080/.well-known/rustcraft-hub
```

`*.key`, `ip-secret` and `secrets/` in `hub/` are git-ignored: keep secrets there and nowhere else.

Migrations (`migrations/`) are applied at start. Every option has an environment variable:

| Flag | Variable | Default |
|---|---|---|
| `--listen` | `HUB_LISTEN` | `127.0.0.1:8080` |
| `--database-url` | `HUB_DATABASE_URL` | |
| `--database-url-file` | `HUB_DATABASE_URL_FILE` | (a file holding the URL, instead of the flag) |
| `--public-url` | `HUB_PUBLIC_URL` | |
| `--signing-key-file` | `HUB_SIGNING_KEY_FILE` | |
| `--ip-secret-file` | `HUB_IP_SECRET_FILE` | |
| `--name` | `HUB_NAME` | `Rustcraft` |
| `--trusted-proxies` | `HUB_TRUSTED_PROXIES` | `127.0.0.1/32,::1/128` (peers whose `X-Forwarded-For` is believed) |
| `--trusted-ranges` | `HUB_TRUSTED_RANGES` | (none; comma-separated CIDRs allowed 60 sign-ups an hour per address) |
| `--realm-host` | `HUB_REALM_HOST` | `play.rustcraft.dev` (where players join hosted worlds) |
| `--realm-probe-host` | `HUB_REALM_PROBE_HOST` | `--realm-host` (where the hub probes the worlds' status ports) |
| `--realm-base-port` | `HUB_REALM_BASE_PORT` | `25000` (the agent's `base_port`) |
| `--realm-slots` | `HUB_REALM_SLOTS` | `20` (the agent's `slots`) |
| `--max-running` | `HUB_MAX_RUNNING` | `3` (hosted worlds running at once) |
| `--network-max-running` | `HUB_NETWORK_MAX_RUNNING` | `13` (realms of the official network running at once, besides) |
| `--network-lobby-players` | `HUB_NETWORK_LOBBY_PLAYERS` | `40` (the players of a lobby: the agent's `[profiles.lobby]` `max_players`) |
| `--network-config` | `HUB_NETWORK_CONFIG` | the first version of the network's configuration, when the database has none; `network.example.toml`, built in, when not given |
| `--agent-socket` | `HUB_AGENT_SOCKET` | `/run/realm-agent/agent.sock` |
| `--admin-dir` | `HUB_ADMIN_DIR` | (none: no web admin; the built `web/admin`, served under `/admin/`) |
| `--update-dir` | `HUB_UPDATE_DIR` | (none: the hub does not update itself; the folder shared with its updater) |
| `--probe-socket` | `HUB_PROBE_SOCKET` | (none: no probe; the socket of the machine's probe, "The machine's probe") |
| `--status-origins` | `HUB_STATUS_ORIGINS` | `https://rustcraft.dev` (comma-separated: the pages that may read `GET /v1/status`) |
| `--relay-public` | `HUB_RELAY_PUBLIC` | (none: no relay; `host:port` where players reach it, "Friends' worlds") |
| `--relay-port` | `HUB_RELAY_PORT` | `24000` (the UDP port the relay listens on, on `0.0.0.0`) |
| `--relay-max-sessions` | `HUB_RELAY_MAX_SESSIONS` | `50` (sessions of the relay at once) |
| `--telemetry-dir` | `HUB_TELEMETRY_DIR` | (none: no snapshot taken; the folder of the telemetry's snapshots, "Performance telemetry") |
| `--web-origins` | `HUB_WEB_ORIGINS` | `https://rustcraft.dev` (comma-separated: the pages of the browser game, "The browser game") |
| `--gateway-allow` | `HUB_GATEWAY_ALLOW` | (none; comma-separated `ip:port` or `ip:port-port` the gateway also reaches, for local tests) |
| `--gateway-max-connections` | `HUB_GATEWAY_MAX_CONNECTIONS` | `500` (connections of the gateway at once) |
| `--gateway-max-per-ip` | `HUB_GATEWAY_MAX_PER_IP` | `16` (connections of the gateway at once from an address) |
| `--gateway-max-datagram` | `HUB_GATEWAY_MAX_DATAGRAM` | `1500` (the largest datagram it carries, in bytes) |
| `--gateway-idle-secs` | `HUB_GATEWAY_IDLE_SECS` | `30` (a connection without a datagram either way that long closes) |
| `--gateway-up-packets` | `HUB_GATEWAY_UP_PACKETS` | `2000` (datagrams a browser sends in a second at most) |
| `--gateway-up-bytes` | `HUB_GATEWAY_UP_BYTES` | `2097152` (bytes a browser sends in a second at most) |

## Deploy

The hub runs with Docker Compose (`hub/compose.yaml`): a `postgres:17` service on an internal
network with a named volume, the hub, published on `127.0.0.1:8080` only, for Caddy, and the
realm agent. All restart unless stopped; the hub waits for the database to be healthy. The
images are built from the repository root (`hub/Dockerfile`, targets `hub` and `realm-agent`,
distroless images).

The realm agent has no network (`network_mode: none`), a read-only root filesystem and no
capability; it mounts `/var/run/docker.sock` and shares its socket with the hub in the
`agent-socket` volume (`/run/realm-agent/agent.sock`). It runs as root with the group 65532:
root because the host's `docker.sock` is `root:docker 0660` and the gid of `docker` differs from
one host to the next (holding that socket is as good as root anyway), and the group 65532 is the
hub's (`nonroot`), which the agent's socket gets, so that the hub can connect.

The steps below are those of the production machine: Debian 13, Docker with Compose, 4 cores,
7.8 GB of memory and no swap, UFW allowing only 22, 80 and 443, and Caddy from apt serving
`rustcraft.dev` from `/etc/caddy/Caddyfile`. Run them as root, in order.

### 1. DNS

Four records, on Cloudflare, all **DNS only** (grey cloud):

| Name | Type | Value |
|---|---|---|
| `hub.rustcraft.dev` | A, AAAA | the machine's IPv4 and IPv6 addresses |
| `play.rustcraft.dev` | A, AAAA | the same |

Hosted worlds and game servers are IPv4 only for now (dual-stack is future work): the game
resolves `play` to its IPv4 address alone, and its AAAA record is unused until then.

`play` cannot be proxied: the worlds speak UDP, which Cloudflare's proxy does not carry. `hub`
could be, as Caddy serves it like the site, but then every request would reach Caddy from a
Cloudflare address, and the hub's limits per address (sign-ups, failed logins) would need
Caddy to be told Cloudflare's ranges (`trusted_proxies` in its `servers` options) to see the
player's. DNS only keeps Cloudflare out of the authentication path, and the client's address is
the one Caddy sees. (Caddy sets `X-Forwarded-For` itself, discarding any the client sent, as no proxy
is trusted on the way; the hub believes the last address of it.)

### 2. Get the code

Either from the public repository, once the branch is published there:

```sh
git clone --branch feat/hub https://github.com/rustcraft-dev/rustcraft /srv/rustcraft-hub
```

or, while it is only on a local checkout, by pushing it over SSH into a repository that updates
its working tree. On the machine:

```sh
git init /srv/rustcraft-hub
git -C /srv/rustcraft-hub config receive.denyCurrentBranch updateInstead
```

then, from the local checkout, and on the machine again:

```sh
git push root@<machine>:/srv/rustcraft-hub feat/hub     # locally
git -C /srv/rustcraft-hub checkout feat/hub             # on the machine
```

The rest runs in `/srv/rustcraft-hub`. Updating is another `git push` (the working tree
follows it as long as nothing is edited on the machine) or a `git pull`.

### 3. The image of the worlds

The agent never pulls an image: it runs the one named in its configuration, which must be on the
machine. Build the game's server from this checkout (the first build is long, about the time of
a release build of the game with 4 cores; nothing else needs to run meanwhile):

```sh
cd /srv/rustcraft-hub
docker build -t rustcraft-server:hub .
```

A machine with 8 GB of memory and no swap cannot build it: one rustc takes 5 GB and is killed.
Give it a swap file and build with 2 jobs, as the updater does (step 13):

```sh
docker build --build-arg CARGO_BUILD_JOBS=2 -t rustcraft-server:hub .
```

or build the images on another machine from the same commit, then copy them over SSH. In step 7,
run `docker compose up -d` without `--build`:

```sh
# on the build machine, in the checkout
docker build -t rustcraft-server:hub .
(cd hub && docker compose build hub realm-agent)
docker save rustcraft-server:hub rustcraft-hub rustcraft-realm-agent | gzip -1 \
  | ssh root@vps 'gunzip | docker load'
```

### 4. The worlds' network

Worlds run on a Docker network of their own, where containers cannot talk to one another
(`enable_icc=false`): a world reaches the internet, but not the other worlds, and the hub's
containers are on other networks.
Compose does not make it (nothing it starts is on it), so it is made once. Check that the
subnet is free first (`docker network ls`, `ip route`); the hub's own is `172.30.80.0/24`. The
network is IPv4 only, as the worlds are for now.

```sh
docker network create --driver bridge \
    --subnet 172.30.81.0/24 \
    --opt com.docker.network.bridge.enable_icc=false \
    rustcraft-realms
```

A `rustcraft-realms` made with `--ipv6` by an earlier version of this guide is made again IPv4
only, while no world runs: `docker network rm rustcraft-realms`, then the command above. The
`accept_ra` file that version wrote (`/etc/sysctl.d/60-rustcraft-accept-ra.conf`) can stay.

### 5. The agent's configuration

`realm-agent.toml` (git-ignored, mounted by Compose) starts from the example. The edits: the
image of step 3, the network of step 4 and one CPU per world. Three worlds run at once
(`HUB_MAX_RUNNING`, in `compose.yaml`), each with 1.5 GiB of memory (no swap, so 4.5 GiB at most)
and 1 CPU (3 of the 4), which leaves 3 GiB and a core for Postgres, the hub, Caddy and the
machine; the official network's realms, 4 at most of 512 MB and a core (its profiles, already
in the example), come besides ("Official network"). `public_host`, `base_port` and `slots` are
already those of the hub's
`HUB_REALM_HOST` (`play.rustcraft.dev`), `--realm-base-port` and `--realm-slots`.

```sh
cd /srv/rustcraft-hub/hub
cp realm-agent.example.toml realm-agent.toml
sed -i -e 's|^image = .*|image = "rustcraft-server:hub"|' \
       -e 's|^cpus = .*|cpus = 1.0|' \
       -e 's|^network = .*|network = "rustcraft-realms"|' realm-agent.toml
grep -E '^(image|public_host|memory|cpus|network|base_port|slots) ' realm-agent.toml
```

### 6. The secrets

`secrets.example/README.txt` lists them. Build the hub image first, which makes the signing key:

```sh
cd /srv/rustcraft-hub/hub
docker compose build hub
umask 077
mkdir secrets && chmod 700 secrets && cd secrets
openssl rand -hex 24 > db_password
printf 'postgres://hub:%s@db:5432/hub\n' "$(cat db_password)" > database_url
openssl rand -hex 32 > ip-secret
docker run --rm --user "$(id -u)" --entrypoint rustcraft-hub -v "$PWD:/out" \
    rustcraft-hub generate-key /out/signing.key
cd .. && chmod 444 secrets/*
```

Compose mounts each secret file as it is: its `uid`, `gid` and `mode` options are ignored outside
Swarm, so the hub (uid 65532) can read a file only if it is world-readable. The `0700` folder
keeps the other users of the machine away from the files; do not loosen it. **Copy
`secrets/signing.key` somewhere safe, off the machine**: a hub with another key has to be
announced again to every game server.

### 7. Start it

```sh
cd /srv/rustcraft-hub/hub
docker compose up -d --build
docker compose ps
docker compose logs realm-agent hub | tail
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS http://127.0.0.1:8080/.well-known/rustcraft-hub
```

`realm-agent` logs "the realm agent is up"; the three services are `running` and `db` `healthy`.
Behind Docker's port publishing the hub does not see Caddy as `127.0.0.1`: every connection comes
from the gateway of the Compose network the port is published on. `compose.yaml` therefore pins
that network to `172.30.80.0/24` and sets `HUB_TRUSTED_PROXIES: 172.30.80.1/32`; change both
together if the subnet clashes with yours. Without this every player would share one sign-up
limit. The same gateway is `HUB_REALM_PROBE_HOST`, where the hub probes the worlds. `HUB_PORT`
changes the published port, for a machine where 8080 is taken.

### 8. Caddy

```sh
cat >> /etc/caddy/Caddyfile <<'CADDY'

hub.rustcraft.dev {
    header Strict-Transport-Security "max-age=31536000"
    # The status of the hub's updates is the updater's file (step 13), which stays readable
    # while the hub restarts
    @update_status {
        method GET HEAD
        path /v1/update
    }
    handle @update_status {
        root * /var/lib/rustcraft-update
        rewrite * /status.json
        header Cache-Control no-store
        # The browser game reads it too, from rustcraft.dev; the hub answers its preflight
        # with the CORS of the game's routes
        header Access-Control-Allow-Origin https://rustcraft.dev
        file_server
    }
    handle {
        # While an update restarts the hub, its requests wait for the new one (up to 20 s)
        # rather than fail with a 502
        reverse_proxy 127.0.0.1:8080 {
            lb_try_duration 20s
            lb_try_interval 250ms
        }
    }
}
CADDY
caddy validate --config /etc/caddy/Caddyfile
systemctl reload caddy
curl -fsS https://hub.rustcraft.dev/.well-known/rustcraft-hub
```

Caddy tries the hub again every 250 ms while it cannot connect to it, which is the case while
Compose recreates its container, for any request; a `GET` is tried again too when the
connection broke before the answer, as when Docker's proxy takes a connection the hub no longer
or not yet listens for. The hub binds its port before anything else at its start, and ends the
requests under way at `docker stop` (`init: true` in `compose.yaml` hands it the SIGTERM), so
both are short.

Caddy gets the certificate of `hub.rustcraft.dev` by itself once the DNS record is there.
The block of `rustcraft.dev`, the site with the browser game at `/play/`, is in
`web/play/README.md`, "Deploy".
`Strict-Transport-Security` makes browsers that have seen the hub never reach it over plain
HTTP again, where a network could serve them a fake web admin login.

### 9. The firewall

UFW does not see the ports Docker publishes: Docker's NAT rules take the packets before UFW's, so
a published port is open to the internet whatever UFW says. Only the worlds' ports must be
(UDP 25000 to 25039: slot `n` has the game on `25000 + 2n` and its status on the next one),
and the hub's relay (UDP 24000, "Friends' worlds").
`deploy/systemd/rustcraft-docker-firewall.sh` puts the rest of the policy in Docker's `DOCKER-USER`
chain: for what comes in on the WAN interface, it lets through the replies
of connections (`ESTABLISHED,RELATED`, so the containers' own traffic out and back works),
the UDP packets that were addressed to a port from 25000 to 25039 or to 24000 (`RELAY_PORTS`
in the unit; empty for none), and drops every other new
connection to a container. The ports are matched with `--ctorigdstport`, the destination before
NAT: in `DOCKER-USER` a `--dport` rule would see the container's port (8000, 8001), not the
published one. The systemd unit makes the rules again at each boot and each time Docker
restarts. (Between Docker starting and the unit running, a moment, the rules are not yet
there.) It writes the same rules for IPv6, where they guard a Docker network with IPv6 if one is
ever made; the worlds' network has none, and IPv6 packets to the worlds' ports reach Docker's
userland proxy through the host's `INPUT` chain, where UFW refuses them.

```sh
cd /srv/rustcraft-hub/hub
ip -br link show eth0            # the WAN interface; if it is not eth0, `systemctl edit` the unit
install -m 755 ../deploy/systemd/rustcraft-docker-firewall.sh /usr/local/sbin/
install -m 644 ../deploy/systemd/rustcraft-docker-firewall.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now rustcraft-docker-firewall.service
iptables -S DOCKER-USER; iptables -S RUSTCRAFT-WAN
ip6tables -S DOCKER-USER; ip6tables -S RUSTCRAFT-WAN
```

`DOCKER-USER` must start with `-A DOCKER-USER -i eth0 -j RUSTCRAFT-WAN`; `ip6tables` may have no
`DOCKER-USER` chain, which the script says and skips.

To remove the rules, `systemctl disable --now rustcraft-docker-firewall.service`: its stop
undoes the jump and empties the chain. `systemctl enable --now` puts them back.

### 10. The first accounts

There is no sign-up on the command line: make the account in the game (Account dialog, from the
name button of the main menu, with `--hub` left to its default), keep its recovery code, then
give it its roles. Administration runs in a one-off container with the same secrets:

```sh
cd /srv/rustcraft-hub/hub
docker compose run --rm --entrypoint rustcraft-hub hub admin users
docker compose run --rm --entrypoint rustcraft-hub hub admin grant <username> admin
docker compose run --rm --entrypoint rustcraft-hub hub admin grant <username> host --realms 2
```

The other commands are in "Certificates and administration".

### 11. Smoke checks

From your own computer, not the machine:

```sh
curl -fsS https://hub.rustcraft.dev/.well-known/rustcraft-hub      # the hub's document
curl -m 5 http://<ipv4 of the machine>:8080/healthz                 # must time out or be refused
```

Then, as the account of step 10, create a realm in the Realms tab and join it: the first
start can take a minute, and the tab says when the world is `running`. **Do not announce hosted
worlds before a world has reached `running` in the tab**: a world the hub cannot probe is
`failed` after 60 s. Meanwhile, on the machine, probe the world from inside the hub's container
(its network namespace, the way the hub does it: to the gateway of its network), and the world
is in slot 0, so on 25000 and 25001, if it is the first:

```sh
docker ps --format '{{.Names}}\t{{.Status}}\t{{.Ports}}'   # rustcraft-realm-<uuid>, 25000-25001/udp
cd /srv/rustcraft-hub/hub
nsenter -n -t "$(docker inspect -f '{{.State.Pid}}' "$(docker compose ps -q hub)")" \
    ../deploy/systemd/probe-status.sh 172.30.80.1 25001     # 0 of 10 players
```

and from your computer (copy `deploy/systemd/probe-status.sh` there), the way the players reach it:

```sh
probe-status.sh play.rustcraft.dev 25001
```

Each answers with its players and fails after 3 s without a reply (the script needs `python3`:
`apt install python3` if the machine or your computer has none). Last, the network of the worlds:

```sh
docker network inspect rustcraft-realms --format '{{.Options}}'   # map[com.docker.network.bridge.enable_icc:false]
```

### 12. Backups

A dump of the database each night, the last 7 kept (it holds password hashes: the folder is
private), and the signing key, copied once as step 6 says. `deploy/systemd/rustcraft-backup.sh` writes
`hub-YYYY-MM-DD.dump` (`pg_dump -Fc`, compressed) in `/var/backups/rustcraft-hub`, aside then
renamed, and removes the older ones; `rustcraft-backup.timer` starts it at 03:17 (a night missed
while the machine was off runs at its next boot). The updater's `hub-before-update.dump` beside
them is not counted. The machine's probe lists them on the Machine page, and the Map warns
when the last is more than 36 hours old. The data of the performance telemetry is left out
(`--exclude-table-data`), but the installations and the daily rollup: it would make the dumps
large, and is worth less than their size; the snapshots' volume, `telemetry-snapshots`, is not
copied either.

```sh
cd /srv/rustcraft-hub/hub
install -d -m 700 /var/backups/rustcraft-hub
install -m 755 ../deploy/systemd/rustcraft-backup.sh /usr/local/sbin/
install -m 644 ../deploy/systemd/rustcraft-backup.service ../deploy/systemd/rustcraft-backup.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now rustcraft-backup.timer
systemctl start rustcraft-backup.service        # one now, to check
journalctl -u rustcraft-backup -n 5             # rustcraft-backup: wrote /var/backups/rustcraft-hub/hub-….dump
ls -l /var/backups/rustcraft-hub
```

A machine that had the cron job of an earlier version of this guide removes it:
`rm /etc/cron.d/rustcraft-hub-backup` (its dumps, kept 14 days, are then removed with the others
past the 7 newest). `/etc/default/rustcraft-backup` may set `KEEP`, `REPO` or `BACKUPS`.

To restore one, with the hub stopped (the accounts and changes made since the dump are lost):

```sh
cd /srv/rustcraft-hub/hub
docker compose stop hub
docker compose exec -T db pg_restore -U hub -d hub --clean --if-exists < /var/backups/rustcraft-hub/hub-2026-11-25.dump
docker compose start hub
```

To try a dump without touching the hub, restore it into a database of its own and look:

```sh
docker compose exec -T db createdb -U hub restore_check
docker compose exec -T db pg_restore -U hub -d restore_check < /var/backups/rustcraft-hub/hub-2026-11-25.dump
docker compose exec -T db psql -U hub -d restore_check -c 'SELECT count(*) FROM accounts'
docker compose exec -T db dropdb -U hub restore_check
```

The worlds themselves are in Docker volumes (`rustcraft-realm-<uuid>`, archived ones suffixed
`-archived-<date>`), which the hub's dump does not hold: copy them with `docker run --rm -v
<volume>:/data:ro -v "$PWD:/out" debian:bookworm-slim tar czf /out/<volume>.tar.gz -C /data .`.

### 13. Updates from the game

An admin whose game is newer than the hub is offered **Update the Hub** on the card that says a
hosted world runs another version. The game asks the hub (`POST /v1/update`, `admin` role), and
the hub, which sees neither Docker nor the checkout, leaves a request file in
`/var/lib/rustcraft-update/request/`. systemd sees it (`rustcraft-update.path`) and runs
`deploy/systemd/rustcraft-update.sh` as root:

1. `fetching`: `git fetch` and a fast-forward of `/srv/rustcraft-hub` to `origin/main`. When the
   images are already those of that commit, it ends there.
2. `building`: the images of the worlds, the hub and the agent, tagged `:next`, with 2 jobs,
   while the hub and the worlds keep running: players join and play as usual meanwhile.
3. `saving_worlds`: the running worlds are stopped (their servers save on SIGTERM). From this
   step to the end the hub starts none (503 `updating`), so that none runs the old image under
   the new hub.
4. `restarting`: a dump of the database (`/var/backups/rustcraft-hub/hub-before-update.dump`)
   when the update brings migrations, the current images are tagged `:previous` and the `:next`
   ones take their names, and Compose restarts the hub and the agent.
5. `checking`: the hub must answer `/healthz` within 2 minutes.

The official server is closed from step 3 to the end only: a few seconds, plus about 7 for the
dump when there are migrations; it was closed for the whole build (6 to 8 minutes) when the
worlds stopped first. Meanwhile the game asks the hub again rather than shows an error, and
Caddy holds the requests that come while the hub is down (step 8). A rollback closes it for its
whole run (`rolling_back`, `checking`).

An update that changes none of the files the hub and the agent are built from or run with
(`HUB_PATHS` in the script: `hub/` but for its tests, scripts, probe, examples and `deploy/`,
`crates/protocol`, `crates/habitants`, `tools/perf-viewer`, the root manifest, `.cargo/` and
`rust-toolchain.toml`), since the commit of the hub's image (its label
`dev.rustcraft.hub-commit`, or `built` for an image without one), closes nothing: step 2 builds
the image of the worlds alone and makes it the current one, and the update ends there. The hub
and the running worlds go on; each world ends on the image it started with (10 minutes after
its last player) and the next ones start on the new one. Its `PROTOCOL_ID` is the same (it is in
`crates/protocol`), so the players' games join both. A rollback of it trades the worlds' image
back and leaves the hub running as well. `rustcraft-update.sh --hub-files <commit>` prints the
hub's files an update to `<commit>` would change (exit 1 if none). The web admin shows the
commit of the last update (`built`) as the one the machine runs, the hub's own being older after
such updates.

Any failure goes back: before step 4 only the checkout changed, and it is reset; after, the
`:previous` images take their names again, the dump is restored if the update brought
migrations, and the hub restarts on them. The game follows the steps in
`/var/lib/rustcraft-update/status.json` (`GET /v1/update`, which Caddy serves from the file, step
8), with the last 30 lines of the log. The status also tells, for the web admin's Releases page,
the kind of request (`kind`: `update` or `rollback`), the `PROTOCOL_ID` of the checkout before
and after the fetch (`from_protocol`, `to_protocol`), whether a failed update had switched to the
new images and put the old ones back (`reverted`), and when each step started and ended
(`steps`, `[{"step", "started_at", "finished_at"}]`, the last one without an end; the hub ends it
at `finished_at`). Readers of the older status ignore them; the whole log is `update.log` beside it. Once done, the
updater installs its own new version, if the update brought one. The worlds start on the new
image at their next start.

The first build is long with 2 jobs; the next ones reuse the cache of the dependencies. Building needs memory the machine lacks, beside the worlds that run meanwhile: a swap file of 8 GB, used only when
memory runs out. The agent gives the worlds' containers no swap ("Realm agent"), so the build is
what swaps, never a world.

```sh
fallocate -l 8G /swapfile && chmod 600 /swapfile && mkswap /swapfile && swapon /swapfile
echo '/swapfile none swap sw 0 0' >> /etc/fstab
echo 'vm.swappiness = 10' > /etc/sysctl.d/60-rustcraft-swap.conf && sysctl --system
```

Then the updater, its folder (the hub, uid 65532, writes only to `request/`) and its units:

```sh
cd /srv/rustcraft-hub/hub
install -d -m 755 /var/lib/rustcraft-update
install -d -m 700 -o 65532 -g 65532 /var/lib/rustcraft-update/request
echo '{"state":"idle","log":[]}' > /var/lib/rustcraft-update/status.json
git -C /srv/rustcraft-hub rev-parse HEAD > /var/lib/rustcraft-update/built   # the running images' commit
install -m 755 ../deploy/systemd/rustcraft-update.sh /usr/local/sbin/
install -m 644 ../deploy/systemd/rustcraft-update.path ../deploy/systemd/rustcraft-update.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now rustcraft-update.path
docker compose up -d hub          # mounts the folder, with HUB_UPDATE_DIR
curl -fsS https://hub.rustcraft.dev/v1/update
```

`/etc/default/rustcraft-update` may set `JOBS`, `BRANCH`, `REPO` (the script's header lists
them).

The web admin's Releases page asks for the same update (**Deploy main**), and for a **rollback**:
the hub leaves `request/rollback`, which `rustcraft-update.path` watches too, and the updater
trades the `:previous` images for the current ones (`rolling_back`), restarts the hub and the
agent on them, and checks the hub answers (`checking`); a failure trades them back. The
database is left as it is: a migration the newer version applied stays, so roll back only to a
version that works with it, or restore a dump as in step 12. Each update writes the commit of
the images it keeps as `:previous` to `/var/lib/rustcraft-update/previous` (and of the running
ones to `built`); a rollback trades the two files as well, so a second one goes forward again,
and the next update rebuilds `main`. There is nothing to roll back to before the first update
made with this version of the updater. An update by hand is the same request: `echo '{"id":"0000000000000000"}' >
/var/lib/rustcraft-update/request/update`, then `journalctl -fu rustcraft-update`.
Without the `built` file, the next update builds even when the commit has not changed.

### 13b. Automatic updates

The machine can deploy `main` on its own, with the updater of step 13: `rustcraft-autoupdate.timer`
runs `deploy/systemd/rustcraft-autoupdate.sh` every 5 minutes, which leaves the same request as Update the
Hub, naming the commit to deploy (`{"id":…,"commit":…}`); the updater fast-forwards the checkout to
that commit, which must be one of `main`'s, and goes on as for any update. The Releases page lists
these updates, asked by no one. Nothing is opened to GitHub, and GitHub holds no key of the
machine: the machine asks (`git fetch`, and GitHub's public API for the CI's results, 4 requests
a run at most, only when there is something to deploy).

It asks for an update when all of these hold, and says why not otherwise:

- `main` changes, since the commit of the running images (`built`), something the machine runs:
  the server, `shared`, `crates/protocol`, `crates/modapi`, `crates/minigame-kit`,
  `crates/habitants`, the packs
  (`assets/content`, `games`), `tools/dev/build-mods.sh`, the `Dockerfile`s and
  `.dockerignore`, the workspace's manifests and lock, `.cargo/`, `rust-toolchain.toml`, `hub/`
  and `tools/perf-viewer/`; not their tests, nor the Markdown, `hub/probe`, `hub/scripts`, the
  examples of configuration, nor the units of `deploy/` installed by hand. A push of the client,
  the docs, the wiki or the goldens alone deploys nothing. `VPS_PATHS` in the script lists them;
  `rustcraft-autoupdate.sh --paths A B` prints the files of `A..B` that would deploy;
- the commit is that of the newest run of the CI on `main` that ended, and the CI passed on what
  the machine runs: the jobs `fmt` and `clippy`, and the steps of `shared-server` up to the
  server's integration tests (`CI_STEPS`), the client's jobs left aside; and the newest run of Hub and of Docker Image at
  or before that commit succeeded (when newer than `built`);
- no update failed on that commit or a newer one, and no rollback left it
  (`autoupdate.rejected`): after a failed update or a rollback, the machine waits for a newer
  commit, or an update asked by hand;
- the updater is not running, and no request waits for it;
- no world runs, when the update restarts the hub: it stops them, so it waits for them to stop
  (10 minutes after their last player), for at most `AUTO_MAX_DEFER_HOURS` (6; 0 waits forever),
  then goes on (they save as they stop). An update that leaves the hub running (step 13, asked
  of the updater with `--hub-files`) goes at once, worlds or not (`seamless` in the log).

Each decision is written once to `/var/lib/rustcraft-update/autoupdate.log` (date, event, commit,
details: `requested`, then `done` or `failed` with the update's duration, `deferred`, `ci-red`,
`rejected`, `paused`…) and to the journal (`journalctl -u rustcraft-autoupdate`). The whole log
of an update stays `update.log`.

Install it (step 13 done, the updater of this version installed first, which knows `"commit"`):

```sh
cd /srv/rustcraft-hub/hub
install -m 755 ../deploy/systemd/rustcraft-update.sh ../deploy/systemd/rustcraft-autoupdate.sh /usr/local/sbin/
install -m 644 ../deploy/systemd/rustcraft-autoupdate.service ../deploy/systemd/rustcraft-autoupdate.timer /etc/systemd/system/
systemctl daemon-reload
rustcraft-autoupdate.sh --dry-run        # what it would do, writing nothing
systemctl enable --now rustcraft-autoupdate.timer
```

Once installed, each update installs the new version of the script, as it does its own.

Pause it with `touch /var/lib/rustcraft-update/autoupdate.paused` (the log says since when) and
resume with `rm` of that file; or `systemctl disable --now rustcraft-autoupdate.timer`. An
update from the game or the web admin works either way. To deploy again a commit
`autoupdate.rejected` holds, remove its line, or ask for the update by hand.

### 14. The machine's probe

`rustcraft-probe` (`hub/probe`) tells the web admin's Machine page how the machine is, and reads
only: the containers of the project (`rustcraft-hub-*`, `rustcraft-realm-*`: state, since when,
image, memory) and the last lines of their logs, the disk of Docker's data, memory, load and
uptime, the HTTP state of `rustcraft.dev`, `wiki.rustcraft.dev` and the hub's `/healthz` (asked
every minute), the dumps of step 12 and the sizes of the volumes. It runs no command and starts,
stops or changes nothing: it reads Docker's API with GETs, `/proc` and the backups folder, and
refuses any container name outside the project.

It runs on the machine under systemd (`deploy/systemd/rustcraft-probe.service`), as root for Docker's
socket and the private backups folder, but with no capability, a read-only system and the rest
of systemd's sandbox. Its folder `/run/rustcraft-probe` (root, group 65532, the hub's, 0750) and
its socket `probe.sock` (0660) are kept across its restarts; `compose.yaml` mounts the folder in
the hub (read only) and sets `HUB_PROBE_SOCKET`. The probe serves `GET /v1/overview`, `GET
/v1/volumes` and `GET /v1/logs/<container>?tail=&level=&q=` on that socket only.

Its binary comes from the Dockerfile (no Rust on the machine), then the unit:

```sh
cd /srv/rustcraft-hub
docker build --file hub/Dockerfile --target probe --output type=local,dest=/tmp/probe .
install -m 755 /tmp/probe/rustcraft-probe /usr/local/bin/ && rm -r /tmp/probe
# the unit runs in the group of the hub's container (65532), which systemd must find by name
getent group 65532 || groupadd --system --gid 65532 rustcraft-probe
install -m 644 deploy/systemd/rustcraft-probe.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now rustcraft-probe.service
ls -l /run/rustcraft-probe/                     # srw-rw---- root 65532 probe.sock
curl -s --unix-socket /run/rustcraft-probe/probe.sock http://probe/v1/overview | head -c 300
cd hub && docker compose up -d hub              # mounts the folder, with HUB_PROBE_SOCKET
```

Without it the Machine page says "Probe not installed" and the rest works. Should the hub start
before the probe, Docker makes `/run/rustcraft-probe` empty and the probe takes it as its own
folder; a probe started after a reboot is seen by the hub as soon as its socket is there.
`/etc/default/rustcraft-probe` may set `PROBE_SITES` (comma-separated), `PROBE_BACKUPS` or
`PROBE_DISK` (`rustcraft-probe --help`). The updater does not update the probe: build and
install it again after a change of `hub/probe`.

### Update and roll back by hand

```sh
cd /srv/rustcraft-hub
docker compose -f hub/compose.yaml exec -T db pg_dump -U hub -Fc hub > ~/hub-before-update.dump
git rev-parse HEAD > ~/hub-before-update.sha
git pull --ff-only origin feat/hub            # or, from the local checkout: git push root@<machine>:/srv/rustcraft-hub feat/hub
cd hub && docker compose run --rm --entrypoint rustcraft-hub hub admin realms   # which worlds run
```

Building the game image takes most of the memory of a machine with no swap, and a world may be
started meanwhile, so do it only when the update changes the game's server and no world is
running (the Dockerfile has no knob to cap the build's parallelism):

```sh
cd /srv/rustcraft-hub && docker build -t rustcraft-server:hub .
cd hub && docker compose up -d --build
```

Migrations are applied at start. The worlds take their image at each start: a running world keeps
the old one until it stops (10 minutes at 0 players, or from the game), and the next start runs
the new one.

To roll back, check out the previous commit and rebuild both images:

```sh
cd /srv/rustcraft-hub && git checkout "$(cat ~/hub-before-update.sha)"
docker build -t rustcraft-server:hub .
cd hub && docker compose up -d --build
```

A migration is not undone by this. If the update applied one the old hub cannot work with, also
restore the dump taken before the update (as in step 12; the accounts made since are lost), and
`git checkout feat/hub` again once fixed (with a push as in step 2, `git checkout feat/hub`
follows the branch back).

`HUB_PUBLIC_URL`, `HUB_NAME` and `HUB_TRUSTED_RANGES` are set in the `environment` of `hub` in
`compose.yaml`.

## Testing

Tests that touch the database clone a migrated template into a database of their own in the
Postgres that `HUB_TEST_DATABASE_URL` names, and drop the clone at the end. The template is
reused across binaries for the same database role and migration checksums. Stopping the
throwaway Postgres removes its templates along with the other test data.

```sh
cd hub
export HUB_TEST_DATABASE_URL=$(scripts/test-db.sh start)   # postgres:17 on 127.0.0.1:55432
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/test-db.sh stop
```

Queries are plain `sqlx::query` calls checked at run time, so building needs no database.
