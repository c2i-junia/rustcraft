<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import { onTopics } from '#lib/live.svelte.ts';
	import { networkApi, type HallRecord, type RecordValue } from '#lib/api/official.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	/** The games of the catalogue, for their names. */
	let { games }: { games: { id: string; name: string }[] } = $props();

	let records = $state<HallRecord[]>([]);
	let loaded = $state(false);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const hall = await networkApi.hall();
			if (ticket !== latest) return;
			records = hall.records;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loaded = true;
		}
	}

	onMount(load);
	onTopics(['network'], load);

	function gameName(id: string): string {
		return games.find((game) => game.id === id)?.name ?? id;
	}

	/** "1:02.345", "120 points", "14 wins". */
	function valueText(value: RecordValue): string {
		switch (value.kind) {
			case 'time': {
				const minutes = Math.floor(value.value / 60_000);
				const rest = ((value.value % 60_000) / 1000).toFixed(3).padStart(6, '0');
				return `${minutes}:${rest}`;
			}
			case 'score':
				return `${value.value} point${value.value === 1 ? '' : 's'}`;
			case 'wins':
				return `${value.value} win${value.value === 1 ? '' : 's'}`;
		}
	}

	async function remove(record: HallRecord) {
		const kind = record.value.kind;
		if (kind === 'wins') return;
		const ok = await ask({
			title: `Remove ${record.holder.name}'s record of ${gameName(record.game)}?`,
			description:
				kind === 'time'
					? `Their best time in this game (${valueText(record.value)}) and their ghosts of its courses are thrown away; the next best time takes the statue. A later round of theirs counts again.`
					: `Their best score in this game (${valueText(record.value)}) is thrown away; the next best takes the statue. A later round of theirs counts again.`,
			confirmLabel: 'Remove record',
			destructive: true,
			run: () => networkApi.removeRecord(record.game, record.holder.account, kind)
		});
		if (ok) {
			toast.success('Record removed.', { description: 'The servers show the next one at their next read of the Hall.' });
			await load();
		}
	}

	useCommands('network:hall', () =>
		records
			.filter((record) => record.value.kind !== 'wins')
			.map((record) => ({
				id: `network:hall:remove:${record.game}`,
				label: `Remove the record of ${gameName(record.game)}`,
				group: 'Official server',
				hint: `${record.holder.name} · ${valueText(record.value)}`,
				keywords: ['hall', 'record', 'cheat', 'ghost'],
				run: () => remove(record)
			}))
	);
</script>

<section class="card flush" aria-labelledby="hall-title">
	<header>
		<h2 id="hall-title">Hall of Records</h2>
		<span class="faint">A suspect record is removed with its ghosts; the next best takes its place.</span>
	</header>
	{#if error}
		<p class="empty form-error" role="alert">{error}</p>
	{:else if loaded && records.length === 0}
		<p class="empty">No record yet.</p>
	{:else}
		<div class="table-wrap">
			<table aria-label="Records">
				<thead>
					<tr>
						<th scope="col">Game</th>
						<th scope="col">Holder</th>
						<th scope="col" class="num">Record</th>
						<th scope="col"><span class="visually-hidden">Actions</span></th>
					</tr>
				</thead>
				<tbody>
					{#each records as record (record.game)}
						<tr>
							<td>{gameName(record.game)} <span class="faint mono-small">{record.game}</span></td>
							<td>
								<a href={resolve('/players/[id]', { id: record.holder.account })}>{record.holder.name}</a>
							</td>
							<td class="num">{valueText(record.value)}</td>
							<td class="actions">
								{#if record.value.kind === 'wins'}
									<span class="faint">wins: suspend to remove</span>
								{:else}
									<ActionButton variant="destructive" onclick={() => remove(record)}>Remove</ActionButton>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</section>
