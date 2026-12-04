<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { Button } from '@ui-sdk/svelte/button';
	import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from '@ui-sdk/svelte/meter';
	import { api, messageOf, type Attention, type CiRun, type LobbyState, type Pulse } from '#lib/api/index.ts';
	import Badge, { type Tone } from '#lib/components/Badge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { PageHeader } from '#lib/ui/index.ts';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';

	let pulse = $state<Pulse | null>(null);
	let error = $state<string | null>(null);
	let loading = $state(false);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const next = await api.pulse();
			if (ticket !== latest) return;
			pulse = next;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	onMount(load);
	onTopics(['pulse', 'network', 'realms', 'reports', 'update'], load);

	/** The pages of this admin an attention item may lead to, by the path the hub gives (the
	 * names before the rework of the admin, which the hub still uses). */
	const pages: Record<string, string> = {
		'/': resolve('/'),
		'/network': resolve('/official'),
		'/official': resolve('/official'),
		'/accounts': resolve('/moderation'),
		'/moderation': resolve('/moderation'),
		'/players': resolve('/players'),
		'/worlds': resolve('/realms'),
		'/realms': resolve('/realms'),
		'/machine': resolve('/machine'),
		'/releases': resolve('/releases'),
		'/audit': resolve('/log'),
		'/log': resolve('/log')
	};

	function external(href: string): boolean {
		return /^https?:\/\//.test(href);
	}

	/** An admin path (`/worlds?state=failed`) as a link of this app. */
	function internal(href: string): string {
		const at = href.indexOf('?');
		const path = at < 0 ? href : href.slice(0, at);
		const query = at < 0 ? '' : href.slice(at);
		return (pages[path] ?? resolve('/')) + query;
	}

	function follow(item: Attention) {
		if (external(item.href)) window.open(item.href, '_blank', 'noopener');
		else goto(internal(item.href));
	}

	useCommands('pulse', () => [
		{ id: 'pulse:refresh', label: 'Refresh the map', group: 'Map', run: load },
		...(pulse?.attention ?? []).map((item, index) => ({
			id: `pulse:attention:${index}`,
			label: item.title,
			group: 'Needs attention',
			hint: item.action,
			run: () => follow(item)
		}))
	]);

	const severityTone: Record<Attention['severity'], Tone> = {
		critical: 'danger',
		warning: 'warn',
		notice: 'info'
	};

	const lobbyLabel: Record<LobbyState, string> = {
		asleep: 'Asleep',
		starting: 'Starting',
		open: 'Open'
	};
	const lobbyTone: Record<LobbyState, Tone> = { asleep: 'muted', starting: 'info', open: 'ok' };

	const ciLabel: Record<CiRun['state'], string> = {
		success: 'CI green',
		failure: 'CI red',
		running: 'CI running',
		other: 'CI stopped'
	};
	const ciTone: Record<CiRun['state'], Tone> = {
		success: 'ok',
		failure: 'danger',
		running: 'info',
		other: 'muted'
	};

	const feedLabel: Record<string, string> = { record: 'Record', night: 'Game Night', peak: 'Peak' };
	const feedTone: Record<string, Tone> = { record: 'accent', night: 'info', peak: 'ok' };

	function short(sha: string): string {
		return /^[0-9a-f]{7,}$/i.test(sha) ? sha.slice(0, 8) : sha;
	}
</script>

