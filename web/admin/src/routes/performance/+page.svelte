<!-- Performance, Overview: four figures of the period, each day, the hitches by cause, and each
     build against the one before it. -->
<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import TimeChart from '#lib/components/TimeChart.svelte';
	import { isoDayShort, plural, todayUtc } from '#lib/format.ts';
	import {
		changeText,
		culpritLabel,
		daysOf,
		fps,
		hours,
		ms,
		percent,
		shortName,
		telemetryApi,
		type CommitFigures,
		type Culprit,
		type Overview
	} from '#lib/telemetry.ts';
	import { Panel, Pill, Stat, Table, type Tone } from '#lib/ui/index.ts';

	const days = $derived(daysOf(page.url.searchParams));
	const query = $derived(days === 14 ? '' : `?days=${days}`);
	let overview = $state<Overview | null>(null);
	let culprits = $state<Culprit[]>([]);
	let gpus = $state<number | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const [result, causes, machines] = await Promise.all([
				telemetryApi.overview(days),
				telemetryApi.culprits(days).catch(() => null),
				telemetryApi.machines(days).catch(() => null)
			]);
			if (ticket !== latest) return;
			overview = result;
			culprits = causes?.culprits ?? [];
			gpus = machines ? new Set(machines.machines.map((machine) => machine.gpu)).size : null;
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

	const played = $derived(overview?.by_day.filter((day) => day.hours > 0) ?? []);
	const dayX = $derived(played.map((day) => Date.parse(`${day.day}T00:00:00Z`) / 1000));
	/** The latest first. */
	const commits = $derived([...(overview?.by_commit ?? [])].reverse());
	const top = $derived(culprits.slice(0, 3));
	const mostLost = $derived(Math.max(1, ...top.map((culprit) => culprit.lost_ms)));

	/** 12.4 s, 850 ms: the time a cause cost past the frame budget. */
	function lost(value: number): string {
		return value >= 1000 ? `${(value / 1000).toFixed(1)} s` : `${Math.round(value)} ms`;
	}

	function playedText(commit: CommitFigures): string {
		const today = todayUtc();
		const last = commit.last_day === today ? 'today' : isoDayShort(commit.last_day);
		if (commit.first_day === commit.last_day) return last;
		return `${isoDayShort(commit.first_day)} – ${last}`;
	}

	/** The verdict of a build against the one before it, as a pill. */
	function verdict(commit: CommitFigures, index: number): { tone: Tone; text: string } {
		if (commit.regression) {
			return { tone: 'warn', text: `${commit.regression.changes.map(changeText).join(', ')} worse` };
		}
		return index === commits.length - 1
			? { tone: 'off', text: 'First seen' }
			: { tone: 'ok', text: 'Not worse' };
	}
</script>

<svelte:head>
	<title>Performance · Rustcraft hub admin</title>
</svelte:head>

