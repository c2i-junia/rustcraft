<script lang="ts">
	import { ms, shortName, type WorkItem } from '#lib/telemetry.ts';

	/** A card listing work by its time: a server's systems, its slow ticks' work, its mods. */
	let {
		title,
		note,
		items,
		ticks = false
	}: { title: string; note?: string; items: WorkItem[]; ticks?: boolean } = $props();
</script>

<section class="card flush">
	<header>
		<h2>{title}</h2>
		{#if note}<span class="muted">{note}</span>{/if}
	</header>
	{#if items.length === 0}
		<p class="empty">Nothing timed.</p>
	{:else}
		<div class="table-wrap">
			<table aria-label={title}>
				<thead>
					<tr>
						<th scope="col">Name</th>
						<th scope="col" class="num">{ticks ? 'Ticks' : 'Runs'}</th>
						<th scope="col" class="num">Total ms</th>
						<th scope="col" class="num">Longest</th>
					</tr>
				</thead>
				<tbody>
					{#each items as item (item.name)}
						<tr>
							<td class="name" title={item.name}>{shortName(item.name)}</td>
							<td class="num">{(ticks ? item.ticks : item.runs) ?? '—'}</td>
							<td class="num">{Math.round(item.total_ms)}</td>
							<td class="num">{ms(item.max_ms)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</section>

<style>
	td.name {
		max-width: 30ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
