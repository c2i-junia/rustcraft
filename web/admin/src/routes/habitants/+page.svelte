<!-- Habitants: the players of the official network that are no players (docs/reference/architecture/habitants.md). The
     switch and the population factor (admins), who runs where now, as the servers report it
     every 30 seconds, and the names the accounts hold. A moderator reads it. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import { habitantsApi, type HabitantsPage, type RunningHabitant } from '#lib/api/habitants.ts';
	import { duration } from '#lib/api/machine.ts';
	import { ask } from '#lib/confirm.ts';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import { Button, PageHeader, Panel, Pill, Stat, Table } from '#lib/ui/index.ts';

	/** How often the page reads again: a report of a server that stopped expires without a word. */
	const EVERY_MS = 30_000;

	let data = $state<HabitantsPage | null>(null);
	let error = $state<string | null>(null);
	let now = $state(Date.now() / 1000);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const page = await habitantsApi.habitants();
			if (ticket !== latest) return;
			data = page;
			now = Date.now() / 1000;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
	}

	onMount(() => {
		load();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') load();
		}, EVERY_MS);
		return () => clearInterval(timer);
	});
	onTopics(['habitants'], load);

	async function setEnabled(enabled: boolean) {
		if (!data) return;
		const next = { enabled, population_factor: data.population_factor };
		const ok = await ask({
			title: enabled ? 'Let the habitants back?' : 'Send every habitant away?',
			description: enabled
				? 'The servers bring their habitants back within 30 seconds, one at a time.'
				: 'Within 30 seconds every server lets its habitants leave, as players who log off, and brings none until you turn them on again.',
			confirmLabel: enabled ? 'Turn on' : 'Turn off',
			destructive: !enabled,
			run: () => habitantsApi.setSettings(next)
		});
		if (ok) {
			toast.success(enabled ? 'The habitants are on.' : 'The habitants are off.');
			await load();
		}
	}

	let factor = $state('1');
	let editing = $state(false);
	function edit() {
		if (!data) return;
		factor = String(data.population_factor);
		editing = true;
	}
	async function saveFactor(event: SubmitEvent) {
		event.preventDefault();
		if (!data) return;
		const population_factor = Number(factor);
		const ok = await ask({
			title: `Run ${population_factor}× the habitants?`,
			description:
				'Each server multiplies by it the habitants it would run for its players. They come or go one at a time, within 30 seconds.',
			confirmLabel: 'Save',
			run: () => habitantsApi.setSettings({ enabled: data!.enabled, population_factor })
		});
		if (ok) {
			editing = false;
			toast.success('The population factor is saved.');
			await load();
		}
	}

	useCommands('habitants', () =>
		data && isAdmin()
			? [
					{
						id: 'habitants:switch',
						label: data.enabled ? 'Turn the habitants off' : 'Turn the habitants on',
						group: 'Habitants',
						keywords: ['bots', 'ai', 'switch'],
						run: () => setEnabled(!data!.enabled)
					}
				]
			: []
	);

	function place(item: RunningHabitant): string {
		if (item.kind === 'lobby') return 'Lobby';
		if (item.kind === 'game') return item.game ?? 'Game';
		return 'Stopped';
	}

	const byPlace = $derived.by(() => {
		const counts = new Map<string, number>();
		for (const item of data?.running ?? []) counts.set(place(item), (counts.get(place(item)) ?? 0) + 1);
		return [...counts.entries()];
	});
</script>

