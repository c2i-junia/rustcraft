<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import { Panel, Tag } from '#lib/ui/index.ts';
	import Time from '#lib/components/Time.svelte';
	import {
		clock,
		culpritLabel,
		daysOf,
		ms,
		shortName,
		telemetryApi,
		viewerHref,
		type Culprit
	} from '#lib/telemetry.ts';

	const days = $derived(daysOf(page.url.searchParams));
	let culprits = $state<Culprit[] | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await telemetryApi.culprits(days);
			if (ticket !== latest) return;
			culprits = result.culprits;
			error = null;
		} catch (failure) {
			if (ticket === latest) error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void days;
		load();
	});

	const most = $derived(Math.max(1, ...(culprits ?? []).map((c) => c.lost_ms)));

	/** 12.4 s, 850 ms: the time a culprit cost past the frame budget. */
	function lost(value: number): string {
		return value >= 1000 ? `${(value / 1000).toFixed(1)} s` : `${Math.round(value)} ms`;
	}
</script>

<svelte:head>
	<title>Hitches · Performance · Rustcraft hub admin</title>
</svelte:head>

<p class="muted lead">
	The causes of the hitches, by the time they cost past a frame of 60 FPS (16.7 ms), over every player.
</p>

{#if error}
	<p class="form-error" role="alert">{error}</p>
{:else if !culprits}
	<p class="muted" aria-live="polite">Loading…</p>
{:else if culprits.length === 0}
	<Panel title="Hitches"><p class="muted">No hitch in this period.</p></Panel>
{:else}
	<ol class="culprits" aria-busy={loading}>
		{#each culprits as culprit, rank (culprit.culprit)}
			<li>
				<Panel label={culprit.name ?? culpritLabel(culprit.by)}>
					<div class="head">
						<span class="rank">{rank + 1}</span>
						<div class="what">
							<h2 title={culprit.name ?? culprit.by}>
								{culprit.name ? shortName(culprit.name) : culpritLabel(culprit.by)}
							</h2>
							<span class="muted"
								><Tag tone={culprit.by === 'unknown' ? 'off' : 'warn'}>{culpritLabel(culprit.by)}</Tag>
								{#if culprit.name}<span class="mono-small full">{culprit.name}</span>{/if}</span
							>
						</div>
						<div class="cost">
							<span class="value">{lost(culprit.lost_ms)}</span>
							<span class="muted">lost</span>
						</div>
					</div>
					<div class="bar" aria-hidden="true">
						<span style:width="{(culprit.lost_ms / most) * 100}%"></span>
					</div>
					<dl class="numbers">
						<div><dt>Hitches</dt><dd>{culprit.hitches}</dd></div>
						<div><dt>Players</dt><dd>{culprit.players}</dd></div>
						<div><dt>Sessions</dt><dd>{culprit.sessions}</dd></div>
						<div><dt>Typical</dt><dd>{ms(culprit.median_ms)} ms</dd></div>
						<div><dt>Worst</dt><dd>{ms(culprit.max_ms)} ms</dd></div>
						<div>
							<dt>First seen</dt>
							<dd><span class="mono">{culprit.first_commit}</span></dd>
						</div>
						<div><dt>Last</dt><dd><Time at={culprit.last_at} /></dd></div>
					</dl>
					<p class="gpus muted">On {culprit.gpus.join(', ')}</p>
					<div class="links">
						<span class="muted">Worst:</span>
						{#each culprit.worst as worst (worst.session + worst.t)}
							<a href={resolve('/performance/sessions/[id]', { id: worst.session })}
								>{Math.round(worst.ms)} ms, {clock(worst.t)} into its session</a
							>
						{/each}
						{#each culprit.snapshots as snapshot, index (snapshot)}
							<a href={viewerHref(snapshot)} target="_blank" rel="noopener"
								>Full report{culprit.snapshots.length > 1 ? ` ${index + 1}` : ''}</a
							>
						{/each}
					</div>
				</Panel>
			</li>
		{/each}
	</ol>
{/if}

<style>
	.lead {
		margin: 0;
	}
	.culprits {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.head {
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}
	.rank {
		flex: none;
		width: 28px;
		height: 28px;
		background: var(--surface-2);
		color: var(--muted);
		display: grid;
		place-items: center;
		font-family: var(--display);
		font-weight: 700;
		font-size: 14px;
	}
	.what {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.what h2 {
		margin: 0;
		font-family: var(--display);
		font-size: 16px;
		overflow-wrap: anywhere;
	}
	.what .full {
		margin-inline-start: 6px;
		white-space: normal;
		overflow-wrap: anywhere;
	}
	.cost {
		flex: none;
		text-align: right;
		display: flex;
		flex-direction: column;
	}
	.cost .value {
		font-family: var(--display);
		font-size: 22px;
		font-weight: 700;
		color: var(--fg-strong);
		font-variant-numeric: tabular-nums;
	}
	.cost .muted {
		font-size: 12px;
	}
	.bar {
		height: 8px;
		margin: 10px 0;
		background: var(--chart-track);
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--mode-perf);
	}
	.numbers {
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 8px 24px;
	}
	.numbers div {
		display: flex;
		flex-direction: column;
	}
	.numbers dt {
		font-size: 12px;
		color: var(--muted);
	}
	.numbers dd {
		margin: 0;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.gpus {
		margin: 8px 0;
		font-size: 13px;
	}
	.links {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 14px;
		font-size: 13px;
	}
</style>
