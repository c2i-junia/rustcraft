<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import TimeChart from '#lib/components/TimeChart.svelte';
	import Time from '#lib/components/Time.svelte';
	import WorkTable from '#lib/components/WorkTable.svelte';
	import { clockSeconds, fullTime } from '#lib/format.ts';
	import { LinkButton, PageHeader, Panel, Pill, Stat, Table } from '#lib/ui/index.ts';
	import {
		hours,
		ms,
		plainKind,
		shortName,
		span,
		telemetryApi,
		type ServerDetail
	} from '#lib/telemetry.ts';

	const id = $derived(page.params.id ?? '');
	let server = $state<ServerDetail | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		const current = id;
		server = null;
		telemetryApi.server(current).then(
			(result) => {
				if (current === id) {
					server = result;
					error = null;
				}
			},
			(failure) => (error = messageOf(failure))
		);
	});

	/** The longest tick of each second that had a slow one, null elsewhere: markers. */
	const slowValues = $derived(
		server ? server.series.tick_max.map((v, i) => (server!.series.slow_ticks[i] > 0 ? v : null)) : []
	);
	const length = $derived(server ? server.last_at - server.started_at : 0);
</script>

<svelte:head>
	<title>Server · Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{:else if !server}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		{@const started = server.started_at}
		<PageHeader
			eyebrow="Performance · Servers"
			mode="perf"
			title="{server.realm_name ?? server.realm_id.slice(0, 8)}{server.realm_kind
				? ` · ${plainKind(server.realm_kind)}`
				: ''}"
			subtitle="{fullTime(server.started_at)} · {span(length)} · build {server.build_commit} · {server.cpu}"
		>
			{#snippet actions()}
				<LinkButton href={resolve('/performance/servers')}>All servers</LinkButton>
				{#if server!.realm_kind === 'hosted'}
					<LinkButton href="{resolve('/realms')}?realm={server!.realm_id}">Its realm</LinkButton>
				{/if}
			{/snippet}
			<div class="pills">
				{#if server.ended}<Pill tone="off">ended</Pill>{:else}<Pill tone="info" dot>open</Pill>{/if}
			</div>
		</PageHeader>

		<section class="tiles" aria-label="The run in figures">
			<Stat label="Typical tick" value={ms(server.tick_p50)} unit="ms" />
			<Stat label="Tick p95" value={ms(server.tick_p95)} unit="ms" />
			<Stat label="Slow ticks" value={server.slow_ticks} note="over 50 ms" />
			<Stat label="Most players" value={server.players} />
		</section>

		<Panel title="Ticks" note="{hours(server.hours)} measured">
			{#if server.series.t.length === 0}
				<p class="muted">No second of this run was kept: they go after 30 days.</p>
			{:else}
				<TimeChart
					label="Server ticks and players over the run"
					x={server.series.t}
					origin={started}
					logLeft
					budget={50}
					right="players"
					height={260}
					lines={[
						{ label: 'Tick p50', values: server.series.tick_p50, color: '--mode-perf', width: 2, format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Tick p95', values: server.series.tick_p95, color: '--info', dash: [5, 4], format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Slow tick', values: slowValues, color: '--danger', points: true, format: (v) => `${Math.round(v)} ms` },
						{ label: 'Players', values: server.series.players, color: '--faint', right: true, width: 1, format: (v) => `${Math.round(v)}` }
					]}
				/>
			{/if}
		</Panel>

		<Panel title="The slowest ticks" count={server.slow_ticks_list.length} flush>
			{#snippet footer()}Last batch <Time at={server!.last_at} />{/snippet}
			{#if server.slow_ticks_list.length === 0}
				<p class="empty">No tick took over 50 ms.</p>
			{:else}
				<div class="slow">
					<Table label="The slowest ticks" minWidth={480}>
						<thead>
							<tr>
								<th scope="col">At</th>
								<th scope="col" class="num">Tick</th>
								<th scope="col">Its work</th>
							</tr>
						</thead>
						<tbody>
							{#each server.slow_ticks_list as tick, index (index)}
								<tr>
									<td class="nowrap">{clockSeconds((started + tick.t) * 1000)}</td>
									<td class="num">{ms(tick.ms)}</td>
									<td class="work"
										>{tick.work
											.slice(0, 4)
											.map(([name, time]) => `${shortName(name)} ${ms(time)}`)
											.join(', ')}</td
									>
								</tr>
							{/each}
						</tbody>
					</Table>
				</div>
			{/if}
		</Panel>

		<div class="two">
			<WorkTable title="The work of the slow ticks" items={server.slow_work} ticks />
			<WorkTable title="Its systems" note="the whole run" items={server.work} />
		</div>
		<WorkTable title="Mods" note="the time of each hook" items={server.mods} />
	{/if}
</div>

<style>
	.pills {
		margin-top: 8px;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
		gap: 12px;
	}
	.two {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 360px), 1fr));
		gap: 16px;
		align-items: start;
	}
	.slow {
		max-height: 420px;
		overflow-y: auto;
	}
	td.work {
		font-size: 13px;
		overflow-wrap: anywhere;
	}
</style>
