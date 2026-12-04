<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import TimeChart from '#lib/components/TimeChart.svelte';
	import Time from '#lib/components/Time.svelte';
	import WorkTable from '#lib/components/WorkTable.svelte';
	import { fullTime } from '#lib/format.ts';
	import {
		clock,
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
	<a class="crumb" href={resolve('/performance/servers')}>← Servers</a>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !server}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		<div class="page-head">
			<div class="title">
				<h1>
					{server.realm_name ?? server.realm_id.slice(0, 8)}
					{#if server.realm_kind}<span class="muted">· {plainKind(server.realm_kind)}</span>{/if}
				</h1>
				{#if server.ended}<Badge>ended</Badge>{:else}<Badge tone="info">open</Badge>{/if}
				<span class="sub"
					>{fullTime(server.started_at)} · {span(length)} · <span class="mono"
						>{server.build_commit}</span
					>
					· {server.cpu}</span
				>
			</div>
		</div>

		<section class="grid tiles" aria-label="The run in figures">
			<div class="card stat">
				<span class="label">Typical tick</span>
				<span class="value">{ms(server.tick_p50)}<small>{' ms'}</small></span>
			</div>
			<div class="card stat">
				<span class="label">Tick p95</span>
				<span class="value">{ms(server.tick_p95)}<small>{' ms'}</small></span>
			</div>
			<div class="card stat">
				<span class="label">Slow ticks</span>
				<span class="value">{server.slow_ticks}</span>
			</div>
			<div class="card stat">
				<span class="label">Most players</span>
				<span class="value">{server.players}</span>
			</div>
		</section>

		<section class="card">
			<header>
				<h2>Ticks</h2>
				<span class="muted">{hours(server.hours)} measured</span>
			</header>
			{#if server.series.t.length === 0}
				<p class="empty">No second of this run was kept: they go after 30 days.</p>
			{:else}
				<TimeChart
					label="Server ticks and players over the run"
					x={server.series.t}
					logLeft
					budget={50}
					right="players"
					height={260}
					lines={[
						{ label: 'Tick p50', values: server.series.tick_p50, color: '--accent', width: 2, format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Tick p95', values: server.series.tick_p95, color: '--info', dash: [5, 4], format: (v) => `${v.toFixed(1)} ms` },
						{ label: 'Slow tick', values: slowValues, color: '--danger', points: true, format: (v) => `${Math.round(v)} ms` },
						{ label: 'Players', values: server.series.players, color: '--faint', right: true, width: 1, format: (v) => `${Math.round(v)}` }
					]}
				/>
			{/if}
		</section>

		<section class="card flush">
			<header>
				<h2>The slowest ticks</h2>
				<span class="muted">{server.slow_ticks_list.length}</span>
			</header>
			{#if server.slow_ticks_list.length === 0}
				<p class="empty">No tick took over 50 ms.</p>
			{:else}
				<div class="table-wrap slow">
					<table aria-label="The slowest ticks">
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
									<td class="nowrap">{clock(tick.t)}</td>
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
					</table>
				</div>
			{/if}
			<footer class="table-foot">
				<span>Last batch <Time at={server.last_at} /></span>
			</footer>
		</section>

		<div class="grid two">
			<WorkTable title="The work of the slow ticks" items={server.slow_work} ticks />
			<WorkTable title="Its systems" note="the whole run" items={server.work} />
		</div>
		<WorkTable title="Mods" note="the time of each hook" items={server.mods} />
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
	.stat small {
		font-size: 0.875rem;
		font-weight: 500;
		color: var(--muted);
	}
	.slow {
		max-height: 420px;
		overflow-y: auto;
	}
	td.work {
		font-size: 0.8125rem;
		overflow-wrap: anywhere;
	}
	@media (max-width: 640px) {
		.tiles {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
</style>
