<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import { Panel, Pill, Table } from '#lib/ui/index.ts';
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

{#if error}
	<p class="form-error" role="alert">{error}</p>
{:else if !list}
	<p class="muted" aria-live="polite">Loading…</p>
{:else if list.servers.length === 0}
	<Panel title="Runs"><p class="muted">No server sent its measures in this period.</p></Panel>
{:else}
	<Panel title="Runs" count={list.servers.length} note="a tick is slow past 50 ms" flush>
		{#snippet footer()}The runs of the hub's servers: their ticks, and what made them slow.{/snippet}
		<div aria-busy={loading}>
			<Table label="Server runs" minWidth={820}>
				<thead>
					<tr>
						<th scope="col">Started</th>
						<th scope="col">Realm</th>
						<th scope="col">Commit</th>
						<th scope="col" class="num">Hours</th>
						<th scope="col" class="num">Tick p50</th>
						<th scope="col" class="num">p95</th>
						<th scope="col" class="num">Longest</th>
						<th scope="col" class="num">Slow ticks</th>
						<th scope="col" class="num">Players</th>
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
								{#if !server.ended}<Pill tone="info">open</Pill>{/if}
							</td>
							<td
								>{server.realm_name ?? server.realm_id.slice(0, 8)}{#if server.realm_kind}<span class="faint"
										>{` · ${plainKind(server.realm_kind)}`}</span
									>{/if}</td
							>
							<td class="mono-small">{server.build_commit}</td>
							<td class="num">{hours(server.hours)}</td>
							<td class="num">{ms(server.tick_p50)}</td>
							<td class="num">{ms(server.tick_p95)}</td>
							<td class="num">{ms(server.tick_max)}</td>
							<td class="num">{server.slow_ticks}</td>
							<td class="num">{server.players}</td>
						</tr>
					{/each}
				</tbody>
			</Table>
		</div>
	</Panel>

	<div class="two">
		<WorkTable
			title="The work of the slow ticks"
			note="in the slow ticks of every run"
			items={list.slow_work}
			ticks
		/>
		<WorkTable title="Mods" note="the time of each hook" items={list.mods} />
	</div>
{/if}

<style>
	.two {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 360px), 1fr));
		gap: 16px;
		align-items: start;
	}
	tr.clickable {
		cursor: pointer;
	}
</style>
