# Performance telemetry Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Opt-in continuous performance telemetry: client and official servers send per-minute batches to the hub, the hub stores them in Postgres, the admin web shows them, and a text digest serves an agent each night.

**Architecture:** Shared JSON types in `crates/protocol::telemetry` (no Bevy). The client's `perf_report` recorder feeds a new `perf_report::telemetry` module that batches, gzips, spools and sends off the main thread. The hub gets a `telemetry` module (ingestion, retention, rollups, admin API, digest) and an admin "Performance" page. Servers in hub mode send their own batches with their realm token.

**Tech Stack:** Rust (Bevy 0.19 client, axum 0.8 + sqlx 0.8 + Postgres 17 hub), `flate2` (gzip, already in the root lock) and `sysinfo` 0.38 (already in the root lock), SvelteKit 5 admin + uPlot.

**Spec:** `docs/superpowers/specs/2026-12-03-perf-telemetry-design.md`

## Global Constraints

- Telemetry costs < 0.1 ms per frame; serialisation, compression, disk and network never run on the main thread.
- The game never blocks, panics or logs more than one warning per minute because the hub is down, slow or refusing.
- Never sent: chat, other players' names, world contents, file paths, IP addresses.
- Telemetry is off while the bench probe runs (`perf_probe::enabled()` and not `perf_report::forced()`), like the report.
- `PROTOCOL_ID` does not change. Schema version constant `TELEMETRY_SCHEMA = 1`.
- Compression is gzip (`Content-Encoding: gzip`), never a C dependency.
- Limits: batch ≤ 512 KiB decompressed; ≤ 4 batches per minute per installation; snapshot ≤ 8 MiB compressed; spool ≤ 50 MB; snapshots 3/session, 10/day/installation, 60 s apart.
- Retention: seconds 30 days, minutes and events 90 days, snapshots 14 days and 5 GiB total; `telemetry_daily` forever.
- Hub migration file: `hub/migrations/0024_telemetry.sql` (rename to the next free number if main took 0024 before merge).
- UI strings in `data/lang/*.ron`, EN and FR. Repo text, code and commits in English, Conventional Commits, no co-author line.
- CPU: at most 16 cores in total across all agents (`taskset`, `CARGO_BUILD_JOBS`).

## Review Focus