{#if error}
	<p class="form-error" role="alert">{error}</p>
{:else if overview}
	{@const totals = overview.totals}
	<section class="tiles" aria-label="The period in figures" aria-busy={loading}>
		<Stat
			label="Median FPS"
			value={fps(totals.frame_p50)}
			unit="fps"
			note="p95 frame {ms(totals.frame_p95)} ms"
		/>
		<Stat label="Time under 30 FPS" value={percent(totals.under30_share)} note="of the time played" />
		<Stat
			label="Hitches a minute"
			value={totals.hitches_per_min.toFixed(1)}
			note={top[0] ? `most from ${top[0].name ? shortName(top[0].name) : culpritLabel(top[0].by)}` : 'none'}
		/>
		<Stat
			label="Sending"
			value={totals.players}
			unit={totals.players === 1 ? 'player' : 'players'}
			note="{hours(totals.hours)} played{gpus !== null ? ` · ${plural(gpus, 'GPU')}` : ''} · {plural(
				totals.sessions,
				'session'
			)}"
		/>
	</section>

	{#if totals.hours === 0}
		<Panel title="Nothing sent">
			<p class="muted">
				No one sent performance data in this period. Players turn it on in the game, in Video →
				“Send performance data”.
			</p>
		</Panel>
	{:else}
		<div class="columns">
			<Panel title="Each day" class="wide">
				{#snippet footer()}Median FPS, p95 FPS and the share of time under 30 FPS, day by day (UTC).{/snippet}
				<TimeChart
					label="Median FPS and share of time under 30 FPS each day"
					x={dayX}
					xKind="day"
					left="FPS"
					right="% < 30 FPS"
					height={220}
					lines={[
						{
							label: 'Median FPS',
							values: played.map((day) => Math.round(1000 / day.frame_p50)),
							color: '--mode-perf',
							width: 2,
							format: (v) => `${Math.round(v)} FPS`
						},
						{
							label: 'p95 FPS',
							values: played.map((day) => Math.round(1000 / day.frame_p95)),
							color: '--info',
							dash: [5, 4],
							format: (v) => `${Math.round(v)} FPS`
						},
						{
							label: 'Under 30 FPS',
							values: played.map((day) => day.under30_share * 100),
							color: '--danger',
							right: true,
							format: (v) => `${v.toFixed(1)} %`
						}
					]}
				/>
			</Panel>

			<Panel title="Hitches, by cause" class="narrow">
				{#snippet footer()}
					Ranked by the time past a 16.7 ms frame, over every player.
					<a href={resolve('/performance/culprits') + query}>All causes</a>
				{/snippet}
				{#if top.length === 0}
					<p class="muted">No hitch in this period.</p>
				{:else}
					<ol class="causes">
						{#each top as culprit (culprit.culprit)}
							<li>
								<div class="cause-head">
									<span class="cause-name" title={culprit.name ?? culprit.by}
										>{culprit.name ? shortName(culprit.name) : culpritLabel(culprit.by)}</span
									>
									<span class="cause-lost">{lost(culprit.lost_ms)} lost</span>
								</div>
								<div class="bar" aria-hidden="true">
									<span style:width="{(culprit.lost_ms / mostLost) * 100}%"></span>
								</div>
							</li>
						{/each}
					</ol>
				{/if}
			</Panel>
		</div>

		<Panel title="Each build" flush>
			{#snippet footer()}
				A build is worse when its frame p95, time under 30 FPS or hitches a minute are over 10 %
				worse than the build played before it, on the same GPUs, with half an hour played on each side.
			{/snippet}
			<Table label="Builds" minWidth={760}>
				<thead>
					<tr>
						<th scope="col">Commit</th>
						<th scope="col">Played</th>
						<th scope="col" class="num">Hours</th>
						<th scope="col" class="num">FPS</th>
						<th scope="col" class="num">p95 ms</th>
						<th scope="col" class="num">&lt; 30 FPS</th>
						<th scope="col" class="num">Hitches/min</th>
						<th scope="col">Against the one before</th>
					</tr>
				</thead>
				<tbody>
					{#each commits as commit, index (commit.commit)}
						{@const judged = verdict(commit, index)}
						<tr>
							<th scope="row">
								<a class="mono" href={resolve('/performance/sessions') + `?commit=${commit.commit}&days=${days}`}
									>{commit.commit}</a
								>
							</th>
							<td class="nowrap">{playedText(commit)}</td>
							<td class="num">{hours(commit.hours)}</td>
							<td class="num">{fps(commit.frame_p50)}</td>
							<td class="num">{ms(commit.frame_p95)}</td>
							<td class="num">{percent(commit.under30_share)}</td>
							<td class="num">{commit.hitches_per_min.toFixed(2)}</td>
							<td>
								<Pill tone={judged.tone}>{judged.text}</Pill>
								{#if commit.regression}
									<span class="muted small"> vs <span class="mono">{commit.regression.against}</span></span>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</Table>
		</Panel>

		<Panel title="Days" flush>
			<Table label="Days" minWidth={640}>
				<thead>
					<tr>
						<th scope="col">Day</th>
						<th scope="col" class="num">Hours</th>
						<th scope="col" class="num">Players</th>
						<th scope="col" class="num">Sessions</th>
						<th scope="col" class="num">FPS</th>
						<th scope="col" class="num">p95 ms</th>
						<th scope="col" class="num">&lt; 30 FPS</th>
						<th scope="col" class="num">Hitches/min</th>
					</tr>
				</thead>
				<tbody>
					{#each [...played].reverse() as day (day.day)}
						<tr>
							<th scope="row" class="nowrap">{isoDayShort(day.day)}</th>
							<td class="num">{hours(day.hours)}</td>
							<td class="num">{day.players}</td>
							<td class="num">{day.sessions}</td>
							<td class="num">{fps(day.frame_p50)}</td>
							<td class="num">{ms(day.frame_p95)}</td>
							<td class="num">{percent(day.under30_share)}</td>
							<td class="num">{day.hitches_per_min.toFixed(2)}</td>
						</tr>
					{/each}
				</tbody>
			</Table>
		</Panel>
	{/if}
{:else}
	<p class="muted" aria-live="polite">Loading…</p>
{/if}

<style>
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
	.columns :global(.wide) {
		flex: 3 1 520px;
		min-width: 0;
	}
	.columns :global(.narrow) {
		flex: 1 1 260px;
		min-width: 0;
	}
	.causes {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.cause-head {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		margin-bottom: 4px;
	}
	.cause-name {
		font-family: var(--mono);
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.cause-lost {
		color: var(--fg-2);
		font-size: 13px;
		white-space: nowrap;
	}
	.bar {
		height: 8px;
		background: var(--chart-track);
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--mode-perf);
	}
	.small {
		font-size: 12px;
	}
</style>
