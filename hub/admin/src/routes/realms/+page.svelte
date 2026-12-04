<script lang="ts">
	import { PageHeader } from '#lib/ui/index.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf, type RealmItem } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import FilterSelect from '#lib/components/FilterSelect.svelte';
	import LogViewer from '#lib/components/LogViewer.svelte';
	import RealmStateBadge from '#lib/components/RealmStateBadge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { onTopics } from '#lib/live.svelte.ts';
	import { bytes, machineApi, realmContainer } from '#lib/api/machine.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { setQuery } from '#lib/url.ts';

	const stateItems = [
		{ value: 'all', label: 'All but archived' },
		{ value: 'running', label: 'Running' },
		{ value: 'starting', label: 'Starting' },
		{ value: 'stopping', label: 'Stopping' },
		{ value: 'stopped', label: 'Stopped' },
		{ value: 'failed', label: 'Failed' },
		{ value: 'archived', label: 'Archived' }
	];

	const filter = $derived(page.url.searchParams.get('state') ?? 'all');

	let realms = $state<RealmItem[]>([]);
	/** The size of each world's volume, by its name, when the machine's probe tells it. */
	let sizes = $state<Map<string, number | null> | null>(null);
	/** The world whose log shows under its row. */
	let logsOf = $state<string | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		const state = filter === 'all' ? undefined : filter;
		loading = true;
		try {
			const [result, volumes] = await Promise.all([
				api.realms(state),
				// the sizes are a plus: the page shows without them
				machineApi.volumes().catch(() => null)
			]);
			if (ticket !== latest) return;
			realms = result.realms;
			sizes = volumes?.overview
				? new Map(volumes.overview.volumes.map((volume) => [volume.name, volume.size]))
				: null;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void filter;
		load();
	});

	const live = new Set(['starting', 'running', 'stopping']);

	onTopics(['realms'], load);

	const startable = new Set(['stopped', 'failed']);

	async function start(realm: RealmItem) {
		try {
			await api.startRealm(realm.id);
			toast.success(`“${realm.name}” is starting.`, {
				description: `As its owner ${realm.owner.username} would start it.`
			});
			await load();
		} catch (failure) {
			toast.error(`“${realm.name}” did not start`, { description: messageOf(failure) });
		}
	}

	async function stop(realm: RealmItem) {
		const ok = await ask({
			title: `Stop “${realm.name}”?`,
			description: `The world of ${realm.owner.username} shuts down${realm.players > 0 ? `, and its ${realm.players} player${realm.players === 1 ? '' : 's'} are disconnected` : ''}. Its owner can start it again.`,
			confirmLabel: 'Stop world',
			destructive: true,
			run: () => api.stopRealm(realm.id)
		});
		if (ok) {
			toast.success(`“${realm.name}” is stopping.`, { description: 'It stops in the background.' });
			await load();
		}
	}

	async function archive(realm: RealmItem) {
		const ok = await ask({
			title: `Archive “${realm.name}”?`,
			description: `The world of ${realm.owner.username} leaves every list at once and its files are moved aside, as when its owner deletes it. It cannot be started again.`,
			confirmLabel: 'Archive world',
			destructive: true,
			run: () => api.archiveRealm(realm.id)
		});
		if (ok) {
			toast.success(`“${realm.name}” is archived.`);
			await load();
		}
	}

	// Stopping and archiving ask first, as the buttons do.
	useCommands('worlds', () =>
		realms.flatMap((realm) => [
			...(startable.has(realm.state)
				? [
						{
							id: `worlds:start:${realm.id}`,
							label: `Start “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => start(realm)
						}
					]
				: []),
			{
				id: `worlds:logs:${realm.id}`,
				label: `Logs of “${realm.name}”`,
				group: 'Realms',
				hint: realm.owner.username,
				keywords: ['logs', 'journal'],
				run: () => (logsOf = realm.id)
			},
			...(live.has(realm.state)
				? [
						{
							id: `worlds:stop:${realm.id}`,
							label: `Stop “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => stop(realm)
						}
					]
				: []),
			...(realm.state !== 'archived'
				? [
						{
							id: `worlds:archive:${realm.id}`,
							label: `Archive “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => archive(realm)
						}
					]
				: [])
		])
	);
</script>

<svelte:head>
	<title>Realms · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader title="Realms" mode="realms" subtitle="The worlds hosts run on the hub, one container each.">
		{#snippet actions()}<Button onclick={load}>Refresh</Button>{/snippet}
	</PageHeader>

	<section class="card flush">
		<div class="filters">
			<FilterSelect
				label="State"
				items={stateItems}
				value={filter}
				onchange={(next) => setQuery({ state: next === 'all' ? null : next })}
			/>
		</div>

		{#if error}
			<p class="empty form-error" role="alert">{error}</p>
		{:else if !loading && realms.length === 0}
			<p class="empty">
				{filter === 'all' ? 'No realm yet.' : `No realm is ${filter}.`}
			</p>
		{:else}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Worlds">
					<thead>
						<tr>
							<th scope="col">Name</th>
							<th scope="col">Owner</th>
							<th scope="col">State</th>
							<th scope="col" class="num hide-sm">Slot / port</th>
							<th scope="col" class="num">Players</th>
							<th scope="col" class="num hide-sm">Disk</th>
							<th scope="col" class="hide-sm">Last played</th>
							<th scope="col"><span class="visually-hidden">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each realms as realm (realm.id)}
							<tr>
								<td>{realm.name}</td>
								<td>
									<a href={resolve('/players/[id]', { id: realm.owner.id })}>{realm.owner.username}</a>
								</td>
								<td>
									<RealmStateBadge state={realm.state} />
									{#if realm.failed_reason}
										<span class="reason" title={realm.failed_reason}>{realm.failed_reason}</span>
									{/if}
								</td>
								<td class="num hide-sm">
									{#if realm.slot !== null}{realm.slot}{#if realm.port !== null}<span class="faint"> / {realm.port}</span>{/if}{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="num">{realm.players}</td>
								<td class="num hide-sm nowrap">
									{#if sizes}{bytes(sizes.get(realmContainer(realm.id)))}{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="hide-sm nowrap"><Time at={realm.last_played_at} /></td>
								<td class="actions">
									{#if startable.has(realm.state)}
										<ActionButton variant="solid" onclick={() => start(realm)}>Start</ActionButton>
									{/if}
									<ActionButton onclick={() => (logsOf = logsOf === realm.id ? null : realm.id)}
										>{logsOf === realm.id ? 'Hide logs' : 'Logs'}</ActionButton
									>
									{#if live.has(realm.state)}
										<ActionButton variant="destructive" onclick={() => stop(realm)}>Stop</ActionButton>
									{/if}
									{#if realm.state !== 'archived'}
										<ActionButton variant="destructive" onclick={() => archive(realm)}>Archive</ActionButton>
									{/if}
								</td>
							</tr>
							{#if logsOf === realm.id}
								<tr class="logs-row">
									<td colspan="8">
										<LogViewer containers={[realmContainer(realm.id)]} compact />
									</td>
								</tr>
							{/if}
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		<footer class="table-foot">
			<span aria-live="polite">{loading ? 'Loading…' : `${realms.length} world${realms.length === 1 ? '' : 's'}`}</span>
		</footer>
	</section>
</div>

<style>
	.logs-row > td {
		padding: 0;
		background: var(--surface-2);
	}
</style>
