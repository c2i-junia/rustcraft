<script lang="ts">
	// The state of the codebase, read from /codebase.json (#lib/codebase.ts) and again each minute.
	import { onMount } from 'svelte';
	import TimeChart from '#lib/TimeChart.svelte';
	import { ago, big, fetchCodebase, num, short, type Codebase, type Day } from '#lib/codebase.ts';

	const REFRESH_MS = 60_000;

	let data = $state<Codebase | null>(null);
	let failed = $state(false);
	let now = $state(Date.now());
	let range = $state<'30' | '90' | 'all'>('30');

	onMount(() => {
		let alive = true;
		const refresh = async () => {
			const fresh = await fetchCodebase();
			if (!alive) return;
			if (fresh) data = fresh;
			failed = !fresh && !data;
		};
		refresh();
		const timer = setInterval(() => {
			now = Date.now();
			if (document.visibilityState === 'visible') refresh();
		}, REFRESH_MS);
		const clock = setInterval(() => (now = Date.now()), 15_000);
		return () => {
			alive = false;
			clearInterval(timer);
			clearInterval(clock);
		};
	});

	const days = $derived.by((): Day[] => {
		if (!data) return [];
		return range === 'all' ? data.daily : data.daily.slice(-Number(range));
	});
	const dayLabel = (date: string) =>
		new Date(`${date}T12:00:00`).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
	const linesPoints = $derived(
		days.map((d) => ({
			label: dayLabel(d.date),
			value: d.lines,
			detail: `${num(d.code)} of code`
		}))
	);
	const commitPoints = $derived(
		days.map((d) => ({
			label: dayLabel(d.date),
			value: d.commits,
			detail: `+${num(d.added)} −${num(d.removed)} lines`
		}))
	);
	const addedPoints = $derived(
		days.map((d) => ({
			label: dayLabel(d.date),
			value: d.added,
			detail: `−${num(d.removed)} removed · ${num(d.commits)} commits`
		}))
	);
	const hourPoints = $derived(
		(data?.hourly ?? []).map((h) => {
			const t = new Date(h.hour);
			return {
				label: t.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' }),
				value: h.commits,
				detail: `${t.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric' })} · +${num(h.added)} −${num(h.removed)}`
			};
		})
	);

	const updated = $derived(data ? (now - Date.parse(data.generated_at)) / 1000 : 0);
	const headAge = $derived(data?.head.time ? (now - Date.parse(data.head.time)) / 1000 : 0);
	const maxLang = $derived(Math.max(1, ...(data?.languages ?? []).map((l) => l.lines)));
	const maxArea = $derived(Math.max(1, ...(data?.areas ?? []).map((a) => a.lines)));
	const kinds = $derived(Object.entries(data?.kinds_30d ?? {}));
	const maxKind = $derived(Math.max(1, ...kinds.map(([, n]) => n)));
	const authors = $derived((data?.authors ?? []).filter((a) => a.commits >= 3).slice(0, 8));
	const since = $derived(
		data?.totals.first_commit
			? new Date(data.totals.first_commit).toLocaleDateString('en-GB', {
					month: 'long',
					year: 'numeric'
				})
			: ''
	);
	const windows = $derived(
		data
			? ([
					['Last 24 hours', data.windows['24h']],
					['Last 7 days', data.windows['7d']],
					['Last 30 days', data.windows['30d']]
				] as const)
			: []
	);
</script>

<svelte:head>
	<title>Code · Rustcraft</title>
	<meta name="description" content="The Rustcraft codebase, live: lines, languages, commits." />
	<link rel="canonical" href="https://rustcraft.dev/code/" />
</svelte:head>

