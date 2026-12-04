<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import { Panel, Pill, Table } from '#lib/ui/index.ts';
	import { bytes } from '#lib/api/machine.ts';
	import {
		daysOf,
		fps,
		hours,
		ms,
		percent,
		telemetryApi,
		type MachineItem
	} from '#lib/telemetry.ts';

	const days = $derived(daysOf(page.url.searchParams));
	let machines = $state<MachineItem[] | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await telemetryApi.machines(days);
			if (ticket !== latest) return;
			machines = result.machines;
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

	const behind = $derived((machines ?? []).filter((machine) => machine.behind).length);
</script>

<svelte:head>
	<title>Machines · Performance · Rustcraft hub admin</title>
</svelte:head>

{#if error}
	<p class="form-error" role="alert">{error}</p>
{:else if !machines}
	<p class="muted" aria-live="polite">Loading…</p>
{:else if machines.length === 0}
	<Panel title="Machines"><p class="muted">No machine played in this period.</p></Panel>
{:else}
	<Panel
		title="Machines"
		count={machines.length}
		note={behind > 0 ? `${behind} left behind` : undefined}
		flush
	>
		{#snippet footer()}
			Each GPU and system, in game. Left behind: over 20 % of the time under 30 FPS, or a median frame
			slower than 45 FPS. A GPU opens its sessions.
		{/snippet}
		<div aria-busy={loading}>
			<Table label="Machines" minWidth={760}>
				<thead>
					<tr>
						<th scope="col">GPU</th>
						<th scope="col">System</th>
						<th scope="col" class="num">Players</th>
						<th scope="col" class="num">Hours</th>
						<th scope="col" class="num">FPS</th>
						<th scope="col" class="num">p95 ms</th>
						<th scope="col" class="num">&lt; 30 FPS</th>
						<th scope="col" class="num">Hitches/min</th>
					</tr>
				</thead>
				<tbody>
					{#each machines as machine (machine.gpu + machine.os + machine.backend)}
						<tr class:behind={machine.behind}>
							<th scope="row">
								<a
									class="gpu"
									href={resolve('/performance/sessions') +
										`?gpu=${encodeURIComponent(machine.gpu)}&days=${days}`}>{machine.gpu}</a
								>
								{#if machine.behind}<Pill tone="danger">behind</Pill>{/if}
								<span class="faint details"
									>{machine.backend} · {machine.drivers.join(', ')} · {machine.cpus.join(', ')} ·
									{machine.cores} threads · {bytes(machine.ram_mib * 1024 * 1024)}</span
								>
							</th>
							<td>{machine.os}</td>
							<td class="num">{machine.players}</td>
							<td class="num">{hours(machine.hours)}</td>
							<td class="num">{fps(machine.frame_p50)}</td>
							<td class="num">{ms(machine.frame_p95)}</td>
							<td class="num">{percent(machine.under30_share)}</td>
							<td class="num">{machine.hitches_per_min.toFixed(2)}</td>
						</tr>
					{/each}
				</tbody>
			</Table>
		</div>
	</Panel>
{/if}

<style>
	.gpu {
		font-weight: 600;
	}
	.details {
		display: block;
		font-size: 12px;
		font-weight: 400;
		overflow-wrap: anywhere;
	}
	tr.behind th {
		box-shadow: inset 3px 0 0 var(--danger);
	}
</style>