<svelte:head>
	<title>Habitants · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Habitants"
		mode="official"
		subtitle="AI players of the official network. They count apart from the players everywhere in the admin."
	>
		{#snippet actions()}
			{#if data && isAdmin()}
				{#if data.enabled}
					<Button variant="danger" onclick={() => setEnabled(false)}>Turn off</Button>
				{:else}
					<Button variant="primary" onclick={() => setEnabled(true)}>Turn on</Button>
				{/if}
			{/if}
		{/snippet}
	</PageHeader>

	{#if error}
		<p class="error" role="alert">{error}</p>
	{/if}

	{#if data}
		{#if !data.enabled}
			<div class="off" role="status">
				<Pill tone="warn">Off</Pill>
				<span>No server runs any habitant. The players see only one another.</span>
			</div>
		{/if}

		<section class="tiles" aria-label="The habitants now">
			<Stat
				label="Running now"
				value={data.running.length}
				unit="of {data.population}"
				note={byPlace.length > 0 ? byPlace.map(([where, n]) => `${where} ${n}`).join(' · ') : 'No server reported any.'}
			/>
			<Stat label="Population factor" value={`${data.population_factor}×`} note="Of what each server would run for its players." />
			<Stat
				label="Friend requests"
				value={data.friend_requests}
				note="Asked of habitants. They wait forever, as to a player who never answers."
			/>
		</section>

		<div class="columns">
			<div class="main">
				<Panel title="Running now" count={data.running.length}>
					{#snippet footer()}
						As the servers report them, every 30 seconds and at each change; a server silent for 90 seconds
						counts none.
					{/snippet}
					{#if data.running.length === 0}
						<p class="muted">No habitant runs right now.</p>
					{:else}
						<Table label="Habitants running now" minWidth={560}>
							<thead>
								<tr>
									<th scope="col">Habitant</th>
									<th scope="col">Archetype</th>
									<th scope="col">Where</th>
									<th scope="col">For</th>
									<th scope="col" class="num">Friend requests</th>
								</tr>
							</thead>
							<tbody>
								{#each data.running as item (`${item.realm}:${item.persona}`)}
									<tr>
										<th scope="row">
											{item.name}
											<div class="sub">level {item.level} · #{item.persona}</div>
										</th>
										<td>{item.archetype}</td>
										<td><span class="mono-small" title={item.realm}>{place(item)}</span></td>
										<td>{duration(Math.max(0, Math.round(now - item.since)))}</td>
										<td class="num">{item.friend_requests}</td>
									</tr>
								{/each}
							</tbody>
						</Table>
					{/if}
				</Panel>
			</div>

			<div class="side">
				<Panel title="Population">
					{#if editing}
						<form class="factor-form" onsubmit={saveFactor}>
							<label>
								<span>Factor</span>
								<input
									type="number"
									step="0.1"
									min={data.population_factor_bounds[0]}
									max={data.population_factor_bounds[1]}
									bind:value={factor}
									required
								/>
							</label>
							<div class="form-actions">
								<Button variant="primary" type="submit">Save</Button>
								<Button onclick={() => (editing = false)}>Cancel</Button>
							</div>
						</form>
					{:else}
						<p class="small">
							Each server runs habitants for its players: six when nobody is there, fewer as players come,
							none past 25. The factor multiplies it, from {data.population_factor_bounds[0]} to
							{data.population_factor_bounds[1]}.
						</p>
						{#if isAdmin()}
							<Button onclick={edit}>Change the factor</Button>
						{/if}
					{/if}
				</Panel>

				<Panel title="Names held by accounts" count={data.held_by_accounts.length}>
					{#if data.held_by_accounts.length === 0}
						<p class="muted">No account has the name of a habitant.</p>
					{:else}
						<p class="small">
							Accounts made before the names were kept have these: no server runs them, and a friend request goes to
							the account.
						</p>
						<p class="mono-small">{data.held_by_accounts.join(', ')}</p>
					{/if}
				</Panel>

				<Panel title="What the hub keeps">
					<p class="small">
						Who runs where, in memory only: a restart of the hub forgets it until the next reports. The habitants'
						chat stays on their servers, the hub never sees it. {plural(data.population, 'persona')} in all, the same
						on every server.
					</p>
				</Panel>
			</div>
		</div>
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.error {
		color: var(--danger);
	}
	.off {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 10px 14px;
		background: var(--warn-bg);
		color: var(--fg);
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		gap: 12px;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.main {
		flex: 3 1 560px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.side {
		flex: 2 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.sub {
		font-weight: 400;
		font-size: 12px;
		color: var(--muted);
	}
	.small {
		font-size: 13px;
		color: var(--fg-2);
		margin: 0 0 10px;
	}
	.factor-form {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.factor-form label {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.factor-form label span {
		color: var(--fg-2);
	}
	.factor-form input {
		width: 7em;
		height: 32px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		font-family: var(--mono);
	}
	.form-actions {
		display: flex;
		gap: 8px;
		align-items: center;
	}
</style>
