<script lang="ts">
	// A series over time, as an area (a size) or as bars (a count each day or hour), drawn at the
	// width of its box, with a crosshair and the value under the pointer.
	import { num, short } from './codebase.ts';

	interface Point {
		/** The label of the x axis and of the tooltip. */
		label: string;
		value: number;
		/** More lines in the tooltip. */
		detail?: string;
	}

	let {
		points,
		kind = 'bars',
		height = 180,
		unit = '',
		ticks = 4
	}: {
		points: Point[];
		kind?: 'area' | 'bars';
		height?: number;
		unit?: string;
		ticks?: number;
	} = $props();

	let width = $state(0);
	let hover = $state<number | null>(null);

	const pad = { top: 10, right: 8, bottom: 22, left: 44 };
	const plotW = $derived(Math.max(0, width - pad.left - pad.right));
	const plotH = $derived(height - pad.top - pad.bottom);

	const niceMax = $derived.by(() => {
		const max = Math.max(1, ...points.map((p) => p.value));
		const step = 10 ** Math.floor(Math.log10(max));
		for (const m of [1, 2, 2.5, 5, 10]) if (m * step >= max) return m * step;
		return 10 * step;
	});
	const y = (v: number) => pad.top + plotH - (v / niceMax) * plotH;
	const slot = $derived(points.length ? plotW / points.length : 0);
	const x = (i: number) => pad.left + slot * (i + 0.5);

	const grid = $derived(Array.from({ length: ticks + 1 }, (_, i) => (niceMax * i) / ticks));
	// About six labels on the x axis, whatever the count of points
	const labelEvery = $derived(Math.max(1, Math.ceil(points.length / Math.max(2, plotW / 110))));

	const path = $derived.by(() => {
		if (kind !== 'area' || points.length === 0) return { line: '', fill: '' };
		const pts = points.map((p, i) => `${x(i).toFixed(1)},${y(p.value).toFixed(1)}`);
		const line = `M${pts.join('L')}`;
		const fill = `${line}L${x(points.length - 1).toFixed(1)},${pad.top + plotH}L${x(0).toFixed(1)},${pad.top + plotH}Z`;
		return { line, fill };
	});

	function move(event: PointerEvent) {
		const box = (event.currentTarget as SVGElement).getBoundingClientRect();
		const i = Math.floor((event.clientX - box.left - pad.left) / slot);
		hover = i >= 0 && i < points.length ? i : null;
	}

	const tip = $derived(hover === null ? null : points[hover]);
	const tipLeft = $derived(hover === null ? 0 : Math.min(Math.max(x(hover), 70), width - 70));
</script>

<div class="chart" bind:clientWidth={width} style:height="{height}px">
	{#if width > 0}
		<svg
			{width}
			{height}
			role="img"
			aria-label="Chart"
			onpointermove={move}
			onpointerleave={() => (hover = null)}
		>
			{#each grid as g (g)}
				<line class="grid" x1={pad.left} x2={pad.left + plotW} y1={y(g)} y2={y(g)} />
				<text class="axis" x={pad.left - 6} y={y(g) + 4} text-anchor="end">{short(g)}</text>
			{/each}
			{#each points as p, i (i)}
				{#if i % labelEvery === 0}
					<text class="axis" x={x(i)} y={height - 6} text-anchor="middle">{p.label}</text>
				{/if}
			{/each}
			{#if kind === 'area'}
				<path class="fill" d={path.fill} />
				<path class="line" d={path.line} />
			{:else}
				{#each points as p, i (i)}
					{@const w = Math.max(1, Math.min(slot - 2, 24))}
					{@const h = Math.max(0, pad.top + plotH - y(p.value))}
					{#if h > 0}
						<rect
							class="bar"
							class:dim={hover !== null && hover !== i}
							x={x(i) - w / 2}
							y={y(p.value)}
							width={w}
							height={h}
							rx={Math.min(2, w / 2)}
						/>
					{/if}
				{/each}
			{/if}
			{#if hover !== null}
				<line class="cross" x1={x(hover)} x2={x(hover)} y1={pad.top} y2={pad.top + plotH} />
				{#if kind === 'area'}
					<circle class="dot" cx={x(hover)} cy={y(points[hover].value)} r="4" />
				{/if}
			{/if}
		</svg>
		{#if tip}
			<div class="tip" style:left="{tipLeft}px">
				<strong>{num(tip.value)}{unit}</strong>
				<span>{tip.label}</span>
				{#if tip.detail}<span>{tip.detail}</span>{/if}
			</div>
		{/if}
	{/if}
</div>

<style>
	.chart {
		position: relative;
		width: 100%;
	}
	svg {
		display: block;
		touch-action: pan-y;
	}
	.grid {
		stroke: var(--line);
		stroke-width: 1;
	}
	.axis {
		fill: var(--muted);
		font-size: 11px;
		font-family: var(--mono);
	}
	.fill {
		fill: var(--rust);
		opacity: 0.18;
	}
	.line {
		fill: none;
		stroke: var(--rust);
		stroke-width: 2;
		stroke-linejoin: round;
	}
	.bar {
		fill: var(--rust);
	}
	.bar.dim {
		opacity: 0.45;
	}
	.cross {
		stroke: var(--muted);
		stroke-width: 1;
		stroke-dasharray: 3 3;
	}
	.dot {
		fill: var(--rust);
		stroke: var(--surface);
		stroke-width: 2;
	}
	.tip {
		position: absolute;
		top: 0;
		transform: translateX(-50%);
		background: var(--bg);
		border: 1px solid var(--line);
		padding: 4px 8px;
		font-size: 0.8rem;
		line-height: 1.35;
		pointer-events: none;
		display: flex;
		flex-direction: column;
		white-space: nowrap;
	}
	.tip span {
		color: var(--muted);
	}
</style>
