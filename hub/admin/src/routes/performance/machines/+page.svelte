<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import PerfNav from '#lib/components/PerfNav.svelte';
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

<div class="page">
	<div class="page-head">
		<div class="title">
			<h1>Performance</h1>
			<span class="sub"
				>Each GPU and system, in game. Left behind: over 20 % of the time under 30 FPS, or a
				typical frame slower than 45 FPS.</span
			>
		</div>
		<Button onclick={load}>Refresh</Button>
	</div>

	<PerfNav />

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !machines}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else if machines.length === 0}
		<p class="card empty">No machine played in this period.</p>
	{:else}
		<section class="card flush">
			<header>
				<h2>Machines</h2>
				<span class="muted"
					>{machines.length}{behind > 0 ? ` · ${behind} left behind` : ''}</span
				>
			</header>
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Machines">
					<thead>
						<tr>
							<th scope="col">GPU</th>
							<th scope="col" class="hide-sm">System</th>
							<th scope="col" class="num">Players</th>
							<th scope="col" class="num hide-sm">Hours</th>
							<th scope="col" class="num">FPS</th>
							<th scope="col" class="num hide-sm">p95 ms</th>
							<th scope="col" class="num">&lt; 30 FPS</th>
							<th scope="col" class="num hide-sm">Hitches/min</th>
						</tr>
					</thead>
					<tbody>
						{#each machines as machine (machine.gpu + machine.os + machine.backend)}
							<tr class:behind={machine.behind}>
								<td>
									<a
										class="gpu"
										href={resolve('/performance/sessions') +
											`?gpu=${encodeURIComponent(machine.gpu)}&days=${days}`}>{machine.gpu}</a
									>
									{#if machine.behind}<Badge tone="danger">behind</Badge>{/if}
									<span class="faint details"
										>{machine.backend} · {machine.drivers.join(', ')} · {machine.cpus.join(', ')} ·
										{machine.cores} threads · {bytes(machine.ram_mib * 1024 * 1024)}</span
									>
								</td>
								<td class="hide-sm">{machine.os}</td>
								<td class="num">{machine.players}</td>
								<td class="num hide-sm">{hours(machine.hours)}</td>
								<td class="num">{fps(machine.frame_p50)}</td>
								<td class="num hide-sm">{ms(machine.frame_p95)}</td>
								<td class="num">{percent(machine.under30_share)}</td>
								<td class="num hide-sm">{machine.hitches_per_min.toFixed(2)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{/if}
</div>

<style>
	.gpu {
		font-weight: 600;
	}
	.details {
		display: block;
		font-size: 0.75rem;
		overflow-wrap: anywhere;
	}
	tr.behind td:first-child {
		box-shadow: inset 3px 0 0 var(--danger);
	}
</style>
