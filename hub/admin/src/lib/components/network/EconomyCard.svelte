<script lang="ts">
	import { onMount } from 'svelte';
	import { messageOf } from '#lib/api/index.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { networkApi, type Economy } from '#lib/api/official.ts';
	import { Bars, Panel, Stat, Table, type Bar } from '#lib/ui/index.ts';

	let economy = $state<Economy | null>(null);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const next = await networkApi.economy();
			if (ticket !== latest) return;
			economy = next;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
	}

	onMount(load);
	onTopics(['network'], load);

	const number = new Intl.NumberFormat();
	const week = $derived((economy?.days ?? []).slice(-7));
	const today = $derived(week.at(-1)?.coins ?? 0);
	const weekday = new Intl.DateTimeFormat('en', { weekday: 'short', timeZone: 'UTC' });
	const bars = $derived<Bar[]>(
		week.map((day) => ({ label: weekday.format(new Date(`${day.day}T00:00:00Z`)), value: day.coins }))
	);
	const busiest = $derived(
		bars.reduce<Bar | null>((top, bar) => (top === null || bar.value > top.value ? bar : top), null)
	);
</script>

{#if error}
	<p class="form-error" role="alert">{error}</p>
{:else if economy}
	<div class="economy">
		<section class="tiles" aria-label="Coins">
			<Stat label="Earned today" value={number.format(today)} note="coins, from the rounds of the day (UTC)" />
			<Stat label="In circulation" value={number.format(economy.circulation)} note="coins held by players" />
			<Stat label="Holders" value={number.format(economy.holders)} note="players with at least 1 coin" />
			<Stat
				label="Spent at the Workshop"
				value={number.format(economy.spent)}
				note="on {number.format(economy.bought)} cosmetics, ever"
			/>
		</section>
		<div class="columns">
			<Panel title="Coins earned, 7 days" class="grow">
				{#snippet footer()}
					A round gives each game's coins (Games tab): taking part, winning, finishing, best time, score.
					Coins are the shards of the game.
				{/snippet}
				<Bars
					{bars}
					color="var(--mode-official)"
					format={(value) => number.format(value)}
					label={busiest && busiest.value > 0
						? `Coins earned per day over 7 days, most on ${busiest.label} with ${busiest.value}`
						: 'No coin earned over 7 days'}
				/>
			</Panel>
			<Panel title="Most bought at the Workshop" flush class="grow">
				{#if economy.top.length > 0}
					<Table label="Cosmetics bought the most" minWidth={380}>
						<thead>
							<tr>
								<th scope="col">Cosmetic</th>
								<th scope="col">Kind</th>
								<th scope="col" class="num">Bought</th>
								<th scope="col" class="num">Coins</th>
							</tr>
						</thead>
						<tbody>
							{#each economy.top as sale (sale.cosmetic)}
								<tr>
									<th scope="row" class="mono-small">{sale.cosmetic}</th>
									<td>{sale.kind ?? '—'}</td>
									<td class="num">{number.format(sale.bought)}</td>
									<td class="num">{number.format(sale.coins)}</td>
								</tr>
							{/each}
						</tbody>
					</Table>
				{:else}
					<p class="empty">No cosmetic bought yet.</p>
				{/if}
			</Panel>
		</div>
	</div>
{:else}
	<p class="empty" aria-live="polite">Loading…</p>
{/if}

<style>
	.economy {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
		gap: 12px;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.columns :global(.grow) {
		flex: 1 1 360px;
		min-width: 0;
	}
</style>
