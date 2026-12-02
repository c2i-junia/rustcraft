// The sums of the perf viewer, on a report made here in the shape the game writes
// (client/src/perf_report/report/json.rs). Run with `node --test tools/perf-viewer/`.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const A = require('./analysis.js');

const COLUMNS = ['t', 'frame', 'main', 'first', 'fixed', 'update', 'post', 'last', 'wait render', 'extract', 'other', 'render'];

function stats(values) {
  const s = A.stats(values);
  return s && { n: s.n, mean: s.mean, p50: s.p50, p95: s.p95, p99: s.p99, max: s.max };
}

function hitch(t, frame, main, wait, systems, mainZones = []) {
  return {
    t, kind: 'hitch', frame, main, phases: [1, 0, 2, main - 3, 0], outside: [wait, 1, 0], render: frame,
    zones: mainZones, main_zones: mainZones, systems,
  };
}

/// 20 seconds: 2 of menu, then play at 16.7 ms a frame, with a render stall at x.4 of each
/// second of play and one long frame of the game's own at t=12.6.
function report(overrides = {}) {
  const frames = [];
  const seconds = [];
  const events = [{ t: 0, kind: 'state', text: 'game state Menu' }];
  for (let s = 1; s <= 20; s++) {
    const values = [];
    for (let i = 0; i < 60; i++) {
      const t = s - 1 + i / 60;
      let ms = 16.7;
      if (s > 2 && i === 24) ms = 110;
      if (s === 13 && i === 36) ms = 200;
      values.push(ms);
      frames.push([t, ms, ms === 200 ? 190 : 8, 1, 0, 2, 4, 1, ms === 110 ? 100 : 7, 1, 0.5, ms]);
    }
    seconds.push({
      t: s, state: s <= 2 ? 'Menu' : 'Game', ui: 'Closed', in_game: s > 2,
      frame: stats(values), main: stats(values.map(() => 8)), phases: [1, 0, 2, 4, 1], outside: [7, 1, 0.5],
      zones: [[0, 30, 60, s === 13 ? 180 : 1]], systems: [[1, 500, 60, s === 13 ? 190 : 9], [2, 100, 60, 2], [3, 900, 60, 15]],
      hitches: s > 2 ? 1 : 0, backlog: s === 13 ? 9000 : 0, chunks_received: 10, meshes_shown: 5,
      rss_mib: 1000, cpu_busy: 50, cpu_game: 20, server: { tick: { max: 12 } },
      player: { position: [1, 2, 3], yaw: 0, pitch: 0, speed: 4, flying: false },
    });
    if (s > 2) {
      events.push(hitch(s - 1 + 24 / 60, 110, 9, 100, [['bevy_render::view::window::prepare_windows', 100, 'render world']]));
    }
  }
  events.push(hitch(12.6, 200, 190, 7, [['client::world::rendering::render::world_render_system', 188, 'post'], ['bevy_render::run_render_schedule', 20, 'schedule runners']], [['client.meshing.requests', 180]]));
  events.push(hitch(12.7, 90, 80, 2, [['client::world::rendering::render::world_render_system', 78, 'post']]));
  events.push({ t: 15, kind: 'mark' });
  events.sort((a, b) => a.t - b.t);
  return Object.assign({
    format: A.FORMAT, version: 1, written_at: '2026-12-02T17:57:49+01:00', started_at: '2026-12-02T17:55:57.000+01:00',
    reason: 'a test', now: 20, from: 0, refresh_hz: 60, gpu_timing: true, debug_build: false,
    header: [['build', 'client 0.0.0, profile release'], ['system', 'Linux'], ['gpu', 'RTX'], ['window', '2560x1440'], ['settings', 'distance 32'], ['session', 'solo']],
    names: ['client.meshing.requests', 'client::world::rendering::render::world_render_system', 'bevy_ecs::event::update<bevy_input::keyboard::KeyboardInput>', 'bevy_render::run_render_schedule'],
    places: [null, 'post', 'first', 'schedule runners'],
    frame_columns: COLUMNS, frames, seconds, events, suspects: ['a suspect'], log: { problems: [], infos: [] },
  }, overrides);
}

