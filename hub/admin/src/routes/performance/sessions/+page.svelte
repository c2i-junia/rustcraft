<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { messageOf } from '#lib/api/client.ts';
	import Time from '#lib/components/Time.svelte';
	import { Panel, Pill, Table } from '#lib/ui/index.ts';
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

	const FILTERS = [
		{ key: 'player', label: 'Player', all: 'Everyone' },
		{ key: 'gpu', label: 'GPU', all: 'Every GPU' },
		{ key: 'commit', label: 'Commit', all: 'Every build' },
		{ key: 'kind', label: 'World', all: 'Every kind' }
	] as const;

	function facet(key: (typeof FILTERS)[number]['key']): string[] {
		const facets = list?.facets;
		if (!facets) return [];
		return { player: facets.players, gpu: facets.gpus, commit: facets.commits, kind: facets.kinds }[key];
	}

	function open(id: string) {
		goto(resolve('/performance/sessions/[id]', { id }));
	}
</script>

<svelte:head>
	<title>Sessions · Performance · Rustcraft hub admin</title>
</svelte:head>

<Panel title="Sessions" flush>
	{#snippet aside()}
		<div class="filters">
			{#each FILTERS as filter (filter.key)}
				<label>
					<span>{filter.label}</span>
					<select
						value={filters[filter.key]}
						onchange={(event) => setQuery({ [filter.key]: event.currentTarget.value })}
					>
						{#each choices(filter.all, facet(filter.key), filters[filter.key], filter.key === 'kind' ? plainKind : undefined) as choice (choice.value)}
							<option value={choice.value}>{choice.label}</option>
						{/each}
					</select>
				</label>
			{/each}
		</div>
	{/snippet}
	{#snippet footer()}
		<span aria-live="polite"
			>{loading
				? 'Loading…'
				: `${list?.sessions.length ?? 0} session${list?.sessions.length === 1 ? '' : 's'}${list && list.sessions.length >= list.limit ? `, the latest ${list.limit}` : ''}`}</span
		>
	{/snippet}
	{#if error}
		<p class="empty form-error" role="alert">{error}</p>
	{:else if list && list.sessions.length === 0}
		<p class="empty">
			No session in this period{filters.player || filters.gpu || filters.commit || filters.kind
				? ' with these filters'
				: ''}.
		</p>
	{:else if list}
		<div aria-busy={loading}>
			<Table label="Sessions" minWidth={900}>
				<thead>
					<tr>
						<th scope="col">Started</th>
						<th scope="col">Player</th>
						<th scope="col">World</th>
						<th scope="col">GPU</th>
						<th scope="col">Commit</th>
						<th scope="col" class="num">Length</th>
						<th scope="col" class="num">FPS</th>
						<th scope="col" class="num">&lt; 30 FPS</th>
						<th scope="col" class="num">Hitches</th>
						<th scope="col" class="num">Marks</th>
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
								{#if !session.ended}<Pill tone="info">open</Pill>{/if}
							</td>
							<td>
								{#if session.player}{session.player}{:else}<span class="mono-small"
										>{session.installation.slice(0, 8)}</span
									>{/if}
							</td>
							<td
								>{plainKind(session.kind)}{#if session.game}<span class="faint">{` · ${session.game}`}</span
									>{/if}</td
							>
							<td class="gpu" title={session.gpu}>{session.gpu}</td>
							<td class="mono-small"
								>{session.build_commit}{session.build_dirty ? '+' : ''}{#if session.build_profile !== 'release'}<span
										class="faint">{` ${session.build_profile}`}</span
									>{/if}</td
							>
							<td class="num nowrap">{span(session.seconds)}</td>
							<td class="num">{fps(session.frame_p50)}</td>
							<td class="num">{percent(session.under30_share)}</td>
							<td class="num">{session.hitches}</td>
							<td class="num">{session.marks || ''}</td>
						</tr>
					{/each}
				</tbody>
			</Table>
		</div>
	{:else}
		<p class="empty" aria-live="polite">Loading…</p>
	{/if}
</Panel>

<style>
	.filters {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
	}
	.filters label {
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-size: 12px;
		color: var(--muted);
	}
	.filters select {
		height: 32px;
		max-width: 22ch;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
	}
	.gpu {
		max-width: 22ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	tr.clickable {
		cursor: pointer;
	}
</style>
