<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import PerfNav from '#lib/components/PerfNav.svelte';
	import TelemetryTokens from '#lib/components/TelemetryTokens.svelte';
	import TimeChart from '#lib/components/TimeChart.svelte';
	import {
		changeText,
		daysOf,
		fps,
		hours,
		ms,
		percent,
		telemetryApi,
		type Overview
	} from '#lib/telemetry.ts';

	const days = $derived(daysOf(page.url.searchParams));
	let overview = $state<Overview | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await telemetryApi.overview(days);
			if (ticket !== latest) return;
			overview = result;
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
	const commits = $derived([...(overview?.by_commit ?? [])].reverse());
</script>

<svelte:head>
	<title>Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<div class="page-head">
		<div class="title">
			<h1>Performance</h1>
			<span class="sub">What the games with “Send performance data” on, and the official servers, measured.</span>
		</div>
		<Button onclick={load}>Refresh</Button>
	</div>

	<PerfNav />

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{:else if overview}
		{@const totals = overview.totals}
		<section class="grid tiles" aria-label="Totals" aria-busy={loading}>
			<div class="card stat">
				<span class="label">Played</span>
				<span class="value">{hours(totals.hours)}</span>
				<span class="parts"><span><b>{totals.sessions}</b> sessions</span></span>
			</div>
			<div class="card stat">
				<span class="label">Players</span>
				<span class="value">{totals.players}</span>
				<span class="parts">installations</span>
			</div>
			<div class="card stat">
				<span class="label">Typical FPS</span>
				<span class="value">{fps(totals.frame_p50)}</span>
				<span class="parts"><span>frame <b>{ms(totals.frame_p50)}</b> ms</span></span>
			</div>
			<div class="card stat">
				<span class="label">Slow frames (p95)</span>
				<span class="value">{ms(totals.frame_p95)}<small>{' ms'}</small></span>
				<span class="parts">{fps(totals.frame_p95)} FPS</span>
			</div>
			<div class="card stat">
				<span class="label">Under 30 FPS</span>
				<span class="value">{percent(totals.under30_share)}</span>
				<span class="parts">of the time played</span>
			</div>
			<div class="card stat">
				<span class="label">Hitches</span>
				<span class="value">{totals.hitches_per_min.toFixed(2)}</span>
				<span class="parts">a minute</span>
			</div>
		</section>

		{#if totals.hours === 0}
			<p class="card empty">
				No one sent performance data in this period. Players turn it on in the game, in Video →
				“Send performance data”.
			</p>
		{:else}
			<section class="card">
				<header>
					<h2>Each day</h2>
					<span class="muted">typical FPS and time under 30 FPS</span>
				</header>
				<TimeChart
					label="Typical FPS and share of time under 30 FPS each day"
					x={dayX}
					xKind="day"
					left="FPS"
					right="% < 30 FPS"
					height={220}
					lines={[
						{
							label: 'Typical FPS',
							values: played.map((day) => Math.round(1000 / day.frame_p50)),
							color: '--accent',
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
			</section>

			<section class="card flush">
				<header>
					<h2>Each build</h2>
					<span class="muted">compared with the build played before it, on the same GPUs</span>
				</header>
				<div class="table-wrap">
					<table aria-label="Builds">
						<thead>
							<tr>
								<th scope="col">Commit</th>
								<th scope="col" class="hide-sm">Played</th>
								<th scope="col" class="num">Hours</th>
								<th scope="col" class="num">FPS</th>
								<th scope="col" class="num hide-sm">p95 ms</th>
								<th scope="col" class="num">&lt; 30 FPS</th>
								<th scope="col" class="num">Hitches/min</th>
								<th scope="col">Against the one before</th>
							</tr>
						</thead>
						<tbody>
							{#each commits as commit (commit.commit)}
								<tr>
									<td>
										<a
											class="mono"
											href={resolve('/performance/sessions') + `?commit=${commit.commit}&days=${days}`}
											>{commit.commit}</a
										>
									</td>
									<td class="hide-sm nowrap muted"
										>{commit.first_day === commit.last_day
											? commit.first_day
											: `${commit.first_day} → ${commit.last_day}`}</td
									>
									<td class="num">{hours(commit.hours)}</td>
									<td class="num">{fps(commit.frame_p50)}</td>
									<td class="num hide-sm">{ms(commit.frame_p95)}</td>
									<td class="num">{percent(commit.under30_share)}</td>
									<td class="num">{commit.hitches_per_min.toFixed(2)}</td>
									<td>
										{#if commit.regression}
											<div class="regression">
												<Badge tone="danger">Worse</Badge>
												<span class="muted"
													>{commit.regression.changes.map(changeText).join(', ')} vs
													<span class="mono">{commit.regression.against}</span></span
												>
											</div>
										{:else}
											<span class="faint">—</span>
										{/if}
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</section>

			<section class="card flush">
				<header>
					<h2>Days</h2>
				</header>
				<div class="table-wrap">
					<table aria-label="Days">
						<thead>
							<tr>
								<th scope="col">Day</th>
								<th scope="col" class="num">Hours</th>
								<th scope="col" class="num">Players</th>
								<th scope="col" class="num hide-sm">Sessions</th>
								<th scope="col" class="num">FPS</th>
								<th scope="col" class="num hide-sm">p95 ms</th>
								<th scope="col" class="num">&lt; 30 FPS</th>
								<th scope="col" class="num">Hitches/min</th>
							</tr>
						</thead>
						<tbody>
							{#each [...played].reverse() as day (day.day)}
								<tr>
									<td class="nowrap">{day.day}</td>
									<td class="num">{hours(day.hours)}</td>
									<td class="num">{day.players}</td>
									<td class="num hide-sm">{day.sessions}</td>
									<td class="num">{fps(day.frame_p50)}</td>
									<td class="num hide-sm">{ms(day.frame_p95)}</td>
									<td class="num">{percent(day.under30_share)}</td>
									<td class="num">{day.hitches_per_min.toFixed(2)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</section>
		{/if}
	{:else}
		<p class="muted" aria-live="polite">Loading…</p>
	{/if}

	<TelemetryTokens />
</div>

<style>
	.tiles {
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr));
	}
	.stat {
		gap: 4px;
	}
	.stat small {
		font-size: 0.875rem;
		font-weight: 500;
		color: var(--muted);
	}
	.regression {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 8px;
		font-size: 0.8125rem;
	}
	@media (max-width: 640px) {
		.tiles {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
</style>
