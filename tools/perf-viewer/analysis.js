// The sums of a performance report's data (`<report>.json`, written by the game beside its
// text: client/src/perf_report/report/json.rs). No DOM here: the page (app.js) draws what these
// return, and analysis.test.js checks them under node.
(function (root) {
  'use strict';

  const FORMAT = 'rustcraft-perf-report';
  const VERSION = 1;
  /// A frame at 60 FPS, and a hitch's floor (two refreshes missed).
  const BUDGET = 1000 / 60;
  const HITCH = 33.3;
  const MAIN_PLACES = ['first', 'fixed', 'update', 'post', 'last', 'main, other schedules'];
  const RENDER_PLACES = ['extract', 'render world'];

  /// Checks the data and adds what the views ask for often.
  function load(data) {
    if (!data || data.format !== FORMAT) {
      throw new Error('not a Rustcraft performance report (no "format": "' + FORMAT + '")');
    }
    if (data.version > VERSION) {
      throw new Error('a report of version ' + data.version + ': this viewer reads up to ' + VERSION);
    }
    const col = {};
    data.frame_columns.forEach((name, i) => { col[name] = i; });
    const header = {};
    for (const [key, value] of data.header) header[key] = value;
    const started = Date.parse(data.started_at);
    return Object.assign({}, data, {
      col,
      headerMap: header,
      startedMs: Number.isNaN(started) ? 0 : started,
      hitchEvents: data.events.filter((e) => e.kind === 'hitch'),
    });
  }

  function percentile(sorted, p) {
    if (!sorted.length) return null;
    return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];
  }

  function stats(values) {
    if (!values.length) return null;
    const sorted = values.slice().sort((a, b) => a - b);
    const sum = sorted.reduce((a, b) => a + b, 0);
    return {
      n: sorted.length,
      mean: sum / sorted.length,
      p50: percentile(sorted, 0.5),
      p95: percentile(sorted, 0.95),
      p99: percentile(sorted, 0.99),
      max: sorted[sorted.length - 1],
    };
  }

  /// The index of the first second that ends after `t`: the second a moment belongs to.
  function secondIndexAt(rec, t) {
    let lo = 0;
    let hi = rec.seconds.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (rec.seconds[mid].t <= t) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  function secondAt(rec, t) {
    return rec.seconds[secondIndexAt(rec, t)] || null;
  }

  /// The frames of seconds of play, as the text's verdict counts them.
  function gameFrames(rec) {
    const c = rec.col;
    return rec.frames.filter((f) => {
      const s = secondAt(rec, f[c.t]);
      return s && s.in_game;
    });
  }

  function verdict(rec) {
    const c = rec.col;
    const frames = gameFrames(rec).map((f) => f[c.frame]);
    const game = rec.seconds.filter((s) => s.in_game);
    const measured = game.filter((s) => s.cpu_busy > 0);
    const mean = (f) => (measured.length ? measured.reduce((a, s) => a + f(s), 0) / measured.length : null);
    const worst = worstHitches(rec, 1)[0] || null;
    return {
      frames: stats(frames),
      gameSeconds: game.length,
      hitches: rec.hitchEvents.length,
      marks: rec.events.filter((e) => e.kind === 'mark').length,
      worst,
      cpuBusy: mean((s) => s.cpu_busy),
      cpuGame: mean((s) => s.cpu_game),
      cpuOther: mean((s) => s.cpu_busy - s.cpu_game),
    };
  }

  /// The `count` longest hitches, a second apart at least (as the text's worst moments).
  function worstHitches(rec, count) {
    const sorted = rec.hitchEvents.slice().sort((a, b) => b.frame - a.frame);
    const kept = [];
    for (const h of sorted) {
      if (kept.every((k) => Math.abs(k.t - h.t) >= 1)) kept.push(h);
      if (kept.length === count) break;
    }
    return kept;
  }

  /// The systems that only run others (a schedule's runner), as the game's report names them
  /// (client/src/perf_report/systems.rs, WRAPPERS): their time is their systems'.
  const WRAPPERS = ['run_fixed_main_schedule', 'run_render_schedule', 'StateTransition', 'run_enter_schedule',
    'transitions::run_enter', 'transitions::run_exit', 'FixedMain::run_fixed_main', 'Main::run_main'];
  function isWrapper(name) {
    return WRAPPERS.some((w) => name.includes(w));
  }

  /// A hitch's systems that ran something of their own, the longest first.
  function ownSystems(hitch) {
    return hitch.systems.filter((s) => s[2] !== 'schedule runners' && !isWrapper(s[0]));
  }

  /// What held a hitch back: the render thread when main waited for it or for the copy to it
  /// most, the measuring tool when a screenshot took it, else the game.
  function cause(hitch) {
    const top = ownSystems(hitch)[0];
    if (top && /screenshot/.test(top[0])) return 'tool';
    if (hitch.outside[0] + hitch.outside[1] > hitch.main) return 'render';
    return 'game';
  }

  /// The system or zone a hitch is named after: a timed zone of main's systems when it took a
  /// quarter of the frame or more (it says where in a system), else the longest system, of the
  /// main thread when the game held the frame back.
  function culprit(hitch) {
    const zone = hitch.main_zones.find((z) => !z[0].startsWith('report.'));
    if (zone && zone[1] >= 0.25 * hitch.frame) return zone[0];
    const own = ownSystems(hitch);
    const main = own.find((s) => MAIN_PLACES.includes(s[2]));
    const top = cause(hitch) === 'game' && main ? main : own[0];
    if (top) return shortName(top[0]);
    return cause(hitch) === 'render' ? 'wait render' : '?';
  }

  /// `a::b::c<d::E>` → `c<E>`: a system's last segment, its type arguments cut likewise.
  function shortName(name) {
    const open = name.indexOf('<');
    const head = open < 0 ? name : name.slice(0, open);
    const rest = open < 0 ? '' : name.slice(open).replace(/[\w:]+::(\w+)/g, '$1');
    const parts = head.split('::');
    return parts[parts.length - 1] + rest;
  }

  /// Where in the wall clock's second each hitch fell, in tenths, by cause: a steady beat
  /// (a timer, another program) stacks them in one tenth, or in two side by side when it falls
  /// near their edge. The hitches where main waited for the render thread are also judged
  /// alone: such a beat holds the render thread, and the game's own hitches, which fall
  /// anywhere and may be many more, would hide it.
  function phases(rec) {
    const bins = Array.from({ length: 10 }, () => ({ render: 0, game: 0, tool: 0 }));
    for (const h of rec.hitchEvents) {
      const ms = rec.startedMs + h.t * 1000;
      const tenth = Math.floor((((ms % 1000) + 1000) % 1000) / 100);
      bins[tenth][cause(h)] += 1;
    }
    const all = (b) => b.render + b.game + b.tool;
    // The two tenths side by side holding the most of the hitches `count` counts
    const beat = (count) => {
      const total = bins.reduce((a, b) => a + count(b), 0);
      let best = null;
      for (let i = 0; i < 10; i++) {
        const [a, b] = [count(bins[i]), count(bins[(i + 1) % 10])];
        if (!best || a + b > best.count) {
          const peak = a >= b ? i : (i + 1) % 10;
          // Both tenths are named when the lesser holds a fair share of the beat
          const span = Math.min(a, b) >= 0.25 * (a + b) ? [i, (i + 1) % 10] : [peak, peak];
          best = { peak, span, count: a + b };
        }
      }
      return { total, ...best, steady: total >= 8 && best.count >= 0.6 * total };
    };
    const ofAll = beat(all);
    const ofRender = beat((b) => b.render);
    const found = ofAll.steady ? ofAll : ofRender.steady ? ofRender : ofAll;
    return {
      bins,
      total: ofAll.total,
      peak: found.peak,
      span: found.span,
      peakCount: found.count,
      among: found === ofRender && ofRender.steady ? 'render' : 'all',
      amongCount: found.total,
      steady: found.steady,
    };
  }

  /// Each system (or zone) over the seconds: per frame, per second, runs per second, its
  /// longest run and its worst second, the heaviest first (as the text's tables).
  function totals(rec, kind, gameOnly) {
    const seconds = rec.seconds.filter((s) => !gameOnly || s.in_game);
    const frames = seconds.reduce((a, s) => a + (s.frame ? s.frame.n : 0), 0);
    const sums = new Map();
    for (const s of seconds) {
      for (const [id, total, calls, max] of s[kind]) {
        const z = sums.get(id) || { total: 0, calls: 0, longest: 0, worst: 0 };
        z.total += total;
        z.calls += calls;
        z.longest = Math.max(z.longest, max);
        z.worst = Math.max(z.worst, total);
        sums.set(id, z);
      }
    }
    const n = Math.max(seconds.length, 1);
    const list = [];
    for (const [id, z] of sums) {
      list.push({
        name: rec.names[id],
        place: kind === 'zones' ? 'zone' : isWrapper(rec.names[id]) ? 'schedule runners' : (rec.places && rec.places[id]) || 'elsewhere',
        perFrame: z.total / Math.max(frames, 1),
        perSecond: z.total / n,
        callsPerSecond: z.calls / n,
        longest: z.longest,
        worstSecond: z.worst,
      });
    }
    return list.sort((a, b) => b.perSecond - a.perSecond);
  }

  /// The group of places a filter of the systems view stands for.
  function placeGroup(place) {
    if (MAIN_PLACES.includes(place)) return 'main';
    if (RENDER_PLACES.includes(place)) return 'render';
    if (place === 'schedule runners') return 'runners';
    return 'elsewhere';
  }

  /// One row per second for the timeline.
  function timeline(rec) {
    return rec.seconds.map((s) => ({
      t: s.t,
      state: s.state,
      ui: s.ui,
      inGame: s.in_game,
      fmax: s.frame ? s.frame.max : null,
      f50: s.frame ? s.frame.p50 : null,
      main50: s.main ? s.main.p50 : null,
      wait: s.outside[0],
      backlog: s.backlog,
      received: s.chunks_received,
      hitches: s.hitches,
      rss: s.rss_mib,
      serverTick: s.server && s.server.tick ? s.server.tick.max : null,
    }));
  }

  /// The frames between `from` and `to`, each as its parts: main, wait render, extract, other.
  function framesBetween(rec, from, to) {
    const c = rec.col;
    return rec.frames
      .filter((f) => f[c.t] >= from && f[c.t] <= to)
      .map((f) => ({
        t: f[c.t],
        frame: f[c.frame],
        main: f[c.main],
        wait: f[c['wait render']],
        extract: f[c.extract],
        other: f[c.other],
      }));
  }

  /// A hitch with the second around it, as text for an agent to read.
  function agentText(rec, hitch) {
    const s = secondAt(rec, hitch.t);
    const f = (x) => (x == null ? '-' : Number(x).toFixed(1));
    const lines = [
      'Rustcraft perf report ' + rec.written_at + ', hitch at t=' + f(hitch.t) + ' s: frame ' + f(hitch.frame) +
        ' ms, main ' + f(hitch.main) + ' [' + ['first', 'fixed', 'update', 'post', 'last']
        .map((n, i) => n + ' ' + f(hitch.phases[i])).join(', ') + '], wait render ' + f(hitch.outside[0]) +
        ', extract ' + f(hitch.outside[1]) + ', other ' + f(hitch.outside[2]) + '; render thread ' + f(hitch.render) + '.',
      'Systems: ' + ownSystems(hitch)
        .map((x) => x[0] + ' (' + x[2] + ') ' + f(x[1])).join(', ') + '.',
      'Zones in main\'s systems: ' + (hitch.main_zones.map((z) => z[0] + ' ' + f(z[1])).join(', ') || 'none') +
        '. Zones on all threads: ' + (hitch.zones.map((z) => z[0] + ' ' + f(z[1])).join(', ') || 'none') + '.',
    ];
    if (s) {
      lines.push('That second (' + s.state + '): ' + s.chunks_received + ' chunks applied, ' + s.backlog +
        ' in the meshing backlog, ' + s.meshes_shown + ' meshes shown, RSS ' + f(s.rss_mib) + ' MiB, CPU ' +
        f(s.cpu_busy) + ' % (the game ' + f(s.cpu_game) + ' %)' +
        (s.server && s.server.tick ? ', server tick max ' + f(s.server.tick.max) : '') +
        (s.player ? ', player at ' + s.player.position.map((v) => Math.round(v)).join(' ') + ', ' + f(s.player.speed) + ' blocks/s' : '') + '.');
    }
    const keep = ['build', 'system', 'gpu', 'window', 'settings', 'session'];
    lines.push('Session: ' + rec.header.filter(([k]) => keep.includes(k)).map(([k, v]) => k + ' ' + v).join('; ') + '.');
    return lines.join('\n');
  }

  /// Two reports side by side: their verdicts, the systems whose longest run moved the most,
  /// and whether they were measured alike.
  function compare(a, b) {
    const va = verdict(a);
    const vb = verdict(b);
    const longest = (rec) => {
      const m = new Map();
      for (const z of totals(rec, 'systems', true)) {
        if (z.place !== 'schedule runners') m.set(z.name, z.longest);
      }
      return m;
    };
    const la = longest(a);
    const lb = longest(b);
    const names = new Set();
    const top = (m) => Array.from(m.entries()).sort((x, y) => y[1] - x[1]).slice(0, 25).map((e) => e[0]);
    top(la).forEach((n) => names.add(n));
    top(lb).forEach((n) => names.add(n));
    const rows = Array.from(names).map((name) => ({
      name,
      a: la.has(name) ? la.get(name) : null,
      b: lb.has(name) ? lb.get(name) : null,
    }));
    rows.sort((x, y) => Math.abs((y.b || 0) - (y.a || 0)) - Math.abs((x.b || 0) - (x.a || 0)));
    const same = (key) => (a.headerMap[key] || '') === (b.headerMap[key] || '');
    const checks = [
      { ok: same('system') && same('gpu'), text: 'the same machine and GPU' },
      { ok: same('build'), text: 'the same kind of build' },
      { ok: same('settings') && same('window'), text: 'the same settings and window' },
      {
        ok: va.gameSeconds > 0 && vb.gameSeconds > 0 &&
          Math.abs(va.gameSeconds - vb.gameSeconds) <= 0.2 * Math.max(va.gameSeconds, vb.gameSeconds),
        text: 'play of about the same length (' + va.gameSeconds + ' s and ' + vb.gameSeconds + ' s)',
      },
      {
        ok: (va.cpuOther == null || va.cpuOther < 15) && (vb.cpuOther == null || vb.cpuOther < 15),
        text: 'a machine left alone (other programs under 15 % of the CPU)',
      },
    ];
    return { a: va, b: vb, rows: rows.slice(0, 12), checks };
  }

  const api = {
    FORMAT, VERSION, BUDGET, HITCH, load, stats, secondAt, secondIndexAt, verdict, worstHitches,
    cause, culprit, isWrapper, shortName, phases, totals, placeGroup, timeline, framesBetween, agentText, compare,
  };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.PerfAnalysis = api;
})(typeof self !== 'undefined' ? self : this);
