<script lang="ts">
	import { ms, shortName, type WorkItem } from '#lib/telemetry.ts';
	import { Panel, Table } from '#lib/ui/index.ts';

	/** A card listing work by its time: a server's systems, its slow ticks' work, its mods. */
	let {
		title,
		note,
		items,
		ticks = false
	}: { title: string; note?: string; items: WorkItem[]; ticks?: boolean } = $props();
</script>

<Panel {title} {note} flush>
	{#if items.length === 0}
		<p class="empty">Nothing timed.</p>
	{:else}
		<Table label={title} minWidth={380}>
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
						<td class="name mono-small" title={item.name}>{shortName(item.name)}</td>
						<td class="num">{(ticks ? item.ticks : item.runs) ?? '—'}</td>
						<td class="num">{Math.round(item.total_ms)}</td>
						<td class="num">{ms(item.max_ms)}</td>
					</tr>
				{/each}
			</tbody>
		</Table>
	{/if}
</Panel>

<style>
	td.name {
		max-width: 30ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
