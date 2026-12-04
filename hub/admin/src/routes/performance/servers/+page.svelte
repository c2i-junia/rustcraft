<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import PerfNav from '#lib/components/PerfNav.svelte';
	import Time from '#lib/components/Time.svelte';
	import WorkTable from '#lib/components/WorkTable.svelte';
	import { daysOf, hours, ms, plainKind, telemetryApi, type ServerList } from '#lib/telemetry.ts';

	const days = $derived(daysOf(page.url.searchParams));
	let list = $state<ServerList | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await telemetryApi.servers(days);
			if (ticket !== latest) return;
			list = result;
			error = null;
		} catch (failure) {
			if (ticket === latest) error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void days;
		load();
	});

	function open(id: string) {
		goto(resolve('/performance/servers/[id]', { id }));
	}
</script>

<svelte:head>
	<title>Servers · Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<div class="page-head">
		<div class="title">
			<h1>Performance</h1>
			<span class="sub">The runs of the hub's servers: their ticks, and what made them slow.</span>
		</div>
		<Button onclick={load}>Refresh</Button>
	</div>

	<PerfNav />

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !list}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else if list.servers.length === 0}
		<p class="card empty">No server sent its measures in this period.</p>
	{:else}
		<section class="card flush">
			<header>
				<h2>Runs</h2>
				<span class="muted">a tick is slow past 50 ms</span>
			</header>
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Server runs">
					<thead>
						<tr>
							<th scope="col">Started</th>
							<th scope="col">Realm</th>
							<th scope="col" class="hide-sm">Commit</th>
							<th scope="col" class="num hide-sm">Hours</th>
							<th scope="col" class="num">Tick p50</th>
							<th scope="col" class="num hide-sm">p95</th>
							<th scope="col" class="num hide-sm">Longest</th>
							<th scope="col" class="num">Slow ticks</th>
							<th scope="col" class="num hide-sm">Players</th>
						</tr>
					</thead>
					<tbody>
						{#each list.servers as server (server.id)}
							<tr class="clickable" onclick={() => open(server.id)}>
								<td class="nowrap">
									<a
										href={resolve('/performance/servers/[id]', { id: server.id })}
										onclick={(e) => e.stopPropagation()}><Time at={server.started_at} /></a
									>
									{#if !server.ended}<Badge tone="info">open</Badge>{/if}
								</td>
								<td
									>{server.realm_name ?? server.realm_id.slice(0, 8)}{#if server.realm_kind}<span class="faint"
										>{` · ${plainKind(server.realm_kind)}`}</span
									>{/if}</td
								>
								<td class="hide-sm mono-small">{server.build_commit}</td>
								<td class="num hide-sm">{hours(server.hours)}</td>
								<td class="num">{ms(server.tick_p50)}</td>
								<td class="num hide-sm">{ms(server.tick_p95)}</td>
								<td class="num hide-sm">{ms(server.tick_max)}</td>
								<td class="num">{server.slow_ticks}</td>
								<td class="num hide-sm">{server.players}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>

		<div class="grid two">
			<WorkTable
				title="The work of the slow ticks"
				note="in the slow ticks of every run"
				items={list.slow_work}
				ticks
			/>
			<WorkTable title="Mods" note="the time of each hook" items={list.mods} />
		</div>
	{/if}
</div>
