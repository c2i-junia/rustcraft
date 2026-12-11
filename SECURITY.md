# Security policy

Rustcraft has an online service, the **hub** (`hub/`, `https://hub.rustcraft.dev` by default): it
holds the accounts, their passwords and sessions, the friends lists, the Realms and the telemetry
players choose to send. The game servers check the players' identity with it, and run mods as
WebAssembly components in a sandbox. A flaw in any of them can harm players: please report it in
private.

## Reporting a vulnerability

**Do not open a public issue, a pull request or a discussion for a vulnerability.**

Report it through GitHub's private vulnerability reporting:
[Report a vulnerability](https://github.com/rustcraft-dev/rustcraft/security/advisories/new) (the
"Security" tab of the repository, then "Report a vulnerability"). Only the maintainers see the
report.

Please include:

- what is affected: the hub, the game server, the client, a mod or the mod sandbox, the web admin,
  the website or the wiki;
- the version or the commit, and whether the official hub or a hub of your own is concerned;
- the steps to reproduce, or a proof of concept;
- what an attacker gains: reading or changing accounts, running code, crashing a server, joining
  under someone else's name...

Do not test against the accounts or the worlds of other players, and do not run anything against
the official hub that could degrade it: a hub of your own (`hub/README.md`) reproduces the same
code.

## What to expect

The maintainers are volunteers. We acknowledge a report as soon as we can, keep you informed of
the fix in the advisory, and credit you in it unless you prefer otherwise. Please leave us the
time to release a fix and to deploy it on the official hub before saying anything in public.

## Supported versions

Only the latest release of the game and the `main` branch receive security fixes. The official
hub is deployed from `main`.

## What is in scope

- The hub and its API: accounts, passwords, sessions, recovery codes, certificates of identity,
  friends, Realms, the relay, telemetry, the web admin.
- The game server: authentication of the players, operators, bans and the whitelist, anything a
  client can make a server do that its rules forbid, and crashes a client can cause.
- The client: anything a server, a world, a skin or a mod can make it do outside the game.
- The mods' sandbox: a mod that reaches the file system, the network or the memory of its host.

Cheating on a server whose rules allow it, and bugs of the game with no consequence for security,
are ordinary issues.
