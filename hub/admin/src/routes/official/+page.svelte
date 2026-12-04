<script lang="ts">
	import { PageHeader } from '#lib/ui/index.ts';
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import Badge from '#lib/components/Badge.svelte';
	import RealmStateBadge from '#lib/components/RealmStateBadge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import {
		networkApi,
		type ConfigPage,
		type InstanceItem,
		type NetworkOverview
	} from '#lib/api/official.ts';
	import { realmContainer } from '#lib/api/machine.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import AnnouncementsCard from '#lib/components/network/AnnouncementsCard.svelte';
	import ConfigCard from '#lib/components/network/ConfigCard.svelte';
	import EconomyCard from '#lib/components/network/EconomyCard.svelte';
	import GamesTable from '#lib/components/network/GamesTable.svelte';
	import HallCard from '#lib/components/network/HallCard.svelte';
	import LobbyCard from '#lib/components/network/LobbyCard.svelte';
	import SeasonCard from '#lib/components/network/SeasonCard.svelte';

	let overview = $state<NetworkOverview | null>(null);
	let config = $state<ConfigPage | null>(null);
	let instances = $state<InstanceItem[]>([]);
	let running = $state(0);
	let maxRunning = $state(0);
	let openReports = $state(0);
	let allInstances = $state(false);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const [nextOverview, nextConfig, network, reported] = await Promise.all([
				networkApi.overview(),
				networkApi.config(),
				networkApi.instances(allInstances),
				api.reports()
			]);
			if (ticket !== latest) return;
			overview = nextOverview;
			config = nextConfig;
			instances = network.instances;
			running = network.running;
			maxRunning = network.max_running;
			openReports = reported.reports.length;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	onMount(load);
	onTopics(['network', 'config', 'realms', 'reports'], load);

	const live = new Set(['starting', 'running', 'stopping']);

	function instanceName(instance: InstanceItem): string {
		return instance.kind === 'lobby' ? 'Lobby' : `Game “${instance.game}”`;
	}

	async function stop(instance: InstanceItem) {
		const name = instanceName(instance);
		const ok = await ask({
			title: `Stop ${name}?`,
			description: `It shuts down${instance.players > 0 ? `, and its ${plural(instance.players, 'player')} are disconnected` : ''}. Nothing of it is saved. The hub starts another one when players need it.`,
			confirmLabel: 'Stop instance',
			destructive: true,
			run: () => api.stopRealm(instance.id)
		});
		if (ok) {
			toast.success(`${name} is stopping.`, { description: 'It stops in the background.' });
			await load();
		}
	}

	// Stopping asks first, as the button does. Only an admin stops one.
	useCommands('network', () =>
		instances
			.filter((instance) => isAdmin() && live.has(instance.state))
			.map((instance) => ({
				id: `network:stop:${instance.id}`,
				label: `Stop ${instanceName(instance)}`,
				group: 'Official server',
				hint: plural(instance.players, 'player'),
				keywords: ['instance', 'shut down'],
				run: () => stop(instance)
			}))
	);
</script>

<svelte:head>
	<title>Official server · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Official server"
		mode="official"
		subtitle="The public server: one lobby and the mini-games it sends players to."
	>
		{#snippet actions()}<Button onclick={load}>Refresh</Button>{/snippet}
	</PageHeader>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if overview && config}
		{#if isAdmin()}
			<div class="grid two">
				<LobbyCard {overview} reload={load} />
				<SeasonCard {overview} {config} reload={load} />
			</div>
			<AnnouncementsCard />
			<GamesTable {overview} {config} reload={load} />
			<ConfigCard {config} reload={load} />
			<div class="grid two">
				<HallCard games={overview.games} />
				<EconomyCard />
			</div>
		{:else}
			<!-- a moderator reads them, without their controls, which the hub refuses it -->
			<div class="readonly" inert>
				<div class="grid two">
					<LobbyCard {overview} reload={load} />
					<SeasonCard {overview} {config} reload={load} />
				</div>
				<GamesTable {overview} {config} reload={load} />
			</div>
		{/if}
	{/if}

	<section class="card flush">
		<header>
			<h2>Slots</h2>
			<label class="toggle">
				<input type="checkbox" bind:checked={allInstances} onchange={load} />
				Stopped ones too
			</label>
		</header>
		{#if !loading && instances.length === 0}
			<p class="empty">No lobby or game holds a slot.</p>
		{:else}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Instances">
					<thead>
						<tr>
							<th scope="col">Instance</th>
							<th scope="col">State</th>
							<th scope="col" class="hide-sm">Phase</th>
							<th scope="col" class="num hide-sm">Slot / port</th>
							<th scope="col" class="num">Players</th>
							<th scope="col" class="hide-sm">Since</th>
							<th scope="col"><span class="visually-hidden">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each instances as instance (instance.id)}
							<tr>
								<td>{instanceName(instance)}</td>
								<td>
									<RealmStateBadge state={instance.state} />
									{#if instance.failed_reason}
										<span class="reason" title={instance.failed_reason}>{instance.failed_reason}</span>
									{/if}
								</td>
								<td class="hide-sm">
									{#if instance.phase}<Badge tone="info">{instance.phase}</Badge>{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="num hide-sm">
									{#if instance.slot !== null}{instance.slot}{#if instance.port !== null}<span class="faint"> / {instance.port}</span>{/if}{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="num">{instance.players}</td>
								<td class="hide-sm nowrap"><Time at={instance.state_changed_at} /></td>
								<td class="actions">
									{#if isAdmin()}
										<a
											class="logs-link"
											href="{resolve('/machine')}?logs={realmContainer(instance.id)}#logs"
											title="The log of its container">Logs</a
										>
									{/if}
									{#if live.has(instance.state) && isAdmin()}
										<ActionButton variant="destructive" onclick={() => stop(instance)}>Stop</ActionButton>
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		<footer class="table-foot">
			<span aria-live="polite">{loading ? 'Loading…' : `${running} of ${maxRunning} slots of the network in use`}</span>
		</footer>
	</section>

	<section class="card moved">
		<p>
			Reports and mutes are on the <a href={resolve('/moderation')}>Moderation</a> page{#if openReports > 0}:
				<b>{plural(openReports, 'open report')}</b>{/if}.
		</p>
	</section>
</div>

<style>
	.logs-link {
		align-self: center;
		padding: 4px 8px;
		font-weight: 500;
		white-space: nowrap;
	}
	.toggle {
		display: inline-flex;
		gap: 0.4em;
		align-items: center;
		font-size: 0.875rem;
		color: var(--muted);
	}
	.moved p {
		margin: 0;
	}
	.readonly {
		display: flex;
		flex-direction: column;
		gap: inherit;
	}
	.readonly :global(button),
	.readonly :global(form) {
		display: none;
	}
</style>
