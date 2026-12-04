<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import TimeChart, { type Band, type Mark } from '#lib/components/TimeChart.svelte';
	import Time from '#lib/components/Time.svelte';
	import { fullTime } from '#lib/format.ts';
	import { bytes } from '#lib/api/machine.ts';
	import {
		clock,
		fps,
		ms,
		percent,
		plainKind,
		shortName,
		span,
		telemetryApi,
		viewerHref,
		type Measure,
		type Minute,
		type SessionDetail,
		type TelemetryEvent
	} from '#lib/telemetry.ts';

	const id = $derived(page.params.id ?? '');
	let session = $state<SessionDetail | null>(null);
	let error = $state<string | null>(null);
	let minute = $state<Minute | null>(null);
	let minuteError = $state<string | null>(null);
	let minuteCard = $state<HTMLElement>();

	$effect(() => {
		const current = id;
		session = null;
		minute = null;
		telemetryApi.session(current).then(
			(result) => {
				if (current === id) {
					session = result;
					error = null;
				}
			},
			(failure) => (error = messageOf(failure))
		);
	});

	async function pick(t: number) {
		minuteError = null;
		try {
			minute = await telemetryApi.minute(id, t);
			minuteCard?.scrollIntoView({ behavior: 'smooth', block: 'start' });
		} catch (failure) {
			minuteError = messageOf(failure);
		}
	}

	/** The hitches at their second: the longest frame of each, null elsewhere. */
	const hitchValues = $derived.by(() => {
		if (!session) return [];
		const values: (number | null)[] = session.series.t.map(() => null);
		for (const event of session.events) {
			if (event.kind !== 'hitch' || event.ms === null) continue;
			const index = Math.min(Math.max(Math.ceil(event.t) - 1, 0), values.length - 1);
			values[index] = Math.max(values[index] ?? 0, event.ms);
		}
		return values;
	});

	/** The server's longest tick at each second: the paired server's, or the integrated one's. */
	const tickValues = $derived.by(() => {
		if (!session) return [];
		const server = session.servers[0];
		if (!server) return session.series.tick_max;
		const byT = new Map(server.t.map((t, i) => [Math.round(t), server.tick_max[i]]));
		return session.series.t.map((t) => byT.get(Math.round(t)) ?? null);
	});

	const hasGpu = $derived(session?.series.gpu.some((v) => v !== null) ?? false);
	const hasTicks = $derived(tickValues.some((v) => v !== null));

	const STATE_COLOR: Record<string, string> = {
		PreGameLoading: '--warn',
		Menu: '--faint'
	};
	const bands = $derived<Band[]>(
		(session?.states ?? [])
			.filter((span) => span.state in STATE_COLOR)
			.map((span) => ({ from: span.from, to: span.to, color: STATE_COLOR[span.state] }))
	);
	const marks = $derived<Mark[]>([
		...(session?.events ?? [])
			.filter((event) => event.kind === 'mark')
			.map((event) => ({ x: event.t, color: '--accent' })),
		...(session?.snapshots ?? []).map((snapshot) => ({ x: snapshot.t, color: '--info' }))
	]);

	const gameSeconds = $derived(
		session ? session.series.frames.filter((_, i) => session!.series.t[i] > 0) : []
	);

	/** The events worth a line: all but the state changes into the same state. */
	const shownEvents = $derived(session?.events ?? []);

	function eventText(event: TelemetryEvent): string {
		const detail = event.detail as Record<string, unknown>;
		switch (event.kind) {
			case 'hitch': {
				const top = (detail.top as [string, number][] | undefined) ?? [];
				const what = top
					.slice(0, 3)
					.map(([name, time]) => `${shortName(name)} ${ms(time)}`)
					.join(', ');
				return `${ms(event.ms)} ms frame${what ? ` — ${what}` : ''}`;
			}
			case 'mark':
				return 'The player marked a lag';
			case 'state':
				return `Entered ${detail.to}`;
			case 'setting':
			case 'window':
				return String(detail.change ?? '');
			case 'log':
				return `${detail.level} ${detail.target}: ${detail.message}`;
			case 'panic':
				return `${detail.message}${detail.location ? ` at ${detail.location}` : ''}`;
			case 'snapshot':
				return `Full report sent (${detail.reason})`;
			default:
				return '';
		}
	}

	function culpritText(culprit: string | null): string {
		if (!culprit) return '';
		const [by, ...rest] = culprit.split(':');
		const name = rest.join(':');
		return name ? `${by}: ${shortName(name)}` : by;
	}

	const EVENT_TONE: Record<string, 'danger' | 'warn' | 'info' | 'accent' | 'muted'> = {
		hitch: 'warn',
		mark: 'accent',
		panic: 'danger',
		log: 'muted',
		snapshot: 'info'
	};

	function perRun(measure: Measure): string {
		return ms(measure.runs > 0 ? measure.total_ms / measure.runs : 0, 2);
	}
</script>