<div class="inner">
	<p class="back"><a href="/">Rustcraft</a></p>
	<h1>Code</h1>
	{#if data}
		<p class="muted small">
			Read from <a href={`${data.repository}/commit/${data.head.sha}`}
				><code>{data.head.sha.slice(0, 9)}</code></a
			>
			on main, {ago(headAge)} · updated {ago(updated)} · every 2 minutes
		</p>

		<section class="tiles" aria-label="Totals">
			<div class="tile">
				<span class="label">Lines</span><span class="value">{big(data.totals.lines)}</span>
				<span class="sub">{num(data.totals.code)} of code</span>
			</div>
			<div class="tile">
				<span class="label">Files</span><span class="value">{big(data.totals.files)}</span>
				<span class="sub">{data.languages.length} languages</span>
			</div>
			<div class="tile">
				<span class="label">Commits</span><span class="value">{big(data.totals.commits)}</span>
				<span class="sub">since {since}</span>
			</div>
			<div class="tile">
				<span class="label">Contributors</span><span class="value"
					>{num(data.totals.contributors)}</span
				>
				<span class="sub">{data.windows['30d'].authors} this month</span>
			</div>
		</section>

		<section class="windows" aria-label="Recent activity">
			{#each windows as [label, w] (label)}
				<div class="window">
					<span class="label">Commits · {label}</span>
					<span class="value">{big(w.commits)}</span>
					<span class="sub">{w.authors} {w.authors === 1 ? 'person' : 'people'}</span>
				</div>
				<div class="window">
					<span class="label">Lines of code · {label}</span>
					{#if w.code_added !== undefined && w.code_removed !== undefined}
						<span class="value"
							><span class="plus">+{big(w.code_added)}</span>
							<span class="minus">−{big(w.code_removed)}</span></span
						>
					{/if}
					<span class="sub"
						>all files <span class="plus">+{num(w.added)}</span>
						<span class="minus">−{num(w.removed)}</span> · net {w.added - w.removed >= 0
							? '+'
							: '−'}{num(Math.abs(w.added - w.removed))}</span
					>
				</div>
			{/each}
		</section>

		<div class="ranges" role="group" aria-label="Range of the charts">
			{#each [['30', '30 days'], ['90', '90 days'], ['all', 'All']] as [key, label] (key)}
				<button
					type="button"
					class:on={range === key}
					aria-pressed={range === key}
					onclick={() => (range = key as typeof range)}>{label}</button
				>
			{/each}
		</div>

		<section class="card">
			<h2>Lines over time</h2>
			<p class="muted small">At the end of each day, all counted files.</p>
			<TimeChart points={linesPoints} kind="area" unit=" lines" height={220} />
		</section>

		<section class="card">
			<h2>Commits per day</h2>
			<TimeChart points={commitPoints} unit=" commits" />
		</section>

		<section class="card">
			<h2>Lines added per day</h2>
			<TimeChart points={addedPoints} unit=" added" />
		</section>

		<section class="card">
			<h2>Commits per hour, last 48 hours</h2>
			<TimeChart points={hourPoints} unit=" commits" height={150} />
		</section>

		<div class="two">
			<section class="card">
				<h2>Languages</h2>
				<ul class="bars">
					{#each data.languages as l (l.name)}
						<li>
							<span class="name">{l.name}</span>
							<span class="track"><span class="fill" style:width="{(l.lines / maxLang) * 100}%"></span></span>
							<span class="n" title="{num(l.files)} files">{short(l.lines)}</span>
						</li>
					{/each}
				</ul>
			</section>
			<section class="card">
				<h2>Folders</h2>
				<ul class="bars">
					{#each data.areas as a (a.name)}
						<li>
							<span class="name mono">{a.name}</span>
							<span class="track"><span class="fill" style:width="{(a.lines / maxArea) * 100}%"></span></span>
							<span class="n" title="{num(a.files)} files, {num(a.code)} lines of code">{short(a.lines)}</span>
						</li>
					{/each}
				</ul>
			</section>
		</div>

		<div class="two">
			<section class="card">
				<h2>Commit types, last 30 days</h2>
				<ul class="bars">
					{#each kinds as [kind, n] (kind)}
						<li>
							<span class="name mono">{kind}</span>
							<span class="track"><span class="fill" style:width="{(n / maxKind) * 100}%"></span></span>
							<span class="n">{num(n)}</span>
						</li>
					{/each}
				</ul>
			</section>
			<section class="card">
				<h2>Contributors</h2>
				<table>
					<thead><tr><th>Name</th><th>Commits</th><th>30 days</th></tr></thead>
					<tbody>
						{#each authors as a (a.name)}
							<tr><td>{a.name}</td><td>{num(a.commits)}</td><td>{num(a.commits_30d)}</td></tr>
						{/each}
					</tbody>
				</table>
			</section>
		</div>

		<section class="card">
			<h2>Latest commits</h2>
			<ul class="commits">
				{#each data.recent as c (c.sha)}
					<li>
						<a class="sha mono" href={`${data.repository}/commit/${c.sha}`}>{c.sha.slice(0, 7)}</a>
						<span class="title">{c.title}</span>
						<span class="meta"
							><span class="plus">+{num(c.added)}</span>
							<span class="minus">−{num(c.removed)}</span> · {c.author} · {ago(
								now / 1000 - c.time
							)}</span
						>
					</li>
				{/each}
			</ul>
		</section>
		<p class="muted small">
			Lines of text files in a known language (code, data such as RON and TOML, and Markdown);
			lock files and files over 1 MB are left out. Days are in {data.timezone} time.
		</p>
	{:else if failed}
		<p class="muted">The numbers are not available right now.</p>
	{:else}
		<p class="muted">Loading…</p>
	{/if}
</div>

<style>
	.inner {
		max-width: 960px;
		margin: 0 auto;
		padding: 24px 16px 48px;
	}
	.back a {
		font-family: var(--display);
		color: var(--fg);
		text-decoration: none;
	}
	h1,
	h2 {
		font-family: var(--display);
		font-weight: 500;
		margin: 0 0 8px;
	}
	h1 {
		font-size: 1.6rem;
	}
	h2 {
		font-size: 1.1rem;
	}
	.muted {
		color: var(--muted);
		margin: 4px 0;
	}
	.small {
		font-size: 0.875rem;
	}
	.mono,
	code {
		font-family: var(--mono);
		font-size: 0.85em;
	}
	.card {
		background: var(--surface);
		border: 1px solid var(--line);
		padding: 16px;
		margin-bottom: 16px;
		min-width: 0;
	}
	.tiles,
	.windows {
		display: grid;
		gap: 12px;
		margin: 16px 0;
	}
	.tiles {
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
	}
	/* each period on a row: its commits, and beside them its lines of code */
	.windows {
		grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
	}
	@media (max-width: 560px) {
		.windows {
			grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
		}
		.windows .value {
			font-size: 1.05rem;
		}
	}
	.tile,
	.window {
		background: var(--surface);
		border: 1px solid var(--line);
		padding: 12px 14px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.label {
		color: var(--muted);
		font-size: 0.8rem;
		text-transform: lowercase;
	}
	.value {
		font-family: var(--display);
		font-size: 1.7rem;
		line-height: 1.2;
		font-variant-numeric: tabular-nums;
	}
	.sub {
		color: var(--muted);
		font-size: 0.85rem;
	}

	.plus {
		color: #8fc27a;
	}
	.minus {
		color: #e08a7a;
	}
	.ranges {
		display: flex;
		gap: 6px;
		margin: 8px 0 12px;
	}
	.ranges button {
		font: inherit;
		font-size: 0.875rem;
		color: var(--muted);
		background: transparent;
		border: 1px solid var(--line);
		padding: 4px 12px;
		cursor: pointer;
	}
	.ranges button.on {
		color: var(--fg);
		border-color: var(--rust);
	}
	.two {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
		gap: 0 16px;
	}
	.bars {
		list-style: none;
		padding: 0;
		margin: 8px 0 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.bars li {
		display: grid;
		grid-template-columns: 7.5em 1fr 3.5em;
		align-items: center;
		gap: 10px;
		font-size: 0.875rem;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.track {
		height: 8px;
		background: var(--bg);
	}
	.track .fill {
		display: block;
		height: 100%;
		min-width: 2px;
		background: var(--rust);
		border-radius: 0 2px 2px 0;
	}
	.n {
		text-align: right;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.875rem;
		font-variant-numeric: tabular-nums;
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: 400;
	}
	th,
	td {
		padding: 4px 0;
		border-bottom: 1px solid var(--line);
	}
	th:not(:first-child),
	td:not(:first-child) {
		text-align: right;
	}
	.commits {
		list-style: none;
		padding: 0;
		margin: 8px 0 0;
	}
	.commits li {
		display: grid;
		grid-template-columns: 4.5em 1fr;
		gap: 0 10px;
		padding: 6px 0;
		border-bottom: 1px solid var(--line);
		font-size: 0.875rem;
	}
	.commits .title {
		overflow-wrap: anywhere;
	}
	.commits .meta {
		grid-column: 2;
		color: var(--muted);
		font-size: 0.8rem;
	}
	.sha {
		text-decoration: none;
	}
</style>