1. Hub unreachable for an hour, then back: spool keeps ≤ 50 MB, oldest dropped, the rest is sent in order without a burst over the rate limit (send at most 4 per minute; the hub's 429 is a retry, not a drop).
2. The same batch sent twice (timeout after the hub stored it): stored once — `UNIQUE (session_id, seq)` and `ON CONFLICT DO NOTHING`, 200 both times.
3. The player switches the setting off mid-game: the next frame sends nothing new; the spool is kept for later only if turned back on; "Erase my sent data" also clears the local spool and installation key.
4. A Windows machine: every machine field is filled (no `/proc`); a test asserts `machine::info()` gives non-empty `os`, `cpu`, `cores > 0`, `ram_mib > 0` on the CI platform.
5. A batch from a newer or older schema, or garbage: 400 with a clear message, nothing stored, client drops that batch (does not retry forever).

---

### Task T0: Shared types, build identity, cross-platform machine info

**Files:**
- Create: `crates/protocol/src/telemetry.rs`; Modify: `crates/protocol/src/lib.rs`
- Create: `client/build.rs` (or extend one) and `server/build.rs` setting `RUSTCRAFT_COMMIT` and `RUSTCRAFT_DIRTY` from `git` (env var of the same name wins, for CI; `unknown` when no git)
- Modify: `client/src/perf_report/info.rs` to use `sysinfo` for OS, CPU, cores, RAM, CPU use and RSS on every platform; the report's "build" line shows the commit
- Test: unit tests in `crates/protocol/src/telemetry.rs` and `client/src/perf_report/info.rs`

**Interfaces — Produces (exact names; every later task uses them):**

```rust
pub const TELEMETRY_SCHEMA: u32 = 1;
/// Header of the installation's requests: `<installation id>:<key>`.
pub const TELEMETRY_HEADER: &str = "x-rustcraft-telemetry";

pub struct Registered { pub id: Uuid, pub key: String }
pub struct Build { pub version: String, pub commit: String, pub dirty: bool, pub profile: String }
pub struct Display { pub width: u32, pub height: u32, pub refresh_hz: Option<f32>, pub scale: f32 }
pub struct Machine { pub os: String, pub cpu: String, pub cores: u32, pub ram_mib: u32,
                     pub gpu: String, pub driver: String, pub backend: String, pub display: Option<Display> }
pub enum SessionKind { Solo, Official, Realm, Friend, Direct }   // serde snake_case
/// A session is one stay in a world: from loading it to leaving it.
pub struct SessionHeader { pub build: Build, pub machine: Machine, pub kind: SessionKind,
                           pub realm: Option<Uuid>, pub game: Option<String>,
                           pub settings: BTreeMap<String, String> }
pub struct ServerSample { pub ticks: u32, pub tick_p50: f32, pub tick_max: f32, pub busy: f32,
    pub slow_ticks: u32, pub chunks_loaded: u32, pub generation_queue: u32, pub generated_s: f32,
    pub read_s: f32, pub sent_chunks_s: f32, pub mobs: u32, pub players: u32, pub sent_kib_s: f32 }
pub struct SecondSample { pub t: f32, pub frames: u32, pub frame_p50: f32, pub frame_p95: f32,
    pub frame_p99: f32, pub frame_max: f32, pub main_p50: f32, pub main_p95: f32,
    pub phases: [f32; 5], pub outside: [f32; 3], pub render: Option<f32>, pub gpu: Option<f32>,
    pub hitches: u32, pub chunks: u32, pub backlog: u32, pub entities: u32,
    pub visible_meshes: u32, pub visible_triangles: u64, pub rss_mib: f32, pub cpu_busy: f32,
    pub cpu_game: f32, pub render_distance: u32, pub state: String, pub ui: String,
    pub position: Option<[f32; 3]>, pub speed: f32, pub flying: bool,
    pub rtt_ms: Option<f32>, pub loss: Option<f32>, pub server: Option<ServerSample> }
pub struct Measure { pub name: String, pub place: Option<String>, pub total_ms: f32, pub runs: u32, pub max_ms: f32 }
pub struct MinuteSample { pub t: f32, pub systems: Vec<Measure>, pub zones: Vec<Measure>,
    pub passes: Vec<Measure>, pub messages: Vec<(String, u32)> }
pub enum Culprit { Render, Zone(String), System(String), Unknown }
pub enum EventKind {               // serde tag = "kind", snake_case
    Hitch { frame_ms: f32, main_ms: f32, render_ms: f32, culprit: Culprit, top: Vec<(String, f32)> },
    Mark, State { to: String }, Setting { change: String }, Window { change: String },
    Log { level: String, target: String, message: String },
    Panic { message: String, location: Option<String> },
    Snapshot { reason: String } }
pub struct EventSample { pub t: f32, #[serde(flatten)] pub kind: EventKind }
pub struct ClientBatch { pub schema: u32, pub session: Uuid, pub seq: u32,
    pub started_at_ms: i64, pub header: Option<SessionHeader>, pub seconds: Vec<SecondSample>,
    pub minutes: Vec<MinuteSample>, pub events: Vec<EventSample>, pub ended: bool }
pub struct ServerHeader { pub build: Build, pub game: Option<String>, pub os: String, pub cpu: String,
                          pub cores: u32, pub ram_mib: u32 }
pub struct ServerSecondSample { pub t: f32, pub ticks: u32, pub tick_p50: f32, pub tick_p95: f32,
    pub tick_max: f32, pub busy: f32, pub slow_ticks: u32, pub players: u32, pub mobs: u32,
    pub chunks_loaded: u32, pub generation_queue: u32, pub generated_s: f32, pub read_s: f32,
    pub sent_kib_s: f32 }
pub struct SlowTickSample { pub t: f32, pub ms: f32, pub work: Vec<(String, f32)> }
pub struct ServerMinuteSample { pub t: f32, pub work: Vec<Measure>, pub mods: Vec<Measure>,
                                pub slow_ticks: Vec<SlowTickSample> }
pub struct ServerBatch { pub schema: u32, pub session: Uuid, pub seq: u32, pub started_at_ms: i64,
    pub header: Option<ServerHeader>, pub seconds: Vec<ServerSecondSample>,
    pub minutes: Vec<ServerMinuteSample>, pub ended: bool }
pub fn gzip(bytes: &[u8]) -> Vec<u8>;
pub enum Gunzip { TooLarge, Invalid }
pub fn gunzip_limited(bytes: &[u8], limit: usize) -> Result<Vec<u8>, Gunzip>;
```

All derive `Serialize, Deserialize, Clone, Debug, PartialEq`. `client` and `server` read the commit as `env!("RUSTCRAFT_COMMIT")`, `env!("RUSTCRAFT_DIRTY") == "1"`. `client::perf_report::info` exposes `pub fn build_info() -> Build` and `pub fn machine(adapter: Option<&RenderAdapterInfo>, window: Option<&Window>, monitor_hz: Option<f32>) -> Machine`.

- [ ] Test: a `ClientBatch` with one of each `EventKind` round-trips through JSON; the JSON of `EventSample { t: 1.0, kind: Mark }` is `{"t":1.0,"kind":"mark"}`.
- [ ] Test: `gunzip_limited(gzip(&[0; 600_000]), 512 * 1024)` is `Err(Gunzip::TooLarge)`; a 1 KiB payload round-trips.
- [ ] Test: `machine(None, None, None)` has non-empty `os` and `cpu`, `cores > 0`, `ram_mib > 0`; `build_info().commit` is 7+ hex chars in a git checkout.
- [ ] Implement, `cargo test -p rustcraft-protocol telemetry` and `cargo test -p client perf_report::info` pass; the report's text still passes its tests.
- [ ] Commit `feat(telemetry): shared batch types, build commit and cross-platform machine info`.

### Task T1: Hub ingestion and storage

**Files:** Create `hub/src/telemetry/{mod,ingest,auth,retention,rollup}.rs`, `hub/migrations/0024_telemetry.sql`, `hub/tests/telemetry.rs`; Modify `hub/src/lib.rs`, `hub/src/routes.rs`, `hub/Cargo.toml` (+ `flate2`), `hub/compose.yaml` (snapshot volume `telemetry-snapshots` at `/var/lib/rustcraft-hub/telemetry`, env `HUB_TELEMETRY_DIR`), `hub/deploy/rustcraft-backup.sh` (`--exclude-table-data='telemetry_*' --exclude-table-data='server_telemetry_*'`), `hub/README.md`.

**Interfaces:** Consumes T0 types. Produces tables (exact names): `telemetry_installations(id uuid pk, key_hash bytea, account_id uuid null references accounts on delete set null, created_at, last_seen)`, `telemetry_sessions(id uuid pk, installation_id, account_id null, kind text, realm_id uuid null, game text null, build_version, build_commit, build_dirty bool, build_profile, os, cpu, cores int, ram_mib int, gpu, driver, backend, display jsonb, settings jsonb, started_at timestamptz, last_at timestamptz, ended bool, seconds int, hitches int, marks int)`, `telemetry_batches(session_id, seq, received_at, primary key(session_id, seq))`, `telemetry_seconds(session_id, at timestamptz, data columns of SecondSample with server jsonb) PARTITION BY RANGE (at)` daily partitions made ahead by the retention job, `telemetry_minutes(session_id, at, systems jsonb, zones jsonb, passes jsonb, messages jsonb)`, `telemetry_events(session_id, at, kind text, ms real null, culprit text null, detail jsonb)`, `telemetry_snapshots(id uuid pk, session_id, at, reason, bytes bigint, path text)`, `server_telemetry_sessions(id uuid pk, realm_id uuid, game, build_*, os, cpu, cores, ram_mib, started_at, last_at, ended)`, `server_telemetry_seconds(...) PARTITION BY RANGE (at)`, `server_telemetry_minutes(session_id, at, work jsonb, mods jsonb, slow_ticks jsonb)`, `telemetry_daily(day date, build_commit, gpu, kind, hours real, sessions int, players int, frame_p50 real, frame_p95 real, under30_share real, hitches_per_min real, primary key(day, build_commit, gpu, kind))`. Routes as in the spec. Seconds' `at` = `started_at + t`. Hub function `pub async fn run_retention(db: &PgPool, dir: &Path, now: OffsetDateTime)` (also makes partitions for today..+3 days and rolls up `telemetry_daily` for finished days), spawned hourly from `main.rs`. The installation id comes from the header, never the body. A game-session bearer, when valid, sets `account_id`. Server batches: any realm whose token is valid and state starting/running (not only public kinds); `realm_id` from the token.

- [ ] Tests in `hub/tests/telemetry.rs` (test Postgres as the other hub tests): register → key; batch stored (1 session, N seconds, minutes, events); same seq twice → stored once, 200 twice; wrong key → 401; schema 2 → 400; 600 KiB decompressed → 413; 5th batch in a minute → 429; bearer of a game session links the account; snapshot stored on disk and row written, 9 MiB → 413, 11th of the day → 429; delete installation → its sessions, seconds, minutes, events, snapshot files gone; deleting the account removes its telemetry; server batch with a hosted realm's token stored, unknown token 401; retention drops a 31-day-old partition and a 15-day-old snapshot, keeps `telemetry_daily`.
- [ ] Implement until `cd hub && HUB_TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55432/postgres CARGO_TARGET_DIR=../target cargo test --workspace` is green.
- [ ] Commit `feat(hub): ingest and keep performance telemetry`.

### Task T2: Client sender

**Files:** Create `client/src/perf_report/telemetry/{mod,batch,spool,send}.rs`; Modify `client/src/perf_report/mod.rs` (recorder present when `perf_report || telemetry`), `client/src/world/...GraphicsSettings` (field `telemetry: bool`, default false, serde default), `client/src/ui/menus/settings/video.rs` (row under "Performance report" + note + "Erase my sent data" button), `data/lang/en.ron`, `data/lang/fr.ron`, `client/src/main.rs` (spans wanted when telemetry on), CLAUDE.md "Where things are" (one paragraph).

**Interfaces:** Consumes T0. `batch::make(recorder: &Recorder, cursor: &mut Cursor, ...) -> ClientBatch` (pure, unit-tested): seconds with `t > cursor.t`, events after it, systems/zones/passes summed over the minute; hitch culprit by the viewer's rule (render when wait render + extract > main; else the main zone ≥ 25 % of the frame, `report.*` ignored; else the longest non-wrapper system; else Unknown) — reuse `report::is_wrapper`. A session starts when the game enters a world (loading included) and ends on leaving it (`ended: true` batch). Seconds outside a world are not sent. `spool::Spool { dir }` with `push(bytes)`, `oldest() -> Option<PathBuf>`, cap 50 MB. `send` thread: registers once (`<game folder>/telemetry/installation.ron`), sends oldest first, ≤ 4/min, backoff 30 s → 10 min on errors, drops a batch on 400/413, keeps on 429/5xx/network. Account bearer added when an account of the same hub is logged in. Hub URL from `HubUrl`. After each accepted batch, its JSON is written in clear (pretty) to `<game folder>/telemetry/last-batch.json`. "Erase my sent data" calls `DELETE /v1/telemetry/installations/{id}`, then removes the spool and `installation.ron`.

- [ ] Unit tests: `batch::make` on a hand-filled `Recorder` gives the expected seconds, the culprit of three hitches (render, zone, system), and nothing twice across two calls; spool drops the oldest past the cap; send policy (status → keep/drop/backoff) as a pure function.
- [ ] e2e or integration test with a fake hub (`std::net::TcpListener` in the test) receiving gzip batches: setting on + 2 min in a void world → ≥ 2 batches, first has `header`, last after leaving has `ended`; setting off → none.
- [ ] A/B: `just bench-rim` scenario (or the e2e bench) with telemetry on vs off: < 0.1 ms/frame difference, no extra hitch; numbers in the commit message.
- [ ] Commit `feat(telemetry): the game sends its measures to the hub when asked`.

### Task T3: Snapshots and panics

**Files:** Create `client/src/perf_report/telemetry/snapshot.rs`; Modify `client/src/perf_report/mod.rs` (reuse the report JSON writer), `client/src/main.rs` (panic hook chaining the existing one).

**Interfaces:** Triggers: F9 mark; a frame > 250 ms; a stall > 1 s; < 30 FPS for 30 consecutive in-game seconds; panic. Caps from Global Constraints, tracked in `<game folder>/telemetry/snapshots.ron` per day. Upload `POST /v1/telemetry/snapshots?session=<uuid>&t=<f32>&reason=<str>` gzip body. Each snapshot also adds `EventKind::Snapshot` to the batch. Panic: hook writes the pending batch (with `EventKind::Panic`) to the spool synchronously, nothing else.

- [ ] Unit tests: the trigger policy (pure) fires once per cause with caps and the 60 s gap; panic hook writes a batch file to a temp spool.
- [ ] Commit `feat(telemetry): full report snapshots when the game struggles, and panics`.

### Task T4: Official servers

**Files:** Create `server/src/perf/telemetry.rs`; Modify `server/src/perf.rs`, `server/src/hub.rs` (send with the realm link), `server/src/mods/...` (per-hook time, if not already measured).

**Interfaces:** Consumes T0 `ServerBatch`. On when the server has a `RealmLink` (hub mode) unless `RUSTCRAFT_TELEMETRY=0`; sets `shared::perf` on; batch per minute on a thread, `POST /v1/telemetry/server-batches` with `Authorization: <REALM_AUTH_SCHEME> <token>`; same keep/drop policy, in-memory queue ≤ 10 batches (no disk). The client fills `SessionHeader.realm` with the realm id it joined through the hub.

- [ ] Unit test: batch assembly from a filled per-second ring; integration test against a fake hub receiving one batch with `header`.
- [ ] Commit `feat(telemetry): the official servers send their ticks and mods' times`.

### Task T5: Admin "Performance" page

**Files:** Create `hub/src/telemetry/admin.rs` (routes under `/v1/admin/telemetry/`: `overview?days=`, `sessions?player=&gpu=&commit=&kind=&days=`, `sessions/{id}`, `sessions/{id}/minute?at=`, `culprits?days=`, `machines?days=`, `servers?days=`, `servers/{id}`, `snapshots/{id}` (decompressed JSON)), `hub/admin/src/routes/performance/` (+page, sessions/[id], culprits, machines, servers), `hub/admin/src/lib/telemetry.ts`, add uPlot (`uplot` npm) ; Modify the nav in `+layout.svelte`, the Dockerfile to copy `tools/perf-viewer/` to `/usr/share/rustcraft-hub/admin/perf-viewer/` and `files.rs` to serve it; the viewer accepts `?url=` to load a snapshot.

- [ ] Hub tests for each admin route's shape and admin-only access (401 without the cookie).
- [ ] `cd hub/admin && bun run check` passes; screenshots of each view with seeded data (a seeding script `hub/scripts/seed-telemetry.sh` or test helper) checked by eye.
- [ ] Commit `feat(admin): the Performance pages`.

### Task T6: Digest for an agent

**Files:** Create `hub/src/telemetry/digest.rs`, `hub/src/telemetry/tokens.rs` (+ table `telemetry_api_tokens(id, name, token_hash, created_at, last_used)` in the same migration), admin page section to create/revoke tokens, `Justfile` recipe `telemetry-digest day=""` (reads `RUSTCRAFT_TELEMETRY_TOKEN` and `RUSTCRAFT_HUB`, default `https://hub.rustcraft.dev`).

**Interfaces:** `GET /v1/admin/telemetry/digest?since=<rfc3339>` (admin cookie or `Authorization: Bearer rct_...` token), text/plain English: header (players, hours, sessions, builds), how to read, verdict vs previous period, levers ranked by cost (Σ ms above the 16.7 ms budget × occurrences across sessions, grouped by culprit / system / zone), each with players, machines, first commit seen, snapshots ids, code-file glossary (system name → file via a static table built from `report.rs`'s glossary); regressions per commit (> 10 % worse on frame p95, under-30 share or hitches/min vs the previous commit with ≥ 30 min of play); machines left behind; servers (slow ticks, their work, mods). `GET .../export?day=` JSONL of the day's sessions, seconds, minutes, events. `GET .../snapshots/{id}` is allowed with a token.

- [ ] Hub tests: seeded data with a known culprit (e.g. `portal_image` 41 hitches over 3 players) → it is lever 1 in the digest; regression detection on two commits; token auth works only on telemetry GET routes, revoked token 401.
- [ ] Validation: a fresh agent given only the digest of seeded data reproducing the 2026-12-03 report's leads names `collect_ready` and `portal_image` as top levers.
- [ ] Commit `feat(hub): the nightly telemetry digest for an agent`.

### Task T7: End-to-end and merge gate

- [ ] Run the hub locally (`cargo run` in `hub/` on the test Postgres), a headless client with telemetry on pointed at it for 3 minutes in a void world (`scripts/headless.sh`), then: rows in `telemetry_sessions/seconds/minutes/events`, F9 snapshot present, admin page shows the session, digest mentions it.
- [ ] `just check` green; hub suite green; `bun run check` green; `node --test tools/perf-viewer/` green.
