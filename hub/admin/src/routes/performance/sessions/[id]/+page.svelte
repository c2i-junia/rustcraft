<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import TimeChart, { type Band, type Mark } from '#lib/components/TimeChart.svelte';
	import Time from '#lib/components/Time.svelte';
	import { clock as hourOf, clockSeconds, when } from '#lib/format.ts';
	import {
		Facts,
		LinkButton,
		MODE_LABEL,
		ModeDot,
		PageHeader,
		Panel,
		Pill,
		Stat,
		Table,
		type Fact,
		type Mode,
		type Tone
	} from '#lib/ui/index.ts';
	import { bytes } from '#lib/api/machine.ts';
	import {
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
			.map((event) => ({ x: event.t, color: '--mode-perf' })),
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

	const EVENT_TONE: Record<string, Tone> = {
		hitch: 'warn',
		mark: 'info',
		panic: 'danger',
		log: 'off',
		snapshot: 'ok'
	};

	/** The hour of the day (24 h) of a moment `t` seconds into the session. */
	function at(t: number): string {
		return session ? clockSeconds((session.started_at + t) * 1000) : '';
	}

	/** Where the session played, as the mode of the admin. */
	const MODE: Record<string, Mode> = { official: 'official', realm: 'realms', friend: 'invites' };

	function worldText(detail: SessionDetail): string {
		const header = detail.header;
		switch (header.kind) {
			case 'official':
				return header.game ? `${header.game} on the official server` : 'lobby of the official server';
			case 'realm':
				return header.realm_name ? `realm ${header.realm_name}` : 'a realm';
			case 'friend':
				return "a friend's world";
			case 'solo':
				return 'solo';
			case 'direct':
				return 'a server by its address';
			default:
				return plainKind(header.kind);
		}
	}

	function machineFacts(detail: SessionDetail): Fact[] {
		const header = detail.header;
		const facts: Fact[] = [
			{ label: 'GPU', value: detail.gpu },
			{ label: 'Driver', value: `${header.driver} · ${header.backend}` },
			{ label: 'CPU', value: `${header.cpu} · ${header.cores} threads` },
			{ label: 'Memory', value: bytes(header.ram_mib * 1024 * 1024) },
			{ label: 'System', value: header.os }
		];
		if (header.display) {
			const display = header.display;
			facts.push({
				label: 'Display',
				value: `${display.width}×${display.height}${display.refresh_hz ? ` at ${Math.round(display.refresh_hz)} Hz` : ''}${display.scale !== 1 ? `, scale ${display.scale}` : ''}`
			});
		}
		return facts;
	}

	function perRun(measure: Measure): string {
		return ms(measure.runs > 0 ? measure.total_ms / measure.runs : 0, 2);
	}
</script>

<svelte:head>
	<title>Session · Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{:else if !session}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		{@const header = session.header}
		{@const name = session.player ?? `Installation ${session.installation.slice(0, 8)}`}
		<PageHeader
			eyebrow="Performance · Sessions"
			mode="perf"
			title="{name} · {worldText(session)}"
			subtitle="{when(session.started_at)} – {hourOf(session.last_at)} · {span(session.seconds)} · build {session.build_commit}{session.build_dirty
				? '+'
				: ''} {session.build_profile}"
		>
			{#snippet actions()}
				<LinkButton href={resolve('/performance/sessions')}>All sessions</LinkButton>
				{#if session!.snapshots[0]}
					<LinkButton href={viewerHref(session!.snapshots[0].id)} external>Open the full report</LinkButton>
				{/if}
				{#if header.kind === 'realm' && header.realm_id}
					<LinkButton href="{resolve('/realms')}?realm={header.realm_id}">Its realm</LinkButton>
				{/if}
				{#if header.account_id}
					<LinkButton variant="primary" href={resolve('/players/[id]', { id: header.account_id })}
						>{session!.player ?? 'The player'}'s file</LinkButton
					>
				{/if}
			{/snippet}
			<div class="pills">
				{#if MODE[header.kind]}
					<span class="mode"><ModeDot mode={MODE[header.kind]} />{MODE_LABEL[MODE[header.kind]]}</span>
				{/if}
				{#if session.ended}<Pill tone="off">ended</Pill>{:else}<Pill tone="info" dot>open</Pill>{/if}
			</div>
		</PageHeader>

		<section class="tiles" aria-label="The session in figures">
			<Stat label="Median FPS" value={fps(session.frame_p50)} unit="fps" />
			<Stat label="Under 30 FPS" value={percent(session.under30_share)} />
			<Stat label="Hitches" value={session.hitches} />
			<Stat label="Marks" value={session.marks} note="lags the player marked (F9)" />
		</section>

		<Panel title="Timeline" note="Click a moment to see what its minute ran.">
			{#if session.series.t.length === 0}
				<p class="muted">No second of this session was kept: they go after 30 days.</p>
			{:else}
				<TimeChart
					label="Frames, GPU, server ticks and hitches over the session"
					x={session.series.t}
					origin={session.started_at}
					logLeft
					budget={1000 / 60}
					{bands}
					{marks}
					onpick={pick}
					height={280}
					lines={[
						{ label: 'Frame p50', values: session.series.frame_p50, color: '--mode-perf', width: 2, format: (v) => `${v.toFixed(1)} ms` },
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
					<span><i class="swatch line-mark"></i>player's mark</span>
					<span><i class="swatch line-info"></i>full report</span>
					<span><i class="swatch dash-ok"></i>60 FPS</span>
					<span>{gameSeconds.length} seconds</span>
				</p>
			{/if}
		</Panel>

		<div bind:this={minuteCard} aria-live="polite">
			<Panel
				title={minute ? `The minute from ${at(minute.t)}` : 'A minute'}
				note={minute ? 'its total time, runs and longest run' : undefined}
			>
				{#if minuteError}
					<p class="form-error" role="alert">{minuteError}</p>
				{:else if !minute}
					<p class="muted">Click the timeline, or an event below, to see the systems, zones and passes of its minute.</p>
				{:else}
					<div class="minute">
						{#each [{ title: 'Systems', list: minute.systems }, { title: 'Timed zones', list: minute.zones }, { title: 'GPU passes', list: minute.passes }] as group (group.title)}
							<Table label={group.title} minWidth={360}>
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
											<td class="name mono-small" title={measure.name}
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
							</Table>
						{/each}
					</div>
				{/if}
			</Panel>
		</div>

		<Panel title="Machine">
			<Facts facts={machineFacts(session)} label="The machine of the session" />
		</Panel>

		<Panel title="Game">
			<dl class="facts">
				<dt>Build</dt>
				<dd>
					{header.build_version} · <span class="mono">{session.build_commit}</span>{session.build_dirty
						? ' (with changes)'
						: ''} · {session.build_profile}
				</dd>
				<dt>World</dt>
				<dd>
					{plainKind(header.kind)}{header.game ? ` · ${header.game}` : ''}{#if header.realm_name}
						·
						{#if header.kind === 'realm' && header.realm_id}<a href="{resolve('/realms')}?realm={header.realm_id}"
								>{header.realm_name}</a
							>{:else}{header.realm_name}{/if}{/if}
				</dd>
				{#if header.account_id}
					<dt>Account</dt>
					<dd><a href={resolve('/players/[id]', { id: header.account_id })}>{session.player ?? header.account_id}</a></dd>
				{/if}
				<dt>Installation</dt>
				<dd class="mono-small id">{session.installation}</dd>
				{#each Object.entries(header.settings) as [setting, value] (setting)}
					<dt>{setting.replaceAll('_', ' ')}</dt>
					<dd>{value}</dd>
				{/each}
			</dl>
		</Panel>

		{#if session.snapshots.length > 0 || session.servers.length > 0}
			<Panel title="Full reports and servers">
				<ul class="links">
					{#each session.snapshots as snapshot (snapshot.id)}
						<li>
							<a href={viewerHref(snapshot.id)} target="_blank" rel="noopener"
								>Open the report of {at(snapshot.t)} in the viewer</a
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
			</Panel>
		{/if}

		<Panel title="Events" count={shownEvents.length} flush>
			{#snippet footer()}Last batch <Time at={session!.last_at} />{/snippet}
			{#if shownEvents.length === 0}
				<p class="empty">Nothing happened worth a line.</p>
			{:else}
				<div class="events">
					<Table label="Events" minWidth={640}>
						<thead>
							<tr>
								<th scope="col">At</th>
								<th scope="col">What</th>
								<th scope="col">Cause</th>
								<th scope="col">Detail</th>
							</tr>
						</thead>
						<tbody>
							{#each shownEvents as event, index (index)}
								<tr>
									<td class="nowrap"
										><button class="linkish" onclick={() => pick(event.t)} title="See its minute"
											>{at(event.t)}</button
										></td
									>
									<td><Pill tone={EVENT_TONE[event.kind] ?? 'off'}>{event.kind}</Pill></td>
									<td class="mono-small">{culpritText(event.culprit)}</td>
									<td class="detail">{eventText(event)}</td>
								</tr>
							{/each}
						</tbody>
					</Table>
				</div>
			{/if}
		</Panel>
	{/if}
</div>

<style>
	.mode {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 13px;
		color: var(--fg-2);
	}
	.pills {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-top: 8px;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
		gap: 12px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 16px;
		margin: 8px 0 0;
		font-size: 12px;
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
	.line-mark {
		width: 2px;
		background: var(--mode-perf);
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
	.minute {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 360px), 1fr));
		gap: 12px;
	}
	.minute td.name {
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
		font-size: 13px;
		overflow-wrap: anywhere;
		min-width: 200px;
	}
	.linkish {
		padding: 0;
		border: 0;
		background: none;
		color: var(--link);
		font: inherit;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.linkish:hover {
		text-decoration: underline;
	}
</style>
