<!-- A tile of one number: its label, the value in big pixels with its unit, a note under it and,
     optionally, a gauge. `tile={false}` drops the box, to put several in one panel. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import Gauge from './Gauge.svelte';

	let {
		label,
		value,
		unit,
		note,
		gauge,
		gaugeColor,
		gaugeLabel,
		size = 'md',
		tile = true,
		noteSnippet
	}: {
		label: string;
		value: string | number;
		unit?: string;
		note?: string;
		/** How full, 0 to 1: draws a gauge under the value. */
		gauge?: number;
		gaugeColor?: string;
		/** The gauge's name for screen readers, when the value does not say it. */
		gaugeLabel?: string;
		/** `sm` 22px (a figure in a row), `md` 28px (a tile), `lg` 52px (the Map's big number). */
		size?: 'sm' | 'md' | 'lg';
		tile?: boolean;
		/** A note with links or emphasis, instead of `note`. */
		noteSnippet?: Snippet;
	} = $props();
</script>

<div class="stat-tile" class:tile data-size={size}>
	<div class="label">{label}</div>
	<div class="line">
		<span class="value">{value}</span>
		{#if unit}<span class="unit">{unit}</span>{/if}
	</div>
	{#if gauge !== undefined}<Gauge value={gauge} color={gaugeColor} label={gaugeLabel} />{/if}
	{#if noteSnippet}<div class="note">{@render noteSnippet()}</div>
	{:else if note}<div class="note">{note}</div>{/if}
</div>

<style>
	.stat-tile {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
	}
	.tile {
		gap: 8px;
		padding: 16px;
		border: 2px solid var(--line);
		background: var(--surface);
	}
	.label {
		font-size: 0.75rem;
		color: var(--muted);
	}
	.line {
		display: flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 8px;
	}
	.value {
		font-family: var(--display);
		font-size: 1.75rem;
		font-weight: 700;
		line-height: 1;
		font-variant-numeric: tabular-nums;
	}
	[data-size='sm'] .value {
		font-size: 1.375rem;
		line-height: 1.1;
	}
	[data-size='lg'] .value {
		font-size: 3.25rem;
	}
	.unit {
		color: var(--muted);
	}
	[data-size='lg'] .unit {
		font-size: 1rem;
		color: var(--fg-2);
	}
	.note {
		font-size: 0.75rem;
		color: var(--muted);
	}
</style>