<svelte:head>
	<title>Session · Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<a class="crumb" href={resolve('/performance/sessions')}>← Sessions</a>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !session}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		{@const header = session.header}
		<div class="page-head">
			<div class="title">
				<h1>
					{session.player ?? `Installation ${session.installation.slice(0, 8)}`}
					<span class="muted">· {plainKind(session.kind)}{header.realm_name ? ` · ${header.realm_name}` : ''}</span>
				</h1>
				{#if session.ended}<Badge>ended</Badge>{:else}<Badge tone="info">open</Badge>{/if}
				<span class="sub"
					>{fullTime(session.started_at)} · {span(session.seconds)} · <span class="mono"
						>{session.build_commit}{session.build_dirty ? '+' : ''}</span
					>
					{session.build_profile}</span
				>
			</div>
		</div>

		<section class="grid tiles" aria-label="The session in figures">
			<div class="card stat">
				<span class="label">Typical FPS</span>
				<span class="value">{fps(session.frame_p50)}</span>
			</div>
			<div class="card stat">
				<span class="label">Under 30 FPS</span>
				<span class="value">{percent(session.under30_share)}</span>
			</div>
			<div class="card stat">
				<span class="label">Hitches</span>
				<span class="value">{session.hitches}</span>
			</div>
			<div class="card stat">
				<span class="label">Marks</span>
				<span class="value">{session.marks}</span>
			</div>
		</section>

		<section class="card">
			<header>
				<h2>Timeline</h2>
				<span class="muted">Click a moment to see what its minute ran.</span>
			</header>
			{#if session.series.t.length === 0}
				<p class="empty">No second of this session was kept: they go after 30 days.</p>
			{:else}
				<TimeChart
					label="Frames, GPU, server ticks and hitches over the session"
					x={session.series.t}
					logLeft
					budget={1000 / 60}
					{bands}
					{marks}
					onpick={pick}
					height={280}
					lines={[
						{ label: 'Frame p50', values: session.series.frame_p50, color: '--accent', width: 2, format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Frame p95', values: session.series.frame_p95, color: '--info', dash: [5, 4], format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Longest', values: session.series.frame_max, color: '--faint', width: 1, format: (v) => `${v.toFixed(1)} ms` },
						...(hasGpu
							? [{ label: 'GPU', values: session.series.gpu, color: '--ok', width: 1, format: (v: number) => `${v.toFixed(1)} ms` }]
							: []),
						...(hasTicks
							? [{ label: 'Server tick (max)', values: tickValues, color: '--warn', width: 1, format: (v: number) => `${v.toFixed(1)} ms` }]
							: []),
						{ label: 'Hitch', values: hitchValues, color: '--danger', points: true, format: (v) => `${Math.round(v)} ms` }
					]}
				/>
				<p class="legend muted">
					<span><i class="swatch band-warn"></i>loading</span>
					<span><i class="swatch line-accent"></i>player's mark</span>
					<span><i class="swatch line-info"></i>full report</span>
					<span><i class="swatch dash-ok"></i>60 FPS</span>
					<span>{gameSeconds.length} seconds</span>
				</p>
			{/if}
		</section>

		<section class="card" bind:this={minuteCard} aria-live="polite">
			<header>
				<h2>{minute ? `The minute from ${clock(minute.t)}` : 'A minute'}</h2>
				{#if minute}<span class="muted">its total time, runs and longest run</span>{/if}
			</header>
			{#if minuteError}
				<p class="form-error" role="alert">{minuteError}</p>
			{:else if !minute}
				<p class="muted">Click the timeline, or an event below, to see the systems, zones and passes of its minute.</p>
			{:else}
				<div class="grid two minute">
					{#each [{ title: 'Systems', list: minute.systems }, { title: 'Timed zones', list: minute.zones }, { title: 'GPU passes', list: minute.passes }] as group (group.title)}
						<div class="table-wrap">
							<table aria-label={group.title}>
								<thead>
									<tr>
										<th scope="col">{group.title}</th>
										<th scope="col" class="num">Total ms</th>
										<th scope="col" class="num">ms/run</th>
										<th scope="col" class="num">Longest</th>
									</tr>
								</thead>
								<tbody>
									{#each group.list as measure (measure.name + measure.place)}
										<tr>
											<td class="name" title={measure.name}
												>{shortName(measure.name)}{#if measure.place}<span class="faint">{` · ${measure.place}`}</span>{/if}</td
											>
											<td class="num">{Math.round(measure.total_ms)}</td>
											<td class="num">{perRun(measure)}</td>
											<td class="num">{ms(measure.max_ms)}</td>
										</tr>
									{:else}
										<tr><td colspan="4" class="faint">None timed.</td></tr>
									{/each}
								</tbody>
							</table>
						</div>
					{/each}
				</div>
			{/if}
		</section>

		<div class="grid two">
			<section class="card">
				<header><h2>Machine</h2></header>
				<dl class="facts">
					<dt>GPU</dt>
					<dd>{session.gpu}</dd>
					<dt>Driver</dt>
					<dd>{header.driver} · {header.backend}</dd>
					<dt>CPU</dt>
					<dd>{header.cpu} · {header.cores} threads</dd>
					<dt>Memory</dt>
					<dd>{bytes(header.ram_mib * 1024 * 1024)}</dd>
					<dt>System</dt>
					<dd>{header.os}</dd>
					{#if header.display}
						<dt>Display</dt>
						<dd>
							{header.display.width}×{header.display.height}{header.display.refresh_hz
								? ` at ${Math.round(header.display.refresh_hz)} Hz`
								: ''}{header.display.scale !== 1 ? `, scale ${header.display.scale}` : ''}
						</dd>
					{/if}
				</dl>
			</section>
			<section class="card">
				<header><h2>Game</h2></header>
				<dl class="facts">
					<dt>Build</dt>
					<dd>
						{header.build_version} · <span class="mono">{session.build_commit}</span>{session.build_dirty
							? ' (with changes)'
							: ''} · {session.build_profile}
					</dd>
					<dt>World</dt>
					<dd>
						{plainKind(header.kind)}{header.game ? ` · ${header.game}` : ''}{header.realm_name
							? ` · ${header.realm_name}`
							: ''}
					</dd>
					{#if header.account_id}
						<dt>Account</dt>
						<dd><a href={resolve('/accounts/[id]', { id: header.account_id })}>{session.player}</a></dd>
					{/if}
					<dt>Installation</dt>
					<dd class="mono-small id">{session.installation}</dd>
					{#each Object.entries(header.settings) as [name, value] (name)}
						<dt>{name.replaceAll('_', ' ')}</dt>
						<dd>{value}</dd>
					{/each}
				</dl>
			</section>
		</div>

		{#if session.snapshots.length > 0 || session.servers.length > 0}
			<section class="card">
				<header><h2>Full reports and servers</h2></header>
				<ul class="links">
					{#each session.snapshots as snapshot (snapshot.id)}
						<li>
							<a href={viewerHref(snapshot.id)} target="_blank" rel="noopener"
								>Open the report of {clock(snapshot.t)} in the viewer</a
							>
							<span class="muted">· {snapshot.reason} · {bytes(snapshot.bytes)}</span>
						</li>
					{/each}
					{#each session.servers as server (server.id)}
						<li>
							<a href={resolve('/performance/servers/[id]', { id: server.id })}
								>The run of {header.realm_name ?? 'its realm'}'s server</a
							>
							<span class="muted"
								>· {server.slow_ticks.reduce((a, b) => a + b, 0)} slow ticks during the session</span
							>
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		<section class="card flush">
			<header>
				<h2>Events</h2>
				<span class="muted">{shownEvents.length}</span>
			</header>
			{#if shownEvents.length === 0}
				<p class="empty">Nothing happened worth a line.</p>
			{:else}
				<div class="table-wrap events">
					<table aria-label="Events">
						<thead>
							<tr>
								<th scope="col">At</th>
								<th scope="col">What</th>
								<th scope="col" class="hide-sm">Cause</th>
								<th scope="col">Detail</th>
							</tr>
						</thead>
						<tbody>
							{#each shownEvents as event, index (index)}
								<tr>
									<td class="nowrap"
										><button class="linkish" onclick={() => pick(event.t)} title="See its minute"
											>{clock(event.t)}</button
										></td
									>
									<td><Badge tone={EVENT_TONE[event.kind] ?? 'muted'}>{event.kind}</Badge></td>
									<td class="hide-sm mono-small">{culpritText(event.culprit)}</td>
									<td class="detail">{eventText(event)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
			<footer class="table-foot">
				<span>Last batch <Time at={session.last_at} /></span>
			</footer>
		</section>
	{/if}
</div>

<style>
	h1 .muted {
		font-weight: 500;
	}
	.tiles {
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 140px), 1fr));
	}
	.stat {
		gap: 4px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 16px;
		font-size: 0.75rem;
	}
	.swatch {
		display: inline-block;
		width: 12px;
		height: 10px;
		margin-inline-end: 5px;
		vertical-align: -1px;
	}
	.band-warn {
		background: color-mix(in oklab, var(--warn) 25%, transparent);
	}
	.line-accent {
		width: 2px;
		background: var(--accent);
	}
	.line-info {
		width: 2px;
		background: var(--info);
	}
	.dash-ok {
		height: 0;
		border-top: 2px dashed var(--ok);
		vertical-align: 3px;
	}
	.minute table td.name {
		max-width: 28ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	dd.id {
		white-space: normal;
		overflow-wrap: anywhere;
	}
	.links {
		margin: 0;
		padding-inline-start: 18px;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.events {
		max-height: 520px;
		overflow-y: auto;
	}
	td.detail {
		font-size: 0.8125rem;
		overflow-wrap: anywhere;
		min-width: 200px;
	}
	.linkish {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font: inherit;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.linkish:hover {
		text-decoration: underline;
	}
	@media (max-width: 640px) {
		.tiles {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		td.detail {
			min-width: 0;
		}
	}
</style>
