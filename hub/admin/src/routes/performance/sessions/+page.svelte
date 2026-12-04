<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { messageOf } from '#lib/api/client.ts';
	import Badge from '#lib/components/Badge.svelte';
	import FilterSelect from '#lib/components/FilterSelect.svelte';
	import PerfNav from '#lib/components/PerfNav.svelte';
	import Time from '#lib/components/Time.svelte';
	import {
		daysOf,
		fps,
		percent,
		plainKind,
		span,
		telemetryApi,
		type SessionList
	} from '#lib/telemetry.ts';
	import { setQuery } from '#lib/url.ts';

	const days = $derived(daysOf(page.url.searchParams));
	const filters = $derived({
		player: page.url.searchParams.get('player') ?? '',
		gpu: page.url.searchParams.get('gpu') ?? '',
		commit: page.url.searchParams.get('commit') ?? '',
		kind: page.url.searchParams.get('kind') ?? ''
	});

	let list = $state<SessionList | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await telemetryApi.sessions({ days, ...filters });
			if (ticket !== latest) return;
			list = result;
			error = null;
		} catch (failure) {
			if (ticket === latest) error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void days;
		void filters;
		load();
	});

	/** The choices of a filter: all, then the values seen, the one chosen kept. */
	function choices(all: string, values: string[], chosen: string, label = (v: string) => v) {
		const seen = chosen && !values.includes(chosen) ? [chosen, ...values] : values;
		return [{ value: '', label: all }, ...seen.map((value) => ({ value, label: label(value) }))];
	}

	function open(id: string) {
		goto(resolve('/performance/sessions/[id]', { id }));
	}
</script>

<svelte:head>
	<title>Sessions · Performance · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<div class="page-head">
		<h1>Performance</h1>
		<Button onclick={load}>Refresh</Button>
	</div>

	<PerfNav />

	<section class="card flush">
		<div class="filters">
			<FilterSelect
				label="Player"
				items={choices('Everyone', list?.facets.players ?? [], filters.player)}
				value={filters.player}
				onchange={(next) => setQuery({ player: next })}
			/>
			<FilterSelect
				label="GPU"
				items={choices('Every GPU', list?.facets.gpus ?? [], filters.gpu)}
				value={filters.gpu}
				onchange={(next) => setQuery({ gpu: next })}
			/>
			<FilterSelect
				label="Commit"
				items={choices('Every build', list?.facets.commits ?? [], filters.commit)}
				value={filters.commit}
				onchange={(next) => setQuery({ commit: next })}
			/>
			<FilterSelect
				label="World"
				items={choices('Every kind', list?.facets.kinds ?? [], filters.kind, plainKind)}
				value={filters.kind}
				onchange={(next) => setQuery({ kind: next })}
			/>
		</div>

		{#if error}
			<p class="empty form-error" role="alert">{error}</p>
		{:else if list && list.sessions.length === 0}
			<p class="empty">No session in this period{filters.player || filters.gpu || filters.commit || filters.kind ? ' with these filters' : ''}.</p>
		{:else if list}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Sessions">
					<thead>
						<tr>
							<th scope="col">Started</th>
							<th scope="col">Player</th>
							<th scope="col" class="hide-sm">World</th>
							<th scope="col" class="hide-sm">GPU</th>
							<th scope="col" class="hide-sm">Commit</th>
							<th scope="col" class="num">Length</th>
							<th scope="col" class="num">FPS</th>
							<th scope="col" class="num hide-sm">&lt; 30 FPS</th>
							<th scope="col" class="num">Hitches</th>
							<th scope="col" class="num hide-sm">Marks</th>
						</tr>
					</thead>
					<tbody>
						{#each list.sessions as session (session.id)}
							<tr class="clickable" onclick={() => open(session.id)}>
								<td class="nowrap">
									<a
										href={resolve('/performance/sessions/[id]', { id: session.id })}
										onclick={(e) => e.stopPropagation()}><Time at={session.started_at} /></a
									>
									{#if !session.ended}<Badge tone="info">open</Badge>{/if}
								</td>
								<td>
									{#if session.player}{session.player}{:else}<span class="mono-small"
											>{session.installation.slice(0, 8)}</span
										>{/if}
								</td>
								<td class="hide-sm">{plainKind(session.kind)}{#if session.game}<span class="faint">{` · ${session.game}`}</span>{/if}</td>
								<td class="hide-sm gpu" title={session.gpu}>{session.gpu}</td>
								<td class="hide-sm mono-small"
									>{session.build_commit}{session.build_dirty ? '+' : ''}{#if session.build_profile !== 'release'}<span class="faint">{` ${session.build_profile}`}</span>{/if}</td
								>
								<td class="num nowrap">{span(session.seconds)}</td>
								<td class="num">{fps(session.frame_p50)}</td>
								<td class="num hide-sm">{percent(session.under30_share)}</td>
								<td class="num">{session.hitches}</td>
								<td class="num hide-sm">{session.marks || ''}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		<footer class="table-foot">
			<span aria-live="polite"
				>{loading
					? 'Loading…'
					: `${list?.sessions.length ?? 0} session${list?.sessions.length === 1 ? '' : 's'}${list && list.sessions.length >= list.limit ? `, the latest ${list.limit}` : ''}`}</span
			>
		</footer>
	</section>
</div>

<style>
	.gpu {
		max-width: 22ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
