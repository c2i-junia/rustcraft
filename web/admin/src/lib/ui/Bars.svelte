<!-- Bars of a few days (7 usually): each with its value above and its day under. The whole is
     one image for screen readers, named by `label`, which should say what the bars show. -->
<script lang="ts" module>
	export interface Bar {
		/** Under the bar: `Mon`, `12/03`. */
		label: string;
		value: number;
	}
</script>

<script lang="ts">
	let {
		bars,
		label,
		color = 'var(--mode-invites)',
		height = 130,
		format = (value: number) => String(value)
	}: {
		bars: Bar[];
		/** `Coins earned per day over 7 days, most on Saturday with 610`. */
		label: string;
		color?: string;
		/** The height of the drawing, in px, labels included. */
		height?: number;
		/** The value written above a bar. */
		format?: (value: number) => string;
	} = $props();

	const top = $derived(Math.max(1, ...bars.map((bar) => bar.value)));
	/** The room the two lines of text take. */
	const TEXT = 36;
</script>

<div class="bars" role="img" aria-label={label} style:height="{height}px">
	{#each bars as bar, index (index)}
		<div class="col">
			<div class="value">{format(bar.value)}</div>
			<div
				class="bar"
				style:height="{Math.max((bar.value / top) * (height - TEXT), bar.value > 0 ? 2 : 0)}px"
				style:background={color}
			></div>
			<div class="day">{bar.label}</div>
		</div>
	{/each}
</div>

<style>
	.bars {
		display: flex;
		align-items: flex-end;
		gap: 10px;
	}
	.col {
		flex: 1;
		min-width: 0;
		height: 100%;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: flex-end;
		gap: 4px;
	}
	.bar {
		width: 100%;
	}
	.value {
		font-family: var(--mono);
		font-size: 0.6875rem;
		color: var(--fg-2);
	}
	.day {
		font-size: 0.6875rem;
		color: var(--muted);
		white-space: nowrap;
	}
</style>