test('a file that is not a report, or a newer one, is refused', () => {
  assert.throws(() => A.load({ format: 'other' }), /not a Rustcraft performance report/);
  assert.throws(() => A.load(report({ version: 99 })), /version 99/);
});

test('the verdict counts the frames of play only, and the other programs share of the CPU', () => {
  const v = A.verdict(A.load(report()));
  assert.equal(v.gameSeconds, 18);
  assert.equal(v.frames.n, 18 * 60);
  assert.equal(v.frames.p50, 16.7);
  assert.equal(v.frames.max, 200);
  assert.equal(v.hitches, 20);
  assert.equal(v.marks, 1);
  assert.equal(v.cpuOther, 30);
  assert.equal(v.worst.t, 12.6);
});

test('the worst hitches are a second apart at least', () => {
  const worst = A.worstHitches(A.load(report()), 5);
  assert.deepEqual(worst.map((h) => h.t), [12.6, 2.4, 3.4, 4.4, 5.4]);
});

test('a hitch is the render thread s when main waited for it, else the game s, and named after its culprit', () => {
  const rec = A.load(report());
  const [own, stall] = A.worstHitches(rec, 2);
  assert.equal(A.cause(own), 'game');
  assert.equal(A.culprit(own), 'client.meshing.requests');
  assert.equal(A.cause(stall), 'render');
  assert.equal(A.culprit(stall), 'prepare_windows');
  assert.equal(A.cause(hitch(1, 50, 45, 0, [['bevy_render::view::window::screenshot::trigger_screenshots [commands]', 40, 'post']])), 'tool');
});

test('a hitch held by the copy to the render world is the render s, and is not named after a small zone', () => {
  // two hitches of a real report (an Abyss walk)
  const extract = Object.assign(hitch(191.82, 250.9, 43.16, 0.11, [
    ['bevy_render::extract_resource::extract_render_asset<bevy_render::texture::gpu_image::GpuImage>', 204.57, 'extract'],
    ['client::menu::toggle_pause_menu [commands]', 29.12, 'update'],
  ], [['report.frame', 0.34]]), { outside: [0.11, 206.91, 0.69] });
  assert.equal(A.cause(extract), 'render');
  assert.equal(A.culprit(extract), 'extract_render_asset<GpuImage>');
  const join = hitch(13.26, 180, 179.03, 0.5, [
    ['bevy_state::state::transitions::run_enter<client::GameState>', 49.36, 'update'],
    ['client::ui::hud::spawn_hud', 40.76, 'first'],
  ], [['client.minimap.colors', 3.99]]);
  assert.equal(A.cause(join), 'game');
  assert.equal(A.culprit(join), 'spawn_hud');
});

test('hitches on a beat of the wall clock stack in one tenth of the second', () => {
  const p = A.phases(A.load(report()));
  assert.equal(p.total, 20);
  assert.equal(p.peak, 4);
  assert.equal(p.bins[4].render, 18);
  assert.equal(p.steady, true);
  const scattered = report();
  scattered.events = scattered.events.map((e, i) => (e.kind === 'hitch' ? Object.assign({}, e, { t: e.t + (i % 10) * 0.1 }) : e));
  assert.equal(A.phases(A.load(scattered)).steady, false);
});

