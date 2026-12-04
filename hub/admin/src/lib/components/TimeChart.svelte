<script lang="ts" module>
	/** A line of the chart: its values for each x, and how it is drawn. */
	export interface Line {
		label: string;
		values: (number | null)[];
		/** A CSS colour or custom property of the page (`--accent`). */
		color: string;
		/** The right axis instead of the left. */
		right?: boolean;
		dash?: number[];
		width?: number;
		/** Points only, as markers (hitches), not a line. */
		points?: boolean;
		/** How a value shows in the legend. */
		format?: (value: number) => string;
	}

	/** A span of x shaded behind the lines (the states of a session). */
	export interface Band {
		from: number;
		to: number;
		color: string;
	}

	/** A vertical mark at an x (the player's marks, a snapshot). */
	export interface Mark {
		x: number;
		color: string;
	}
</script>

<script lang="ts">
	import uPlot from 'uplot';
	import 'uplot/dist/uPlot.min.css';

	interface Props {
		/** What the x values are: seconds since a session began, or the unix seconds of midnights UTC. */
		x: number[];
		xKind?: 'clock' | 'day';
		lines: Line[];
		height?: number;
		/** The left and right axes' units. */
		left?: string;
		right?: string;
		/** A line drawn across at that left value (the frame of 60 FPS). */
		budget?: number;
		/** A log scale on the left: one slow frame does not flatten the others. */
		logLeft?: boolean;
		bands?: Band[];
		marks?: Mark[];
		label: string;
		/** Called with the x clicked. */
		onpick?: (x: number) => void;
	}

	let {
		x,
		xKind = 'clock',
		lines,
		height = 240,
		left = 'ms',
		right,
		budget,
		logLeft = false,
		bands = [],
		marks = [],
		label,
		onpick
	}: Props = $props();

	let holder = $state<HTMLDivElement>();
	let dark = $state(false);

	function cssColor(value: string): string {
		if (!value.startsWith('--')) return value;
		return getComputedStyle(document.documentElement).getPropertyValue(value).trim() || '#888';
	}

	function clockText(t: number): string {
		const whole = Math.round(t);
		const h = Math.floor(whole / 3600);
		const m = Math.floor((whole % 3600) / 60);
		const s = String(whole % 60).padStart(2, '0');
		return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
	}

	/** Days are midnights UTC, shown as such, one tick a day at least. */
	const dayFormat = new Intl.DateTimeFormat(undefined, {
		month: 'short',
		day: 'numeric',
		timeZone: 'UTC'
	});
	const DAY = 86400;

	$effect(() => {
		const media = window.matchMedia('(prefers-color-scheme: dark)');
		dark = media.matches;
		const changed = () => (dark = media.matches);
		media.addEventListener('change', changed);
		return () => media.removeEventListener('change', changed);
	});

	$effect(() => {
		if (!holder) return;
		void dark;
		const element = holder;
		const ink = cssColor('--muted');
		const grid = cssColor('--line');
		const xText = (value: number) =>
			xKind === 'day' ? dayFormat.format(new Date(value * 1000)) : clockText(value);
		const options: uPlot.Options = {
			width: Math.max(element.clientWidth, 200),
			height,
			cursor: { drag: { x: true, y: false }, points: { size: 6 } },
			legend: { live: true },
			scales: {
				x: { time: false },
				y: logLeft ? { distr: 3 } : {},
				...(right ? { r: {} } : {})
			},
			axes: [
				{
					stroke: ink,
					grid: { stroke: grid, width: 1 },
					ticks: { stroke: grid },
					values: (_u, splits) => splits.map(xText),
					...(xKind === 'day' ? { incrs: [DAY, 2 * DAY, 7 * DAY, 14 * DAY, 28 * DAY] } : {})
				},
				{
					stroke: ink,
					grid: { stroke: grid, width: 1 },
					ticks: { stroke: grid },
					label: left,
					labelSize: 18,
					size: 48
				},
				...(right
					? [
							{
								scale: 'r',
								side: 1,
								stroke: ink,
								grid: { show: false },
								ticks: { stroke: grid },
								label: right,
								labelSize: 18,
								size: 48
							} satisfies uPlot.Axis
						]
					: [])
			],
			series: [
				{ label: xKind === 'day' ? 'Day' : 'Time', value: (_u, v) => (v == null ? '—' : xText(v)) },
				...lines.map((line) => {
					const color = cssColor(line.color);
					const series: uPlot.Series = {
						label: line.label,
						stroke: color,
						width: line.points ? 0 : (line.width ?? 1.5),
						dash: line.dash,
						scale: line.right ? 'r' : 'y',
						spanGaps: false,
						value: (_u, v) => (v == null ? '—' : line.format ? line.format(v) : v.toFixed(1))
					};
					if (line.points) {
						series.paths = () => null;
						series.points = { show: true, size: 7, fill: color, stroke: color };
					} else {
						series.points = { show: false };
					}
					return series;
				})
			],
			hooks: {
				drawClear: [
					(u) => {
						const ctx = u.ctx;
						const { top, height: h } = u.bbox;
						for (const band of bands) {
							const from = u.valToPos(band.from, 'x', true);
							const to = u.valToPos(band.to, 'x', true);
							ctx.fillStyle = cssColor(band.color);
							ctx.globalAlpha = 0.12;
							ctx.fillRect(from, top, Math.max(to - from, 1), h);
						}
						ctx.globalAlpha = 1;
					}
				],
				draw: [
					(u) => {
						const ctx = u.ctx;
						const { top, height: h, left: l, width: w } = u.bbox;
						if (budget !== undefined) {
							const y = u.valToPos(budget, 'y', true);
							if (y >= top && y <= top + h) {
								ctx.save();
								ctx.strokeStyle = cssColor('--ok');
								ctx.setLineDash([4, 4]);
								ctx.lineWidth = 1;
								ctx.beginPath();
								ctx.moveTo(l, y);
								ctx.lineTo(l + w, y);
								ctx.stroke();
								ctx.restore();
							}
						}
						for (const mark of marks) {
							const at = u.valToPos(mark.x, 'x', true);
							ctx.save();
							ctx.strokeStyle = cssColor(mark.color);
							ctx.lineWidth = 2;
							ctx.beginPath();
							ctx.moveTo(at, top);
							ctx.lineTo(at, top + h);
							ctx.stroke();
							ctx.restore();
						}
					}
				],
				ready: [
					(u) => {
						if (!onpick) return;
						u.over.addEventListener('click', () => {
							const index = u.cursor.idx;
							if (index !== null && index !== undefined) onpick(u.data[0][index]);
						});
					}
				]
			}
		};
		const data: uPlot.AlignedData = [x, ...lines.map((line) => line.values)];
		const chart = new uPlot(options, data, element);
		const resize = new ResizeObserver(() =>
			chart.setSize({ width: Math.max(element.clientWidth, 200), height })
		);
		resize.observe(element);
		return () => {
			resize.disconnect();
			chart.destroy();
		};
	});
</script>

<figure class="chart" class:pickable={!!onpick} aria-label={label}>
	<div bind:this={holder}></div>
</figure>

<style>
	.chart {
		margin: 0;
		min-width: 0;
	}
	.pickable :global(.u-over) {
		cursor: pointer;
	}
	.chart :global(.uplot) {
		font-family: var(--body);
		color: var(--fg);
	}
	.chart :global(.u-legend) {
		font-size: 0.75rem;
		color: var(--muted);
		text-align: left;
		margin-top: 4px;
	}
	.chart :global(.u-legend .u-series) {
		padding: 1px 6px;
	}
	.chart :global(.u-legend .u-series > *) {
		padding: 1px 2px;
	}
	.chart :global(.u-legend .u-value) {
		color: var(--fg);
		font-variant-numeric: tabular-nums;
	}
	.chart :global(.u-select) {
		background: color-mix(in oklab, var(--accent) 15%, transparent);
	}
	@media (max-width: 640px) {
		.chart :global(.u-legend) {
			display: flex;
			flex-wrap: wrap;
		}
		.chart :global(.u-legend tr) {
			display: inline-flex;
		}
	}
</style>
