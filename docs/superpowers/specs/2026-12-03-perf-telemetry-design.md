# Performance telemetry — design

Study artifact (French, approved by the owner on 2026-12-03): https://claude.ai/artifact/AQqtq4xj2eeYdjqd9WejSJ

## Why

Players often hit performance problems that we never see. With an opt-in setting, the game keeps
the performance report's recorder running all the time and sends what is useful to diagnose
those problems to the hub, which stores it. The admin web shows it, and an agent (Claude) reads a
nightly text digest to find concrete, ranked levers to make the game faster and steadier.

## Owner decisions

- Audience: fewer than 20 friends, on Linux and Windows. Store rich data; Postgres is enough.
- Identity: an anonymous installation id always, plus the hub account when the player is logged in.
- The official servers on the VPS (lobby, games, hosted realms) report too, from the start.
- What the agent produces each night from the digest is decided later. Only the digest is built.
- Defaults taken by Claude (open to the owner): retention seconds 30 days, minutes and events
  90 days, snapshots 14 days and 5 GB; no first-launch prompt (the setting lives in Video, as
  asked); sessions of dev builds (`just play`, debug) are sent and tagged by their profile.

## Goals

1. A Video setting "Send performance data" (off by default, translated EN/FR) next to
   "Performance report". On, the `Recorder` exists even when the report is off.
2. Every minute the client makes a batch from the recorder: the session header (first batch),
   the seconds since the last batch (core numbers only), the minute's systems/zones/passes/messages
   aggregated, and the events (hitches with their culprit, marks, states, settings, window, log
   warnings/errors). Serialised and zstd-compressed off the main thread, spooled on disk
   (`<game folder>/telemetry/spool/`, capped 50 MB, oldest dropped), sent by a thread with
   retries. The last batch sent is written in clear to `telemetry/last-batch.json`.
3. Snapshots: the full report JSON (the existing `report/json.rs` output), zstd-compressed,
   uploaded when F9 is pressed, a frame > 250 ms, a stall > 1 s, < 30 FPS for 30 s in game, or a
   panic (the panic hook spools the last minute; sent on the next launch). Caps: 3 per session,
   10 per day per installation, 60 s apart.
4. Build identity: the commit hash (and whether the tree was dirty) embedded at build time.
   Machine info (OS, CPU, cores, RAM, CPU use, RSS) cross-platform through `sysinfo`; GPU, driver
   and backend from `RenderAdapterInfo`.
5. Official servers (`server` in hub mode with a realm link) keep `shared::perf` on and send a
   batch per minute with their realm token: server seconds (`ServerSecond`-like), slow ticks with
   their work, per-hook mod times, players. The hub pairs client sessions with server sessions on
   realm id + time overlap (the client declares the realm it joined).
6. Hub: module `telemetry`, migration `0024_telemetry.sql`, routes:
   - `POST /v1/telemetry/installations` → `{ id, key }` (rate-limited per IP);
   - `POST /v1/telemetry/batches` (installation key; optional game session bearer links the account);
     body zstd JSON, ≤ 512 KiB decompressed, ≤ 4 per minute per installation, versioned schema;
   - `POST /v1/telemetry/snapshots` (≤ 8 MiB compressed), stored on a disk volume;
   - `DELETE /v1/telemetry/installations/{id}` (installation key) erases everything sent;
   - `POST /v1/telemetry/server-batches` (realm token of any running realm);
   - admin reads under `/v1/admin/telemetry/...` and the digest.
   Seconds partitioned by day; retention job; daily rollup kept forever; telemetry tables' data
   excluded from the nightly backup.
7. Admin web "Performance" page: overview (per day and per commit: hours, players, median FPS,
   share of time under 30 FPS, hitches per minute, regression flag > 10 %), sessions list,
   session detail (timeline: frame p95, GPU, server tick, hitches, marks, states; click a minute →
   its top systems), culprits (hitch causes across players), machines, servers. Time series with
   uPlot. Snapshots open in the existing perf viewer served at `/admin/perf-viewer/`.
8. Digest for an agent: `GET /v1/admin/telemetry/digest?since=` returns English text (how to read,
   verdict, levers ranked by cost to players = ms lost × hours, with evidence, machines,
   first commit seen, code file glossary; regressions per commit; machines left behind; servers);
   `GET /v1/admin/telemetry/export?day=` JSONL. Read-only API tokens scoped to telemetry, made
   from the admin. `just telemetry-digest [day]` fetches it.

## Non-goals

The nightly agent routine itself; a public privacy policy; changing the game protocol
(`PROTOCOL_ID` stays); Tracy-level traces.

## Anti-goals

- Telemetry must never make the game slower: < 0.1 ms per frame, no frame lengthened by
  serialisation or network (all off the main thread), measured A/B.
- Never block or crash the game when the hub is down, slow, or refuses.
- Never send chat, other players' names, world contents, file paths, or IP addresses.
- The bench probe (`RUSTCRAFT_PERF`) and telemetry must not drain the same counters at once:
  telemetry stays off while the probe runs, as the report does.

## Privacy

Opt-in; the setting turns sending off at the next frame; a button "Erase my sent data" calls the
delete route; deleting an account erases its linked telemetry; the hub stores no IP (only the
hash it already uses for rate limits).

## Approaches considered

- Send the full 5-minute JSON continuously: ~1 GB/day at 20 players. Rejected.
- Aggregate per minute only on the client: loses the per-second shape of stalls. Rejected.
- Chosen: per-second core numbers + per-minute systems + events + snapshots on triggers.