<svelte:head>
	<title>Map · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader title="Map" subtitle="Every world players are in right now." search>
		{#snippet actions()}<Button onclick={load} disabled={loading}>Refresh</Button>{/snippet}
	</PageHeader>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if pulse}
		{@const hub = pulse.hub}
		{@const network = pulse.network}
		{@const worlds = pulse.worlds}
		<section class="grid bricks" aria-label="Bricks">
			<div class="card brick">
				<header>
					<h2>Hub</h2>
					{#if hub.ci}
						<a class="badge-link" href={hub.ci.url} target="_blank" rel="noopener noreferrer"
							><Badge tone={ciTone[hub.ci.state]}>{ciLabel[hub.ci.state]}</Badge></a
						>
					{/if}
				</header>
				<p class="big mono">{short(hub.commit)}</p>
				<p class="muted">
					{#if hub.behind === null}
						{hub.commit === 'unknown' ? 'Built without its commit.' : 'Not compared with main.'}
					{:else if hub.behind === 0}
						Up to date with main.
					{:else if hub.compare_url}
						<a href={hub.compare_url} target="_blank" rel="noopener noreferrer"
							>{plural(hub.behind, 'commit')} behind main</a
						>
					{:else}
						{plural(hub.behind, 'commit')} behind main
					{/if}
				</p>
				{#if hub.main}
					<p class="faint clip" title={hub.main.title}>
						main: <a href={hub.main.url} target="_blank" rel="noopener noreferrer" class="mono"
							>{short(hub.main.sha)}</a
						>
						{hub.main.title}
					</p>
				{/if}
				{#if isAdmin()}<p>
						<a href={resolve('/releases')}>Deploy and roll back</a> ·
						<a href={resolve('/machine')}>logs and backups</a>
					</p>{/if}
				{#if hub.update && (hub.update.state === 'running' || hub.update.state === 'failed')}
					<p>
						<Badge tone={hub.update.state === 'running' ? 'info' : 'danger'}
							>{hub.update.state === 'running' ? 'Updating' : 'Update failed'}</Badge
						>
						{#if hub.update.step}<span class="muted">{hub.update.step.replaceAll('_', ' ')}</span>{/if}
					</p>
				{/if}
			</div>

			<a class="card brick link" href={resolve('/official')}>
				<header>
					<h2>Official server</h2>
					<Badge tone={lobbyTone[network.lobby]}>{lobbyLabel[network.lobby]}</Badge>
				</header>
				<p class="big">{network.players}<span class="unit">online</span></p>
				<p class="muted">
					peak today <b>{network.peak_today}</b> · {plural(network.games, 'game')} under way
				</p>
				<Meter value={network.slots_used} max={Math.max(network.slots, 1)} format={{ style: 'decimal' }}>
					<div class="meter-head">
						<MeterLabel>Slots in use</MeterLabel>
						<span class="meter-value"><MeterValue /> of {network.slots}</span>
					</div>
					<MeterTrack>
						<MeterIndicator />
					</MeterTrack>
				</Meter>
			</a>

			<svelte:element
				this={isAdmin() ? 'a' : 'div'}
				class="card brick"
				class:link={isAdmin()}
				href={isAdmin() ? resolve('/realms') : undefined}
			>
				<header>
					<h2>Realms</h2>
					{#if worlds.failed > 0}<Badge tone="danger">{worlds.failed} failed</Badge>{/if}
				</header>
				<p class="big">{worlds.running}<span class="unit">running</span></p>
				<p class="muted">{worlds.starting} starting</p>
				<Meter value={worlds.slots_used} max={Math.max(worlds.max_running, 1)} format={{ style: 'decimal' }}>
					<div class="meter-head">
						<MeterLabel>Slots in use</MeterLabel>
						<span class="meter-value"><MeterValue /> of {worlds.max_running}</span>
					</div>
					<MeterTrack>
						<MeterIndicator />
					</MeterTrack>
				</Meter>
			</svelte:element>
		</section>

		<section class="card flush" aria-labelledby="attention-title">
			<header><h2 id="attention-title">Needs attention</h2></header>
			{#if pulse.attention.length === 0}
				<p class="empty">Nothing needs you now.</p>
			{:else}
				<ul class="rows">
					{#each pulse.attention as item, index (index)}
						<li data-severity={item.severity}>
							<Badge tone={severityTone[item.severity]}>{item.severity}</Badge>
							<div class="what">
								<span class="title">{item.title}</span>
								{#if item.detail}<span class="muted detail">{item.detail}</span>{/if}
							</div>
							{#if external(item.href)}
								<a class="go" href={item.href} target="_blank" rel="noopener noreferrer"
									>{item.action} ↗</a
								>
							{:else}
								<a class="go" href={internal(item.href)}>{item.action}</a>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<section class="card flush" aria-labelledby="feed-title">
			<header><h2 id="feed-title">On the network</h2></header>
			{#if pulse.feed.length === 0}
				<p class="empty">Nothing yet: records, Game Nights and peaks of players show here.</p>
			{:else}
				<ul class="rows">
					{#each pulse.feed as line (line.id)}
						<li>
							<Badge tone={feedTone[line.kind] ?? 'muted'}>{feedLabel[line.kind] ?? line.kind}</Badge>
							<span class="what">{line.text}</span>
							<span class="faint nowrap"><Time at={line.at} /></span>
						</li>
					{/each}
				</ul>
			{/if}
		</section>
	{:else if !error}
		<p class="muted" aria-live="polite">Loading…</p>
	{/if}
</div>

<style>
	.bricks {
		grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
	}
	.brick {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
	}
	.brick > header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}
	.link {
		color: inherit;
		text-decoration: none;
		transition: border-color 120ms;
	}
	.link:hover {
		border-color: var(--line-strong);
		text-decoration: none;
	}
	.badge-link:hover {
		text-decoration: none;
	}
	.big {
		font-size: 1.5rem;
		font-weight: 650;
		font-variant-numeric: tabular-nums;
	}
	.big.mono {
		font-size: 1.25rem;
	}
	.unit {
		margin-inline-start: 0.3em;
		font-size: 0.875rem;
		font-weight: 500;
		color: var(--muted);
	}
	.clip {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meter-head {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		margin: 6px 0;
		font-size: 0.8125rem;
	}
	.meter-value {
		font-variant-numeric: tabular-nums;
		color: var(--muted);
	}
	.rows {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.rows li {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 16px;
		border-top: 1px solid var(--line);
	}
	.rows li:first-child {
		border-top: none;
	}
	.what {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.title {
		font-weight: 600;
	}
	.detail {
		font-size: 0.8125rem;
		overflow-wrap: anywhere;
	}
	.go {
		flex: none;
		padding: 4px 10px;
		border: 1px solid var(--line-strong);
		border-radius: var(--radius);
		color: var(--fg);
		font-weight: 500;
		white-space: nowrap;
	}
	.go:hover {
		background: var(--surface-2);
		text-decoration: none;
	}
	@media (max-width: 560px) {
		.rows li {
			flex-wrap: wrap;
		}
	}
</style>