test('a beat of the render thread shows under many more hitches of the game, and across two tenths', () => {
  const beating = report();
  // The game's own hitches, as many again as the stalls of the render, all over the second
  const game = (t) => hitch(t, 60, 55, 1, [['client::world::rendering::render::world_render_system', 50, 'post']]);
  for (let i = 0; i < 30; i++) beating.events.push(game(2.05 + i * 0.53));
  beating.events.sort((a, b) => a.t - b.t);
  let p = A.phases(A.load(beating));
  assert.ok(p.bins[4].render === 18 && p.total === 50);
  assert.equal(p.steady, true);
  assert.equal(p.among, 'render');
  assert.equal(p.peak, 4);
  assert.deepEqual(p.span, [4, 4]);
  // The stalls fall on either side of x.5
  const edge = report();
  let k = 0;
  edge.events = edge.events.map((e) => (e.kind === 'hitch' && A.cause(e) === 'render' ? Object.assign({}, e, { t: e.t + ((k++ % 2) ? 0.09 : 0.11) }) : e));
  p = A.phases(A.load(edge));
  assert.equal(p.steady, true);
  assert.deepEqual(p.span, [4, 5]);
});

test('the totals of the systems are per frame and per second over play, with their longest run', () => {
  const rec = A.load(report());
  const systems = A.totals(rec, 'systems', true);
  assert.deepEqual(systems.map((z) => z.name), [
    'bevy_render::run_render_schedule',
    'client::world::rendering::render::world_render_system',
    'bevy_ecs::event::update<bevy_input::keyboard::KeyboardInput>',
  ]);
  const render = systems[1];
  assert.equal(render.place, 'post');
  assert.equal(render.perSecond, 500);
  assert.equal(render.perFrame, 500 / 60);
  assert.equal(render.longest, 190);
  assert.equal(A.placeGroup(systems[0].place), 'runners');
  assert.equal(A.totals(rec, 'zones', false)[0].place, 'zone');
});

test('a system s name keeps its last segment and cuts the paths of its generics', () => {
  assert.equal(A.shortName('bevy_ecs::event::update<bevy_input::keyboard::KeyboardInput>'), 'update<KeyboardInput>');
  assert.equal(A.shortName('client::world::show'), 'show');
});

test('the frames around a second are split into main, wait render, extract and other', () => {
  const frames = A.framesBetween(A.load(report()), 12.5, 12.7);
  const long = frames.find((f) => f.frame === 200);
  assert.deepEqual([long.main, long.wait, long.extract, long.other], [190, 7, 1, 0.5]);
});

test('a hitch is told to an agent with its frame, its systems, its second and the session', () => {
  const rec = A.load(report());
  const text = A.agentText(rec, A.worstHitches(rec, 1)[0]);
  assert.match(text, /hitch at t=12\.6 s: frame 200\.0 ms, main 190\.0/);
  assert.match(text, /world_render_system \(post\) 188\.0/);
  assert.doesNotMatch(text, /run_render_schedule/);
  assert.match(text, /9000 in the meshing backlog/);
  assert.match(text, /Session: build client 0\.0\.0/);
});

test('two reports compare by the longest runs that moved, and say whether they were measured alike', () => {
  const before = A.load(report());
  const after = report();
  after.seconds = after.seconds.map((s) => Object.assign({}, s, { systems: s.systems.map(([id, total, calls, max]) => [id, total, calls, id === 1 ? Math.min(max, 9) : max]) }));
  after.header = after.header.map(([k, v]) => [k, k === 'settings' ? 'distance 64' : v]);
  const c = A.compare(before, A.load(after));
  assert.equal(c.rows[0].name, 'client::world::rendering::render::world_render_system');
  assert.deepEqual([c.rows[0].a, c.rows[0].b], [190, 9]);
  assert.ok(!c.rows.some((r) => r.name === 'bevy_render::run_render_schedule'), 'no schedule runner');
  const settings = c.checks.find((k) => /settings/.test(k.text));
  assert.equal(settings.ok, false);
  assert.equal(c.checks.find((k) => /machine and GPU/.test(k.text)).ok, true);
  assert.equal(c.checks.find((k) => /left alone/.test(k.text)).ok, false, 'other programs at 30 %');
});
