<script lang="ts">
	import { onMount } from 'svelte';
	import { messageOf } from '#lib/api/index.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { networkApi, shortDay, type Economy } from '#lib/api/official.ts';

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
	const most = $derived(Math.max(1, ...(economy?.days ?? []).map((day) => day.coins)));
	const fortnight = $derived((economy?.days ?? []).reduce((sum, day) => sum + day.coins, 0));
</script>

<section class="card" aria-labelledby="economy-title">
	<header class="row">
		<h2 id="economy-title">Economy</h2>
		<span class="faint">Coins (shards in the game): earned in rounds, held, spent in the Workshop.</span>
	</header>
	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{:else if economy}
		<dl class="facts">
			<dt>In circulation</dt>
			<dd>{number.format(economy.circulation)} coins, held by {number.format(economy.holders)} players</dd>
			<dt>Earned, 14 days</dt>
			<dd>{number.format(fortnight)} coins from rounds</dd>
			<dt>Workshop</dt>
			<dd>{number.format(economy.bought)} cosmetics bought for {number.format(economy.spent)} coins</dd>
		</dl>

		<ol class="bars" aria-label="Coins earned per day">
			{#each economy.days as day (day.day)}
				<li title={`${shortDay(day.day)}: ${number.format(day.coins)} coins`}>
					<span class="bar" style:height={`${Math.round((day.coins / most) * 100)}%`}></span>
					<span class="visually-hidden">{shortDay(day.day)}: {day.coins} coins</span>
				</li>
			{/each}
		</ol>
		<div class="axis faint" aria-hidden="true">
			<span>{shortDay(economy.days[0]?.day ?? '')}</span>
			<span>today</span>
		</div>

		{#if economy.top.length > 0}
			<div class="table-wrap">
				<table aria-label="Cosmetics bought the most">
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
								<td class="mono-small">{sale.cosmetic}</td>
								<td>{sale.kind ?? '—'}</td>
								<td class="num">{number.format(sale.bought)}</td>
								<td class="num">{number.format(sale.coins)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{:else}
			<p class="empty">No cosmetic bought yet.</p>
		{/if}
	{:else}
		<p class="empty" aria-live="polite">Loading…</p>
	{/if}
</section>

<style>
	.row h2 {
		margin: 0;
	}
	.bars {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(14, 1fr);
		gap: 4px;
		align-items: end;
		height: 96px;
		border-bottom: 1px solid var(--line);
	}
	.bars li {
		height: 100%;
		display: flex;
		align-items: flex-end;
	}
	.bar {
		display: block;
		width: 100%;
		min-height: 1px;
		background: var(--info);
		border-radius: 0;
	}
	.axis {
		display: flex;
		justify-content: space-between;
		font-size: 0.75rem;
	}
</style>
