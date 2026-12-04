<!-- A curve of a series of numbers, as a line with its area under it (`area={false}`: the line
     only). It stretches to the width it is given. One image for screen readers, named by
     `label`, which should say what the curve shows and how it goes. -->
<script lang="ts">
	let {
		values,
		label,
		height = 46,
		area = true,
		min = 0,
		max,
		color = 'var(--chart-line)',
		fill = 'var(--chart-fill)'
	}: {
		values: number[];
		/** `Players online over the last 24 hours, rising in the evening`. */
		label: string;
		height?: number;
		area?: boolean;
		/** The bottom of the scale; 0 unless set. */
		min?: number;
		/** The top of the scale; the highest value unless set. */
		max?: number;
		color?: string;
		fill?: string;
	} = $props();

	const WIDTH = 400;
	/** Room for the line's width at the top and the bottom. */
	const PAD = 2;

	const points = $derived.by(() => {
		if (values.length === 0) return [];
		const top = max ?? Math.max(...values);
		const span = top - min || 1;
		const step = values.length > 1 ? WIDTH / (values.length - 1) : 0;
		return values.map((value, index) => {
			const x = values.length > 1 ? index * step : WIDTH / 2;
			const y = PAD + (1 - (Math.min(Math.max(value, min), top) - min) / span) * (height - 2 * PAD);
			return `${x.toFixed(1)},${y.toFixed(1)}`;
		});
	});
	const line = $derived(points.join(' '));
	/** The line closed down to the bottom, for the area under it. */
	const polygon = $derived(
		points.length
			? `${points[0].split(',')[0]},${height} ${line} ${points.at(-1)!.split(',')[0]},${height}`
			: ''
	);
</script>

<svg
	role="img"
	aria-label={label}
	viewBox="0 0 {WIDTH} {height}"
	preserveAspectRatio="none"
	style:height="{height}px"
>
	{#if points.length}
		{#if area}<polygon points={polygon} style:fill></polygon>{/if}
		<polyline points={line} fill="none" stroke={color} stroke-width="2" vector-effect="non-scaling-stroke"></polyline>
	{/if}
</svg>

<style>
	svg {
		display: block;
		width: 100%;
	}
</style>
