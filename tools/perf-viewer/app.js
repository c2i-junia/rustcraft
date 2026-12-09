// The perf viewer's page: four views of a report's data (overview, hitches, systems, compare),
// drawn from analysis.js's sums. Served by tools/perf-viewer/serve.py (`just perf-viewer`), which
// lists the reports of the game folders; opened as a file, it reads the one given or dropped;
// with `?url=`, it reads that report (the hub's admin serves it so, for a player's snapshot).
(function () {
  'use strict';
  const A = window.PerfAnalysis;
  const view = document.getElementById('view');
  const tip = document.getElementById('tip');
  const pick = document.getElementById('reportPick');

  const state = {
    rec: null,
    recB: null,
    nameA: '',
    nameB: '',
    reports: [],
    view: 'overview',
    second: null,
    hitch: 0,
    cause: 'all',
    group: 'all',
    query: '',
    sort: 'perFrame',
    runners: false,
    error: '',
  };

  // ---------- helpers ----------
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const n1 = (x) => (x == null || Number.isNaN(x) ? '–' : Number(x).toFixed(1));
  const n2 = (x) => (x == null || Number.isNaN(x) ? '–' : Number(x).toFixed(2));
  const n0 = (x) => (x == null || Number.isNaN(x) ? '–' : Math.round(x).toLocaleString('en-US'));
  const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
  const CAUSE = { game: 'game', render: 'render', tool: 'measuring tool' };
  const PLACE_COLOR = { main: 'var(--main)', render: 'var(--render)', elsewhere: 'var(--server)', runners: 'var(--tool)' };
  const STATE_COLOR = { Menu: '#3a3f4d', PreGameLoading: '#5a6075', Game: '#2f6b55' };
  // A frame's time on a square-root scale up to 250 ms: the 16.7 and 33.3 lines stay apart
  const sqrtY = (ms, h) => Math.sqrt(clamp(ms, 0, 250) / 250) * h;

  function showTip(e, html) {
    tip.innerHTML = html;
    tip.hidden = false;
    const x = Math.min(e.clientX + 14, window.innerWidth - tip.offsetWidth - 8);
    tip.style.left = x + 'px';
    tip.style.top = e.clientY + 14 + 'px';
  }
  const hideTip = () => { tip.hidden = true; };

  // ---------- loading ----------
  async function fetchJson(url) {
    const res = await fetch(url);
    if (!res.ok) throw new Error(url + ': ' + res.status);
    return res.json();
  }

  function setReport(data, name, which) {
    try {
      const rec = A.load(data);
      if (which === 'B') { state.recB = rec; state.nameB = name; } else {
        state.rec = rec; state.nameA = name; state.second = null; state.hitch = 0;
      }
      state.error = '';
    } catch (err) {
      state.error = name + ': ' + err.message;
    }
    render();
  }

  function readFile(file, which) {
    const reader = new FileReader();
    reader.onload = () => {
      try { setReport(JSON.parse(reader.result), file.name, which); } catch (err) {
        state.error = file.name + ': ' + err.message; render();
      }
    };
    reader.readAsText(file);
  }

  async function loadListed(path, which) {
    const listed = state.reports.find((r) => r.path === path);
    const name = listed ? listed.name + ' — ' + listed.folder : path;
    try { setReport(await fetchJson('reports/' + encodeURIComponent(path).replace(/%2F/g, '/')), name, which); } catch (err) {
      state.error = err.message; render();
    }
  }

  // `?url=` names a report of this site to open (the hub's admin links a snapshot so); one of
  // another site is refused, the page's own cookies going with the request.
  function givenUrl() {
    const given = new URLSearchParams(location.search).get('url');
    if (!given) return null;
    const url = new URL(given, location.href);
    if (url.origin !== location.origin) throw new Error('?url= must be a report of this site');
    return url;
  }

  async function init() {
    let url = null;
    try { url = givenUrl(); } catch (err) { state.error = err.message; }
    if (url) {
      try { setReport(await fetchJson(url.href), url.pathname.split('/').pop(), 'A'); } catch (err) {
        state.error = err.message; render();
      }
      return;
    }
    try {
      state.reports = await fetchJson('reports.json');
    } catch (_) {
      state.reports = [];
    }
    if (state.reports.length) {
      pick.hidden = false;
      pick.innerHTML = state.reports.map((r, i) => '<option value="' + i + '">' + esc(r.name) + ' — ' + esc(r.folder) + '</option>').join('');
      await loadListed(state.reports[0].path, 'A');
    } else {
      render();
    }
  }

  pick.addEventListener('change', () => loadListed(state.reports[pick.value].path, 'A'));
  document.getElementById('fileA').addEventListener('change', (e) => e.target.files[0] && readFile(e.target.files[0], 'A'));
  document.querySelectorAll('nav button').forEach((b) => b.addEventListener('click', () => { state.view = b.dataset.view; render(); }));
  document.addEventListener('dragover', (e) => { e.preventDefault(); const z = document.querySelector('.empty'); if (z) z.classList.add('drag'); });
  document.addEventListener('drop', (e) => {
    e.preventDefault();
    const file = e.dataTransfer.files[0];
    if (file) readFile(file, state.view === 'compare' && state.rec ? 'B' : 'A');
  });

  // ---------- views ----------
  function render() {
    hideTip();
    document.querySelectorAll('nav button').forEach((b) => b.setAttribute('aria-current', b.dataset.view === state.view ? 'page' : 'false'));
    const err = state.error ? '<div class="err">' + esc(state.error) + '</div>' : '';
    if (!state.rec) {
      view.innerHTML = err + '<div class="empty"><h2>Drop a report’s .json here</h2><p>The game writes it beside each report’s .txt, in <code>&lt;game folder&gt;/perf-reports/</code>. Run <code>just perf-viewer</code> to list them here.</p></div>';
      return;
    }
    const views = { overview, hitches, systems, compare };
    view.innerHTML = err + views[state.view]();
    bind();
  }

  function sessionLine(rec) {
    const h = rec.headerMap;
    return [h.session, h.gpu, h.window && h.window.split(',')[0], h.settings && h.settings.split(',').slice(0, 2).join(',')]
      .filter(Boolean).map(esc).join(' · ');
  }

  function overview() {
    const rec = state.rec;
    const v = A.verdict(rec);
    const f = v.frames;
    const ph = A.phases(rec);
    const worst = v.worst;
    const title = f
      ? (f.p50 <= A.BUDGET + 0.5 ? 'Steady at ' : 'Typically ') + Math.round(1000 / f.p50) + ' FPS, ' + v.hitches + ' hitches' +
        (worst ? ', the worst ' + n1(worst.frame) + ' ms at t=' + n1(worst.t) + ' s' : '')
      : 'No frame of play recorded: only menus or loading';
    return '<section class="row" style="align-items:flex-end">' +
      '<div style="flex:999 1 520px"><div class="sub">' + sessionLine(rec) + '</div><h1>' + esc(title) + '</h1></div>' +
      '<div class="tiles" style="flex:1 1 560px;grid-template-columns:repeat(auto-fit,minmax(125px,1fr))">' +
      tile(f ? n1(f.p50) : '–', 'frame p50, ms') +
      tile(f ? n1(f.p99) : '–', 'frame p99, ms', f && f.p99 > A.HITCH ? 'var(--bad)' : '') +
      tile(v.hitches, 'hitches', v.hitches ? 'var(--bad)' : '') +
      tile(v.cpuOther == null ? '–' : Math.round(v.cpuOther) + ' %', 'CPU of other programs', v.cpuOther >= 25 ? 'var(--mainSoft)' : '') +
      '</div></section>' +
      timelinePanel(rec) +
      (state.second != null ? framesPanel(rec) : '') +
      '<section class="row"><div style="flex:1 1 380px;display:flex;flex-direction:column;gap:18px">' + phasesPanel(ph) + logPanel(rec) + '</div>' + suspectsPanel(rec) + '</section>';
  }

  function tile(value, label, color) {
    return '<div class="tile"><div class="v" style="color:' + (color || 'var(--ink)') + '">' + esc(value) + '</div><div class="l">' + esc(label) + '</div></div>';
  }

  function timelinePanel(rec) {
    const rows = A.timeline(rec);
    const N = Math.max(rows.length, 1);
    const H = 220;
    const maxBacklog = Math.max(1, ...rows.map((r) => r.backlog));
    let bars = '';
    let band = '';
    let backlog = '';
    rows.forEach((r, i) => {
      const fmax = r.fmax || 0;
      const h = sqrtY(fmax, H);
      const color = r.main50 > A.BUDGET ? 'var(--main)' : 'var(--render)';
      const sel = state.second === i ? ' stroke="#fff" stroke-width="0.15"' : '';
      bars += '<rect x="' + (i + 0.1) + '" y="' + (H - h) + '" width="0.8" height="' + h + '" fill="' + color + '"' + sel + '/>';
      band += '<rect x="' + i + '" y="0" width="1" height="8" fill="' + (STATE_COLOR[r.state] || '#7a5b2e') + '"' + (r.ui !== 'Closed' ? ' opacity="0.55"' : '') + '/>';
      const bh = (r.backlog / maxBacklog) * 30;
      backlog += '<rect x="' + (i + 0.1) + '" y="' + (30 - bh) + '" width="0.8" height="' + bh + '" fill="#6b7286"/>';
    });
    const line = (ms, color) => '<line x1="0" x2="' + N + '" y1="' + (H - sqrtY(ms, H)) + '" y2="' + (H - sqrtY(ms, H)) + '" stroke="' + color + '" stroke-dasharray="4 4" vector-effect="non-scaling-stroke" stroke-width="1.5"/>';
    const axis = [250, 100, 33, 17, 0].map((ms) => '<span class="axis" style="bottom:' + sqrtY(ms, H) + 'px">' + ms + '</span>').join('');
    const t0 = rows.length ? rows[0].t : 0;
    const t1 = rows.length ? rows[rows.length - 1].t : 0;
    return '<section class="panel"><div class="row" style="gap:8px 20px;align-items:baseline"><h2>Worst frame of each second</h2>' +
      '<div class="legend"><span><i class="sw" style="background:var(--render)"></i>main thread within budget</span>' +
      '<span><i class="sw" style="background:var(--main)"></i>main thread over 16.7 ms (p50)</span>' +
      '<span><i class="sw" style="background:var(--good);height:2px"></i>60 FPS</span><span><i class="sw" style="background:var(--bad);height:2px"></i>hitch</span></div>' +
      '<div class="grow"></div><span class="sub" style="margin:0">Click a second to see its frames</span></div>' +
      '<div style="display:flex;gap:8px;margin-top:10px"><div class="chart" style="width:34px;height:' + H + 'px">' + axis + '</div>' +
      '<div class="chart" style="flex:1"><svg id="tl" viewBox="0 0 ' + N + ' ' + H + '" preserveAspectRatio="none" style="height:' + H + 'px;cursor:pointer">' +
      bars + line(A.BUDGET, 'var(--good)') + line(A.HITCH, 'var(--bad)') + '</svg>' +
      '<svg viewBox="0 0 ' + N + ' 8" preserveAspectRatio="none" style="height:8px;margin-top:6px">' + band + '</svg>' +
      '<svg viewBox="0 0 ' + N + ' 30" preserveAspectRatio="none" style="height:30px;margin-top:4px">' + backlog + '</svg>' +
      '<div class="legend" style="justify-content:space-between;margin-top:4px"><span class="mono">' + n1(t0) + ' s</span>' +
      '<span><i class="sw" style="background:#3a3f4d"></i>menu <i class="sw" style="background:#5a6075;margin-left:8px"></i>loading <i class="sw" style="background:#2f6b55;margin-left:8px"></i>game (paler: a UI open) · grey bars: meshing backlog, up to ' + n0(maxBacklog) + '</span>' +
      '<span class="mono">' + n1(t1) + ' s</span></div></div></div></section>';
  }

  function framesPanel(rec) {
    const s = rec.seconds[state.second];
    const from = s.t - 3;
    const to = s.t + 1;
    const frames = A.framesBetween(rec, from, to);
    const H = 160;
    const N = Math.max(frames.length, 1);
    const cap = 120;
    const y = (ms) => (clamp(ms, 0, cap) / cap) * H;
    let bars = '';
    frames.forEach((f, i) => {
      let base = H;
      for (const [ms, color] of [[f.main, 'var(--main)'], [f.wait, 'var(--render)'], [f.extract, 'var(--server)'], [Math.max(0, f.frame - f.main - f.wait - f.extract), '#4b5263']]) {
        const h = y(ms);
        base -= h;
        bars += '<rect x="' + (i + 0.1) + '" y="' + base + '" width="0.8" height="' + h + '" fill="' + color + '"/>';
      }
    });
    const line = (ms, c) => '<line x1="0" x2="' + N + '" y1="' + (H - y(ms)) + '" y2="' + (H - y(ms)) + '" stroke="' + c + '" stroke-dasharray="4 4" vector-effect="non-scaling-stroke"/>';
    const p = s.player;
    return '<section class="panel"><div class="row" style="gap:8px 20px;align-items:baseline"><h2>Frames from t=' + n1(from) + ' to ' + n1(to) + ' s</h2>' +
      '<div class="legend"><span><i class="sw" style="background:var(--main)"></i>main</span><span><i class="sw" style="background:var(--render)"></i>wait render</span><span><i class="sw" style="background:var(--server)"></i>extract</span><span><i class="sw" style="background:#4b5263"></i>other</span></div>' +
      '<div class="grow"></div><button class="btn ghost" data-act="closeSecond">Close</button></div>' +
      '<div class="chart" style="margin-top:10px"><svg id="fz" viewBox="0 0 ' + N + ' ' + H + '" preserveAspectRatio="none" style="height:' + H + 'px">' + bars + line(A.BUDGET, 'var(--good)') + line(A.HITCH, 'var(--bad)') + '</svg>' +
      '<div class="sub">' + frames.length + ' frames, capped at ' + cap + ' ms. That second (' + esc(s.state) + '): ' + n0(s.chunks_received) + ' chunks applied, ' + n0(s.backlog) + ' in the meshing backlog, ' +
      n0(s.meshes_shown) + ' meshes shown, CPU ' + n1(s.cpu_busy) + ' % (the game ' + n1(s.cpu_game) + ' %)' +
      (s.server && s.server.tick ? ', server tick max ' + n1(s.server.tick.max) + ' ms' : '') +
      (p ? ', player at ' + p.position.map(Math.round).join(' ') + ', ' + n1(p.speed) + ' blocks/s' + (p.flying ? ', flying' : '') : '') + '.</div></div></section>';
  }

  function phasesPanel(ph) {
    const max = Math.max(1, ...ph.bins.map((b) => b.render + b.game + b.tool));
    const cols = ph.bins.map((b, i) => {
      const n = b.render + b.game + b.tool;
      const seg = (k, c) => (b[k] ? '<div style="height:' + (b[k] / max) * 100 + 'px;background:' + c + '"></div>' : '');
      return '<div style="flex:1;display:flex;flex-direction:column;justify-content:flex-end;align-items:stretch;height:130px">' +
        '<div class="mono" style="text-align:center;font-size:12px">' + (n || '') + '</div>' + seg('tool', 'var(--tool)') + seg('game', 'var(--main)') + seg('render', 'var(--render)') +
        '<div class="mono" style="text-align:center;font-size:11px;color:var(--mute);border-top:1px solid var(--line2)">.' + i + '</div></div>';
    }).join('');
    const note = ph.total < 8
      ? 'Too few hitches to see a beat.'
      : ph.steady
        ? '<b>' + ph.peakCount + ' of ' + ph.amongCount + '</b> ' + (ph.among === 'render' ? 'hitches waiting for the render thread' : 'hitches') +
          ' fall at x.' + ph.span[0] + (ph.span[1] === ph.span[0] ? '' : '–x.' + ph.span[1]) +
          ' s of the clock: something runs at a steady beat, maybe outside the game (a timer, another program polling the GPU).'
        : 'The hitches fall all over the second: no steady beat.';
    return '<div class="panel"><h2>When in the second</h2><p class="sub">Where each hitch fell in the wall clock’s second, in tenths. Blue: main waited for the render thread; orange: the game’s own work.</p>' +
      '<div style="display:flex;gap:6px">' + cols + '</div><div class="note" style="margin-top:12px">' + note + '</div></div>';
  }

  function suspectTag(text) {
    if (/integrated server|server's|generation queue/i.test(text)) return 'server';
    if (/Other programs|debug build/i.test(text)) return 'machine';
    if (/wait render|render thread|GPU/i.test(text)) return 'render';
    return 'game';
  }

  function suspectsPanel(rec) {
    const items = rec.suspects.map((s) => {
      const tag = suspectTag(s);
      return '<div style="display:flex;gap:10px;align-items:flex-start;padding:10px;border:1px solid var(--line2);border-radius:10px">' +
        '<span class="tag ' + tag + '">' + tag + '</span><span style="flex:1;font-size:14px">' + esc(s) + '</span></div>';
    }).join('');
    return '<div class="panel" style="flex:1.4 1 520px"><h2>Suspects</h2><p class="sub">What the report found, as in its text.</p><div class="list" style="gap:8px">' +
      (items || '<div class="sub">None.</div>') + '</div></div>';
  }

  function logPanel(rec) {
    const problems = (rec.log && rec.log.problems) || [];
    const items = problems.map((p) => '<div class="mono" style="font-size:12px;padding:6px 0;border-bottom:1px solid var(--line2)">' +
      '<span class="tag ' + (p.level === 'ERROR' ? 'render' : 'game') + '">' + esc(p.level.toLowerCase()) + '</span> ' +
      (p.count > 1 ? '<b>×' + p.count + '</b> ' : '') + '<span style="color:var(--mute)">t=' + n1(p.first) + (p.count > 1 ? '–' + n1(p.last) : '') + ' s · ' + esc(p.target) + '</span>' +
      '<div title="' + esc(p.message) + '" style="margin-top:3px;word-break:break-word;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden">' + esc(p.message) + '</div></div>').join('');
    return '<div class="panel"><h2>Log</h2><p class="sub">Its warnings and errors, each told once with how often it came.</p>' +
      (items || '<div class="sub">None.</div>') + '</div>';
  }

  function hitches() {
    const rec = state.rec;
    const all = A.worstHitches(rec, 20);
    const list = all.filter((h) => state.cause === 'all' || A.cause(h) === state.cause);
    if (!all.length) return '<section class="panel"><h2>No hitch in this report</h2></section>';
    const h = list[clamp(state.hitch, 0, list.length - 1)] || all[0];
    const items = list.map((x, i) => '<button class="item" data-hitch="' + i + '" aria-pressed="' + (x === h) + '">' +
      '<span class="mono" style="width:56px;color:var(--mute);font-size:12px">t=' + n1(x.t) + '</span>' +
      '<span class="mono" style="width:56px;font-weight:600">' + n1(x.frame) + '</span>' +
      '<span class="what mono" style="font-size:12px">' + esc(A.culprit(x)) + '</span><span class="tag ' + A.cause(x) + '">' + CAUSE[A.cause(x)] + '</span></button>').join('');
    const chips = ['all', 'game', 'render', 'tool'].map((c) => '<button class="chip" data-cause="' + c + '" aria-pressed="' + (state.cause === c) + '">' + (c === 'all' ? 'all' : CAUSE[c]) + '</button>').join('');
    return '<section class="row">' +
      '<aside class="panel" style="flex:1 1 360px"><h2 style="margin-bottom:8px">The ' + all.length + ' worst</h2><div class="chips" style="margin-bottom:10px">' + chips + '</div><div class="list">' + items + '</div></aside>' +
      '<div style="flex:999 1 640px;display:flex;flex-direction:column;gap:18px">' + hitchDetail(rec, h, all) + '</div></section>';
  }

  function hitchDetail(rec, h, all) {
    const s = A.secondAt(rec, h.t);
    const parts = [
      ['first', h.phases[0], '#8a6a3a'], ['fixed', h.phases[1], '#8a6a3a'], ['update', h.phases[2], '#b07b3c'],
      ['post', h.phases[3], 'var(--main)'], ['last', h.phases[4], '#8a6a3a'],
      ['wait render', h.outside[0], 'var(--render)'], ['extract', h.outside[1], 'var(--server)'], ['other', h.outside[2], '#4b5263'],
    ];
    const total = Math.max(h.frame, 0.001);
    const anat = parts.map(([name, ms, c]) => '<div title="' + name + ' ' + n1(ms) + ' ms" style="width:' + (ms / total) * 100 + '%;background:' + c + '">' + (ms / total > 0.12 ? name + ' ' + n1(ms) : '') + '</div>').join('');
    const groups = {};
    for (const [name, ms, place] of h.systems) {
      if (place === 'schedule runners' || A.isWrapper(name) || ms < 0.05) continue;
      const g = A.placeGroup(place);
      (groups[g] = groups[g] || []).push([name, ms, place]);
    }
    const sysRows = ['main', 'render', 'elsewhere'].filter((g) => groups[g]).map((g) =>
      '<h3 style="font-size:14px;margin:12px 0 6px;color:var(--soft)">' + { main: 'Main thread', render: 'Extract and render world', elsewhere: 'Elsewhere (server, tasks)' }[g] + '</h3>' +
      groups[g].slice(0, 12).map(([name, ms, place]) => barRow(A.shortName(name) + ' (' + place + ')', ms, total, PLACE_COLOR[g], name)).join('') +
      (groups[g].length > 12 ? '<div class="sub" style="margin:4px 0 0">and ' + (groups[g].length - 12) + ' more, under ' + n1(groups[g][11][1]) + ' ms each</div>' : '')).join('');
    const zoneRows = (list, label) => (list.length ? '<h3 style="font-size:14px;margin:12px 0 6px;color:var(--soft)">' + label + '</h3>' + list.filter(([, ms]) => ms >= 0.05).slice(0, 8).map(([n, ms]) => barRow(n, ms, total, '#6b7286')).join('') : '');
    const culprit = A.culprit(h);
    const same = all.filter((x) => x !== h && A.culprit(x) === culprit).slice(0, 6);
    const p = s && s.player;
    return '<div><div class="sub mono" style="margin:0">t=' + n1(h.t) + ' s' + (s ? ' · ' + esc(s.state) : '') + '</div>' +
      '<h1>' + n1(h.frame) + ' ms: ' + esc(culprit) + '</h1></div>' +
      '<div class="panel"><h2 style="margin-bottom:10px">Where the frame went</h2><div class="anat">' + anat +
      '<div class="budget" style="left:' + Math.min(100, (A.BUDGET / total) * 100) + '%"></div></div>' +
      '<div class="legend" style="margin-top:8px">' + parts.map(([n, ms]) => '<span class="mono">' + n + ' ' + n1(ms) + '</span>').join('') +
      '<span style="color:var(--good)">┆ 16.7 ms budget</span><span class="mono">render thread’s frame ' + n1(h.render) + '</span></div></div>' +
      '<div class="panel"><h2>What ran in it</h2><p class="sub">Bar: share of the frame. Systems run in parallel on several threads, so they may add up to more.</p>' +
      sysRows + zoneRows(h.main_zones, 'Timed zones in main’s systems') + zoneRows(h.zones, 'Timed zones on all threads') + '</div>' +
      (s ? '<div class="kv">' + tile(n0(s.backlog), 'in the meshing backlog') + tile(n0(s.chunks_received), 'chunks applied that second') +
        tile(p ? n1(p.speed) + ' b/s' : '–', p ? 'player at ' + p.position.map(Math.round).join(' ') : 'no player') +
        tile(s.server && s.server.tick ? n1(s.server.tick.max) + ' ms' : '–', 'worst server tick') +
        tile(n1(s.cpu_busy - s.cpu_game) + ' %', 'CPU of other programs') + '</div>' : '') +
      '<div class="row" style="gap:8px;align-items:center"><span class="sub" style="margin:0">Same culprit:</span>' +
      (same.length ? same.map((x) => '<button class="chip mono" data-goto="' + all.indexOf(x) + '">t=' + n1(x.t) + ' · ' + n1(x.frame) + '</button>').join('') : '<span class="sub" style="margin:0">none</span>') +
      '<div class="grow"></div><button class="btn" data-act="copy">Copy for an agent</button></div>';
  }

  function barRow(label, ms, total, color, title) {
    return '<div style="display:grid;grid-template-columns:minmax(0,1fr) 70px;gap:10px;align-items:center;margin:3px 0">' +
      '<div><div class="mono" style="font-size:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis" title="' + esc(title || label) + '">' + esc(label) + '</div>' +
      '<div class="bar"><i style="width:' + clamp((ms / total) * 100, 0.5, 100) + '%;background:' + color + '"></i></div></div>' +
      '<div class="mono" style="text-align:right;font-weight:600">' + n1(ms) + '</div></div>';
  }

  function systems() {
    const rec = state.rec;
    const q = state.query.toLowerCase();
    let rows = A.totals(rec, 'systems', true).filter((z) => {
      const g = A.placeGroup(z.place);
      if (g === 'runners' && !state.runners) return false;
      return (state.group === 'all' || g === state.group) && (!q || z.name.toLowerCase().includes(q));
    });
    rows.sort((a, b) => b[state.sort] - a[state.sort]);
    rows = rows.slice(0, 80);
    const top = Math.max(0.001, ...rows.map((r) => r.perFrame));
    const head = (key, label) => '<th class="num"><button data-sort="' + key + '">' + label + (state.sort === key ? ' ▾' : '') + '</button></th>';
    const body = rows.map((z) => {
      const g = A.placeGroup(z.place);
      return '<tr><td class="mono" style="font-size:13px" title="' + esc(z.name) + '">' + esc(A.shortName(z.name)) + '</td>' +
        '<td><span class="tag ' + ({ main: 'game', render: 'render', elsewhere: 'server', runners: 'tool' }[g]) + '">' + esc(z.place) + '</span></td>' +
        '<td style="width:28%"><div style="display:flex;align-items:center;gap:8px"><div class="bar" style="flex:1"><i style="width:' + (z.perFrame / top) * 100 + '%;background:' + PLACE_COLOR[g] + '"></i></div><span class="mono" style="width:52px;text-align:right">' + n2(z.perFrame) + '</span></div></td>' +
        '<td class="num" style="color:' + (z.longest > A.HITCH ? 'var(--bad)' : z.longest > A.BUDGET ? 'var(--mainSoft)' : 'inherit') + ';font-weight:600">' + n1(z.longest) + '</td>' +
        '<td class="num">' + n1(z.callsPerSecond) + '</td><td class="num" style="color:var(--soft)">' + n0(z.worstSecond) + '</td></tr>';
    }).join('');
    const chips = [['all', 'all'], ['main', 'main thread'], ['render', 'render'], ['elsewhere', 'elsewhere']].map(([k, l]) => '<button class="chip" data-group="' + k + '" aria-pressed="' + (state.group === k) + '">' + l + '</button>').join('');
    const zones = A.totals(rec, 'zones', true).slice(0, 14);
    const ztop = Math.max(0.001, ...zones.map((z) => z.perFrame));
    const zrows = zones.map((z) => '<div style="margin:6px 0"><div style="display:flex;justify-content:space-between;gap:8px;font-size:13px"><span class="mono" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">' + esc(z.name) + '</span>' +
      '<span class="mono" style="flex:none;color:var(--soft)">' + n2(z.perFrame) + ' · <b style="color:' + (z.longest > A.HITCH ? 'var(--bad)' : 'var(--ink)') + '">' + n1(z.longest) + '</b></span></div>' +
      '<div class="bar" style="height:6px;margin-top:3px"><i style="width:' + Math.max(1, (z.perFrame / ztop) * 100) + '%;background:' + (z.name.startsWith('server.') ? 'var(--server)' : 'var(--render)') + '"></i></div></div>').join('');
    return '<h1>Who costs the most, on average and at worst</h1>' +
      '<div class="row" style="gap:10px;align-items:center"><input id="q" type="search" placeholder="Search a system…" value="' + esc(state.query) + '" style="flex:1 1 240px;max-width:360px;font-size:16px">' + chips +
      '<div class="grow"></div><label class="sub" style="margin:0;display:flex;gap:6px;align-items:center"><input id="runners" type="checkbox"' + (state.runners ? ' checked' : '') + '> show schedule runners</label></div>' +
      '<section class="row"><div class="panel scroll" style="flex:999 1 720px;padding:4px 6px"><table><thead><tr><th>System</th><th>Where</th>' +
      head('perFrame', 'ms per frame') + head('longest', 'longest') + head('callsPerSecond', 'runs/s') + head('worstSecond', 'worst second') + '</tr></thead><tbody>' + body + '</tbody></table></div>' +
      '<aside class="panel" style="flex:1 1 340px"><h2>Timed zones</h2><p class="sub">perf_scope! spans of the game, on any thread: ms per frame · <b>longest</b>.</p>' + zrows +
      '<div class="note" style="margin-top:12px">A system cheap on average but long at worst makes hitches without weighing on the mean: sort by longest.</div></aside></section>';
  }

  function compare() {
    if (!state.recB) {
      const opts = state.reports.map((r, i) => '<option value="' + i + '">' + esc(r.name) + ' — ' + esc(r.folder) + '</option>').join('');
      return '<h1>Compare with another report</h1><div class="empty"><p>A: <b class="mono">' + esc(state.nameA) + '</b></p><p>Pick B, the report after a change:</p>' +
        (opts ? '<p><select id="pickB"><option value="">a listed report…</option>' + opts + '</select></p>' : '') +
        '<p><label class="btn ghost" for="fileB" style="cursor:pointer">Open B…</label><input id="fileB" type="file" accept=".json" hidden></p><p class="sub">or drop it here</p></div>';
    }
    const c = A.compare(state.rec, state.recB);
    const fa = c.a.frames;
    const fb = c.b.frames;
    const arrow = (a, b, lowerBetter) => {
      if (a == null || b == null) return '';
      const better = lowerBetter ? b < a * 0.97 : b > a * 1.03;
      const worse = lowerBetter ? b > a * 1.03 : b < a * 0.97;
      return better ? 'var(--good)' : worse ? 'var(--bad)' : 'var(--ink)';
    };
    const delta = (label, a, b, fmt, lowerBetter = true) => '<div class="tile"><div class="v" style="font-size:18px">' + fmt(a) + ' → <span style="color:' + arrow(a, b, lowerBetter) + '">' + fmt(b) + '</span></div><div class="l">' + label + '</div></div>';
    const max = Math.max(1, ...c.rows.map((r) => Math.max(r.a || 0, r.b || 0)));
    const rows = c.rows.map((r) => {
      const a = r.a == null ? 0 : r.a;
      const b = r.b == null ? 0 : r.b;
      const color = r.b == null ? 'var(--good)' : r.a == null ? 'var(--bad)' : arrow(a, b, true);
      const lo = (Math.min(a, b) / max) * 100;
      return '<div class="dumb"><span class="mono" style="font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="' + esc(r.name) + '">' + esc(A.shortName(r.name)) + '</span>' +
        '<div class="track"><div class="ln" style="left:0;right:0;background:var(--field)"></div><div class="ln" style="left:' + lo + '%;width:' + (Math.abs(a - b) / max) * 100 + '%;background:' + color + ';opacity:.6"></div>' +
        (r.a != null ? '<div class="dot" style="left:' + (a / max) * 100 + '%;background:var(--mute)"></div>' : '') +
        (r.b != null ? '<div class="dot" style="left:' + (b / max) * 100 + '%;background:' + color + '"></div>' : '') + '</div>' +
        '<span class="mono" style="text-align:right;font-size:13px">' + (r.a == null ? 'absent' : n1(r.a)) + ' → <b style="color:' + color + '">' + (r.b == null ? 'absent' : n1(r.b)) + '</b></span></div>';
    }).join('');
    const checks = c.checks.map((k) => '<div><span style="color:' + (k.ok ? 'var(--good)' : 'var(--mainSoft)') + '">' + (k.ok ? '✓' : '!') + '</span> ' + esc(k.text) + '</div>').join('');
    return '<div class="row" style="gap:10px;align-items:center"><span class="tag tool">A</span><span class="mono">' + esc(state.nameA) + '</span><span class="sub" style="margin:0">→</span>' +
      '<span class="tag" style="background:#16261f;color:var(--good)">B</span><span class="mono">' + esc(state.nameB) + '</span><div class="grow"></div>' +
      '<button class="btn ghost" data-act="swap">Swap</button><button class="btn ghost" data-act="clearB">Another B</button></div>' +
      '<div class="tiles">' + delta('frame p50, ms', fa && fa.p50, fb && fb.p50, n1) + delta('frame p99, ms', fa && fa.p99, fb && fb.p99, n1) +
      delta('frame max, ms', fa && fa.max, fb && fb.max, n1) + delta('hitches', c.a.hitches, c.b.hitches, n0) +
      delta('CPU of other programs, %', c.a.cpuOther, c.b.cpuOther, n0) + '</div>' +
      '<section class="panel"><div class="row" style="gap:8px 18px;align-items:baseline;margin-bottom:10px"><h2>Longest run of the systems that moved the most</h2>' +
      '<div class="legend"><span><i class="sw" style="background:var(--mute);border-radius:50%"></i>A</span><span><i class="sw" style="background:var(--good);border-radius:50%"></i>B better</span><span><i class="sw" style="background:var(--bad);border-radius:50%"></i>B worse</span></div></div>' +
      rows + '<div class="sub" style="margin-top:8px">0 to ' + n1(max) + ' ms. “absent”: not timed in that report’s seconds of play.</div></section>' +
      '<section class="panel" style="background:#1d2433;border:0"><h2 style="margin-bottom:6px">Measured alike?</h2>' + checks + '</section>';
  }

  // ---------- events ----------
  function bind() {
    const tl = document.getElementById('tl');
    if (tl) {
      const rows = A.timeline(state.rec);
      const at = (e) => clamp(Math.floor(((e.clientX - tl.getBoundingClientRect().left) / tl.getBoundingClientRect().width) * rows.length), 0, rows.length - 1);
      tl.addEventListener('mousemove', (e) => {
        const r = rows[at(e)];
        showTip(e, '<span class="mono">t=' + n1(r.t) + ' s · ' + esc(r.state) + '</span><br>worst frame <b>' + n1(r.fmax) + '</b> ms, p50 ' + n1(r.f50) +
          '<br>main p50 ' + n1(r.main50) + ', wait render ' + n1(r.wait) + '<br>backlog ' + n0(r.backlog) + ', chunks ' + n0(r.received) + (r.serverTick != null ? '<br>server tick max ' + n1(r.serverTick) : ''));
      });
      tl.addEventListener('mouseleave', hideTip);
      tl.addEventListener('click', (e) => { state.second = at(e); render(); });
    }
    const fz = document.getElementById('fz');
    if (fz) {
      const s = state.rec.seconds[state.second];
      const frames = A.framesBetween(state.rec, s.t - 3, s.t + 1);
      fz.addEventListener('mousemove', (e) => {
        const box = fz.getBoundingClientRect();
        const f = frames[clamp(Math.floor(((e.clientX - box.left) / box.width) * frames.length), 0, frames.length - 1)];
        if (f) showTip(e, '<span class="mono">t=' + n2(f.t) + ' s</span><br>frame <b>' + n1(f.frame) + '</b> ms<br>main ' + n1(f.main) + ', wait render ' + n1(f.wait) + ', extract ' + n1(f.extract));
      });
      fz.addEventListener('mouseleave', hideTip);
    }
    view.querySelectorAll('[data-act=closeSecond]').forEach((b) => b.addEventListener('click', () => { state.second = null; render(); }));
    view.querySelectorAll('[data-hitch]').forEach((b) => b.addEventListener('click', () => { state.hitch = Number(b.dataset.hitch); render(); }));
    view.querySelectorAll('[data-cause]').forEach((b) => b.addEventListener('click', () => { state.cause = b.dataset.cause; state.hitch = 0; render(); }));
    view.querySelectorAll('[data-goto]').forEach((b) => b.addEventListener('click', () => { state.cause = 'all'; state.hitch = Number(b.dataset.goto); render(); }));
    view.querySelectorAll('[data-act=copy]').forEach((b) => b.addEventListener('click', async () => {
      const all = A.worstHitches(state.rec, 20).filter((h) => state.cause === 'all' || A.cause(h) === state.cause);
      const h = all[clamp(state.hitch, 0, all.length - 1)];
      try { await navigator.clipboard.writeText(A.agentText(state.rec, h)); b.textContent = 'Copied'; } catch (_) { b.textContent = 'Copy failed'; }
    }));
    view.querySelectorAll('[data-group]').forEach((b) => b.addEventListener('click', () => { state.group = b.dataset.group; render(); }));
    view.querySelectorAll('[data-sort]').forEach((b) => b.addEventListener('click', () => { state.sort = b.dataset.sort; render(); }));
    const q = document.getElementById('q');
    if (q) {
      q.addEventListener('input', () => {
        state.query = q.value;
        const pos = q.selectionStart;
        render();
        const again = document.getElementById('q');
        again.focus();
        again.setSelectionRange(pos, pos);
      });
    }
    const runners = document.getElementById('runners');
    if (runners) runners.addEventListener('change', () => { state.runners = runners.checked; render(); });
    const pickB = document.getElementById('pickB');
    if (pickB) pickB.addEventListener('change', () => pickB.value !== '' && loadListed(state.reports[pickB.value].path, 'B'));
    const fileB = document.getElementById('fileB');
    if (fileB) fileB.addEventListener('change', (e) => e.target.files[0] && readFile(e.target.files[0], 'B'));
    view.querySelectorAll('[data-act=swap]').forEach((b) => b.addEventListener('click', () => {
      [state.rec, state.recB, state.nameA, state.nameB] = [state.recB, state.rec, state.nameB, state.nameA];
      render();
    }));
    view.querySelectorAll('[data-act=clearB]').forEach((b) => b.addEventListener('click', () => { state.recB = null; render(); }));
  }

  init();
})();
