<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, messageOf, type Attention, type LobbyState, type Pulse } from '#lib/api/index.ts';
	import {
		mapApi,
		type Metrics,
		type Presence,
		type PresenceMode,
		type TodayLine
	} from '#lib/api/map.ts';
	import { short } from '#lib/api/releases.ts';
	import { Button, PageHeader, Pill, Sparkline, type Tone } from '#lib/ui/index.ts';
	import { fullTime, plural, when } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import { METRIC_LABEL, perfApi, shortCommit, type PerfHealth } from '#lib/api/perf.ts';

	let pulse = $state<Pulse | null>(null);
	let presence = $state<Presence | null>(null);
	let metrics = $state<Metrics | null>(null);
	let today = $state<TodayLine[] | null>(null);
	/** The health of the build, from the telemetry: admins only. */
	let perf = $state<PerfHealth | null>(null);
	let error = $state<string | null>(null);
	let loading = $state(false);
	/** When the curve was read last (ms): read again at most every minute. */
	let metricsAt = 0;
	/** The time, ticking each minute, for the durations. */
	let now = $state(Date.now() / 1000);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		const curve = Date.now() - metricsAt >= 60_000;
		const [nextPulse, nextPresence, nextToday, nextMetrics] = await Promise.allSettled([
			api.pulse(),
			mapApi.presence(),
			mapApi.today(),
			curve ? mapApi.metrics('24h') : Promise.resolve(null)
		]);
		if (ticket !== latest) return;
		if (nextPulse.status === 'fulfilled') {
			pulse = nextPulse.value;
			error = null;
		} else {
			error = messageOf(nextPulse.reason);
		}
		if (nextPresence.status === 'fulfilled') presence = nextPresence.value;
		if (isAdmin())
			perfApi.health().then(
				(next) => (perf = next),
				() => (perf = null)
			);
		if (nextToday.status === 'fulfilled') today = nextToday.value.lines;
		if (nextMetrics.status === 'fulfilled' && nextMetrics.value) {
			metrics = nextMetrics.value;
			metricsAt = Date.now();
		}
		now = Date.now() / 1000;
		loading = false;
	}

	onMount(() => {
		load();
		// the durations and the curve move on even when nothing happens
		const timer = setInterval(() => {
			now = Date.now() / 1000;
			if (Date.now() - metricsAt >= 60_000) load();
		}, 60_000);
		return () => clearInterval(timer);
	});
	onTopics(['pulse', 'network', 'realms', 'invites', 'accounts', 'update'], load);

	/** The pages of this admin an attention item may lead to, by the path the hub gives (the
	 * names before the rework of the admin, which the hub still uses for some). */
	const pages: Record<string, string> = {
		'/': resolve('/'),
		'/network': resolve('/official'),
		'/official': resolve('/official'),
		'/accounts': resolve('/moderation'),
		'/moderation': resolve('/moderation'),
		'/players': resolve('/players'),
		'/worlds': resolve('/realms'),
		'/realms': resolve('/realms'),
		'/invites': resolve('/invites'),
		'/machine': resolve('/machine'),
		'/releases': resolve('/releases'),
		'/audit': resolve('/log'),
		'/log': resolve('/log'),
		'/performance': resolve('/performance')
	};
	/** Where each kind of attention is, as its label says. */
	const where: Record<string, string> = {
		ci_failed: 'Releases',
		update_failed: 'Releases',
		hub_behind: 'Releases',
		disk_full: 'Machine',
		backup_old: 'Machine',
		reports: 'Moderation',
		worlds_failed: 'Realms',
		worlds_full: 'Realms',
		network_failed: 'Official server',
		network_full: 'Official server',
		perf_worse: 'Performance'
	};

	/** What needs attention: the hub's, then a build the telemetry marked worse (admins only). */
	const attention = $derived.by((): Attention[] => {
		const items = [...(pulse?.attention ?? [])];
		const build = perf?.build;
		if (build?.state === 'worse' && build.commit) {
			const worst = [...build.changes].sort((a, b) => b.worse - a.worse)[0];
			const cause = build.cause;
			items.push({
				severity: 'warning',
				kind: 'perf_worse',
				title: worst
					? `Build ${shortCommit(build.commit)} is ${Math.round(worst.worse * 100)} % worse on ${METRIC_LABEL[worst.metric]}`
					: `Build ${shortCommit(build.commit)} is worse`,
				detail: cause
					? `Most of it from ${cause.name} hitches, on ${cause.gpus} of ${plural(cause.of_gpus, 'GPU')}.${build.running ? '' : ' It is not the build the hub runs.'}`
					: build.running
						? null
						: 'It is not the build the hub runs.',
				href: '/performance',
				action: 'See the performance'
			});
		}
		return items;
	});

	function external(href: string): boolean {
		return /^https?:\/\//.test(href);
	}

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

	useCommands('map', () => [
		{ id: 'map:refresh', label: 'Refresh the map', group: 'Map', run: load },
		...attention.map((item, index) => ({
			id: `map:attention:${index}`,
			label: item.title,
			group: 'Needs attention',
			hint: item.action,
			run: () => follow(item)
		}))
	]);

	const severityLabel: Record<Attention['severity'], string> = {
		critical: 'Critical',
		warning: 'Warning',
		notice: 'Notice'
	};

	const lobbyLabel: Record<LobbyState, string> = {
		asleep: 'Lobby asleep',
		starting: 'Lobby starting',
		open: 'Lobby open'
	};
	const lobbyTone: Record<LobbyState, Tone> = { asleep: 'off', starting: 'info', open: 'ok' };

	const modeColor: Record<PresenceMode, string> = {
		official: 'var(--mode-official)',
		realm: 'var(--mode-realms)',
		invite_host: 'var(--mode-invites)',
		invite_guest: 'var(--mode-invites)'
	};

	/** 38 min, 1 h 04. */
	function since(at: number | null): string {
		if (at === null) return '';
		const seconds = Math.max(0, now - at);
		if (seconds < 60) return 'just now';
		const minutes = Math.floor(seconds / 60);
		if (minutes < 60) return `${minutes} min`;
		return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
	}

	/** "20:31" today, "Tue 21:15" within the week (`format.ts`). */
	const at = (seconds: number) => when(seconds);

	// Online now
	const totals = $derived(presence?.totals ?? null);
	const invitesShown = $derived(isAdmin() && totals?.invite_host !== null && totals?.invite_host !== undefined);
	const invitePlayers = $derived((totals?.invite_host ?? 0) + (totals?.invite_guest ?? 0));
	/** The worlds players are in: the instances of the official server, the realms, the invitations. */
	const worldsWithPlayers = $derived.by(() => {
		if (!presence) return 0;
		const official = new Set(
			presence.players.filter((p) => p.mode === 'official' && p.realm_id).map((p) => p.realm_id)
		);
		const realms = presence.realms.filter((realm) => realm.players > 0).length;
		const hosts = presence.players.filter((p) => p.mode === 'invite_host').length;
		return official.size + realms + hosts;
	});
	const curve = $derived(metrics?.points.map((point) => point.players) ?? []);
	const curveLabel = $derived.by(() => {
		if (curve.length < 2) return 'Players online over the last 24 hours: not enough measures yet';
		const half = Math.floor(curve.length / 2);
		const mean = (values: number[]) => values.reduce((a, b) => a + b, 0) / Math.max(values.length, 1);
		const [before, after] = [mean(curve.slice(0, half)), mean(curve.slice(half))];
		const trend = after > before * 1.2 ? 'rising' : after < before * 0.8 ? 'falling' : 'steady';
		return `Players online over the last 24 hours, ${trend}${metrics?.peak ? `, peak ${metrics.peak.players} at ${at(metrics.peak.at)}` : ''}`;
	});

	// Friend invites
	const invites = $derived.by(() => {
		if (!presence) return [];
		const guests = new Map<string, number>();
		for (const player of presence.players)
			if (player.mode === 'invite_guest' && player.host_id)
				guests.set(player.host_id, (guests.get(player.host_id) ?? 0) + 1);
		return presence.players
			.filter((player) => player.mode === 'invite_host')
			.map((host) => ({ host: host.username, friends: guests.get(host.account_id) ?? 0, since: host.since }))
			.sort((a, b) => (a.since ?? now) - (b.since ?? now));
	});

	function rate(perSecond: number): string {
		const mib = perSecond / (1024 * 1024);
		if (mib >= 0.1) return mib.toFixed(1);
		return (perSecond / 1024).toFixed(0);
	}
	function rateUnit(perSecond: number): string {
		return perSecond / (1024 * 1024) >= 0.1 ? 'MiB/s relayed' : 'KiB/s relayed';
	}

	// Official server: who is in the lobby and in which game
	const officialLine = $derived.by(() => {
		if (!presence) return '';
		const official = presence.players.filter((p) => p.mode === 'official');
		const lobby = official.filter((p) => p.kind === 'lobby').length;
		const games = new Map<string, number>();
		for (const player of official)
			if (player.kind === 'game') games.set(player.game ?? 'a game', (games.get(player.game ?? 'a game') ?? 0) + 1);
		const parts = [];
		if (lobby > 0) parts.push(`${lobby} in the lobby`);
		for (const [game, count] of games) parts.push(`${count} playing ${game}`);
		return parts.length > 0 ? parts.join(' · ') : 'Nobody on the official server';
	});

	// Realms
	const realmsLine = $derived.by(() => {
		if (!pulse) return '';
		const parts: string[] = [];
		const running = presence?.realms ?? [];
		for (const realm of running.slice(0, 2))
			parts.push(`${realm.name} is running${realm.players > 0 ? ` (${realm.players})` : ''}`);
		if (running.length > 2) parts.push(`${running.length - 2} more running`);
		if (pulse.worlds.starting > 0) parts.push(`${pulse.worlds.starting} starting`);
		if (pulse.worlds.failed > 0) parts.push(`${pulse.worlds.failed} failed`);
		return parts.length > 0 ? parts.join(' · ') : 'No realm runs';
	});

	// The hub's band
	const hubItems = $derived.by(() => {
		if (!pulse) return [];
		const hub = pulse.hub;
		const items: { label: string; value: string; tone: Tone }[] = [];
		if (pulse.accounts)
			items.push({
				label: 'Accounts',
				value: `${pulse.accounts.accounts} · ${plural(pulse.accounts.sessions, 'session')}`,
				tone: 'ok'
			});
		if (pulse.relay)
			items.push({
				label: 'Relay',
				value: pulse.relay.enabled
					? `up · ${pulse.relay.open} of ${pulse.relay.max_sessions}`
					: 'off',
				tone: pulse.relay.enabled ? 'ok' : 'off'
			});
		items.push({
			label: 'Build',
			value:
				hub.behind === 0
					? `${short(hub.commit)} = main`
					: hub.behind
						? `${short(hub.commit)}, ${hub.behind} behind`
						: short(hub.commit),
			tone: hub.update?.state === 'running' ? 'info' : (hub.behind ?? 0) > 0 ? 'warn' : 'ok'
		});
		items.push({
			label: 'CI of main',
			value: hub.ci
				? { success: 'passing', failure: 'failing', running: 'running', other: 'stopped' }[hub.ci.state]
				: 'unknown',
			tone: hub.ci?.state === 'failure' ? 'warn' : hub.ci?.state === 'success' ? 'ok' : 'off'
		});
		const week = perf?.week;
		if (week)
			items.push({
				label: 'Perf',
				value: `${Math.round(week.fps)} FPS · ${(week.under30_share * 100).toFixed(1)} % under 30`,
				tone: perf?.build?.state === 'worse' && perf.build.running ? 'warn' : 'ok'
			});
		const machine = pulse.machine;
		if (machine) {
			if (machine.memory_used !== null && machine.memory_total)
				items.push({
					label: 'Memory',
					value: `${(machine.memory_used / 1e9).toFixed(1)} of ${(machine.memory_total / 1e9).toFixed(1)} GB`,
					tone: machine.memory_used / machine.memory_total > 0.9 ? 'warn' : 'ok'
				});
			if (machine.disk_used !== null)
				items.push({
					label: 'Disk',
					value: `${Math.round(machine.disk_used * 100)} % used`,
					tone: machine.disk_used > 0.85 ? 'warn' : 'ok'
				});
			items.push({
				label: 'Backup',
				value: machine.last_backup
					? `${at(machine.last_backup)}, ${machine.backups_kept} kept`
					: 'none yet',
				tone:
					machine.last_backup && now - machine.last_backup < 36 * 3600 ? 'ok' : 'warn'
			});
		}
		return items;
	});

	/** The day's lines, with the backup of the night when the probe tells it. */
	const dayLines = $derived.by(() => {
		const lines = [...(today ?? [])];
		const backup = pulse?.machine?.last_backup;
		if (backup && now - backup < 24 * 3600)
			lines.push({ at: backup, kind: 'backup', text: 'Backup of the database written', href: '/machine' });
		return lines.sort((a, b) => b.at - a.at).slice(0, 12);
	});

	const WHO_LINES = 8;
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
		{@const network = pulse.network}
		{@const worlds = pulse.worlds}
		<section class="online" aria-label="Online now">
			<div class="total">
				<span class="big">{totals?.total ?? '—'}</span>
				<span class="total-note"
					>{totals?.total === 1 ? 'player' : 'players'} online{#if worldsWithPlayers > 0}, in {plural(worldsWithPlayers, 'world')}{/if}</span
				>
			</div>
			{#if totals}
				<ul class="split">
					<li><span class="swatch" aria-hidden="true" style:background="var(--mode-official)"></span>{totals.official} on the official server</li>
					<li><span class="swatch" aria-hidden="true" style:background="var(--mode-realms)"></span>{totals.realm} in realms</li>
					{#if invitesShown}
						<li><span class="swatch" aria-hidden="true" style:background="var(--mode-invites)"></span>{invitePlayers} with friend invites</li>
					{/if}
				</ul>
			{/if}
			<div class="curve">
				<div class="curve-label">
					Last 24 hours{#if metrics?.peak}&nbsp;· peak {metrics.peak.players} at
						<time datetime={new Date(metrics.peak.at * 1000).toISOString()} title={fullTime(metrics.peak.at)}
							>{at(metrics.peak.at)}</time
						>{/if}
				</div>
				{#if curve.length > 1}
					<Sparkline values={curve} label={curveLabel} />
				{:else}
					<p class="faint">Not enough measures yet: one is written each minute.</p>
				{/if}
			</div>
		</section>

		<section class="where" aria-label="Where worlds run">
			<div class="modes" data-count={invitesShown ? 3 : 2}>
				{#if invitesShown}
					<div class="mode" style:background="var(--mode-invites-bg)">
						<a class="tile" href={resolve('/invites')}>
							<div class="tile-head"><span class="tile-title">Friend invites</span></div>
							<div class="figures">
								<div><div class="figure">{totals?.invite_host ?? 0}</div><div class="figure-label">worlds open</div></div>
								<div><div class="figure">{invitePlayers}</div><div class="figure-label">players</div></div>
								<div>
									<div class="figure">{rate(pulse.relay?.rate ?? 0)}</div>
									<div class="figure-label">{rateUnit(pulse.relay?.rate ?? 0)}</div>
								</div>
							</div>
							{#if invites.length > 0}
								<div class="list">
									{#each invites.slice(0, 3) as invite (invite.host)}
										<div class="list-row">
											<span>{invite.host}{#if invite.friends > 0}&nbsp;+ {plural(invite.friends, 'friend')}{/if}</span>
											<span class="muted">{since(invite.since)}</span>
										</div>
									{/each}
									{#if invites.length > 3}<div class="muted">and {invites.length - 3} more</div>{/if}
								</div>
							{/if}
							<div class="tile-note">
								{#if pulse.relay?.enabled}
									Relay: {pulse.relay.open} of {plural(pulse.relay.max_sessions, 'session')}. The hub only forwards packets.
								{:else}
									This hub runs no relay: nobody can invite friends.
								{/if}
							</div>
						</a>
					</div>
				{/if}

				<div class="mode" style:background="var(--mode-official-bg)">
					<a class="tile" href={resolve('/official')}>
						<div class="tile-head">
							<span class="tile-title">Official server</span>
							<Pill tone={lobbyTone[network.lobby]}>{lobbyLabel[network.lobby]}</Pill>
						</div>
						<div class="figures">
							<div><div class="figure">{network.players}</div><div class="figure-label">players</div></div>
							<div>
								<div class="figure">{network.games}</div>
								<div class="figure-label">{network.games === 1 ? 'game' : 'games'} running</div>
							</div>
							<div><div class="figure">{network.slots_used}/{network.slots}</div><div class="figure-label">slots</div></div>
						</div>
						<div class="tile-note">
							{officialLine}{#if network.peak_today > 0}&nbsp;· peak today {network.peak_today}{/if}
						</div>
					</a>
				</div>

				<div class="mode" style:background="var(--mode-realms-bg)">
					<svelte:element this={isAdmin() ? 'a' : 'div'} class="tile" href={isAdmin() ? resolve('/realms') : undefined}>
						<div class="tile-head">
							<span class="tile-title">Realms</span>
							{#if worlds.failed > 0}
								<Pill tone="warn">{worlds.failed} failed</Pill>
							{:else if worlds.running > 0}
								<Pill tone="ok">{worlds.running} running</Pill>
							{:else}
								<Pill tone="off">None running</Pill>
							{/if}
						</div>
						<div class="figures">
							<div><div class="figure">{totals?.realm ?? 0}</div><div class="figure-label">players</div></div>
							<div><div class="figure">{worlds.running}</div><div class="figure-label">running</div></div>
							<div><div class="figure">{worlds.slots_used}/{worlds.max_running}</div><div class="figure-label">slots</div></div>
						</div>
						<div class="tile-note">{realmsLine}</div>
					</svelte:element>
				</div>
			</div>

			<svelte:element this={isAdmin() ? 'a' : 'div'} class="hub" href={isAdmin() ? resolve('/machine') : undefined}>
				<div class="hub-head">
					<div class="hub-title">The hub</div>
					<div class="hub-note">Nobody plays here. It runs everything above.</div>
				</div>
				{#each hubItems as item (item.label)}
					<div class="hub-item">
						<div class="hub-label">{item.label}</div>
						<div class="hub-value">
							<span class="dot" aria-hidden="true" style:background="var(--{item.tone}-dot)"></span><span>{item.value}</span>
						</div>
					</div>
				{/each}
			</svelte:element>
		</section>

		<div class="columns">
			<section class="column" aria-labelledby="attention-title">
				<h2 id="attention-title">Needs attention <span class="count">{attention.length}</span></h2>
				{#if attention.length === 0}
					<p class="muted">Nothing needs you now.</p>
				{:else}
					{#each attention as item, index (index)}
						<div class="attention">
							<div class="attention-head">
								<span class="level" data-severity={item.severity}>{severityLabel[item.severity]}</span>
								{#if where[item.kind]}<span class="muted small">{where[item.kind]}</span>{/if}
							</div>
							<div class="attention-title">{item.title}</div>
							{#if item.detail}<div class="muted small">{item.detail}</div>{/if}
							{#if external(item.href)}
								<a class="go" href={item.href} target="_blank" rel="noopener noreferrer">{item.action} ↗</a>
							{:else}
								<a class="go" href={internal(item.href)}>{item.action}</a>
							{/if}
						</div>
					{/each}
				{/if}
			</section>

			<section class="column" aria-labelledby="who-title">
				<h2 id="who-title">Who is where</h2>
				{#if !presence}
					<p class="muted">Not known.</p>
				{:else if presence.players.length === 0}
					<p class="muted">Nobody plays right now.</p>
				{:else}
					<ul class="who">
						{#each presence.players.slice(0, WHO_LINES) as player (player.account_id + player.mode)}
							<li>
								<a class="who-name" href={resolve('/players/[id]', { id: player.account_id })}>{player.username}</a>
								<span class="dot" aria-hidden="true" style:background={modeColor[player.mode]}></span>
								<span class="who-place">{player.place}</span>
								<span class="muted small">{since(player.since)}</span>
							</li>
						{/each}
					</ul>
					<a class="small" href={resolve('/players')}>All {plural(presence.players.length, 'player')} online</a>
				{/if}
			</section>

			<section class="column" aria-labelledby="today-title">
				<h2 id="today-title">Today</h2>
				{#if dayLines.length === 0}
					<p class="muted">Nothing yet in the last 24 hours.</p>
				{:else}
					<ul class="day">
						{#each dayLines as line, index (index)}
							<li>
								<time class="day-at" datetime={new Date(line.at * 1000).toISOString()} title={fullTime(line.at)}>{at(line.at)}</time>
								{#if line.href && (isAdmin() || !['/realms', '/invites', '/releases', '/machine'].includes(line.href))}
									<a class="day-text" href={internal(line.href)}>{line.text}</a>
								{:else}
									<span class="day-text">{line.text}</span>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
				<a class="small" href={resolve('/log')}>{isAdmin() ? 'Full log' : 'Your actions in the log'}</a>
			</section>
		</div>
	{:else if !error}
		<p class="muted" aria-live="polite">Loading…</p>
	{/if}
</div>

<style>
	.online {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 14px 36px;
		padding: 18px 20px;
		background: var(--surface);
		border: 2px solid var(--line);
	}
	.total {
		display: flex;
		align-items: baseline;
		gap: 12px;
	}
	.big {
		font-family: var(--display);
		font-size: 52px;
		font-weight: 700;
		line-height: 1;
	}
	.total-note {
		font-size: 16px;
		color: var(--fg-2);
	}
	.split {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 22px;
		margin: 0;
		padding: 0;
		list-style: none;
		color: var(--fg-2);
	}
	.swatch {
		display: inline-block;
		width: 9px;
		height: 9px;
		margin-right: 7px;
	}
	.curve {
		flex: 1 1 260px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.curve-label {
		font-size: 12px;
		color: var(--muted);
	}
	.where {
		display: flex;
		flex-direction: column;
	}
	.modes {
		container-type: inline-size;
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 12px;
	}
	.modes[data-count='2'] {
		grid-template-columns: repeat(2, minmax(0, 1fr));
	}
	@media (max-width: 1100px) {
		.modes,
		.modes[data-count='2'] {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.mode {
		display: flex;
		flex-direction: column;
		padding: 16px 14px 18px;
		min-width: 0;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 10px;
		height: 100%;
		padding: 14px;
		background: var(--surface);
		border: 2px solid var(--line);
		color: var(--fg-strong);
		text-decoration: none;
	}
	a.tile:hover {
		border-color: var(--line-strong);
	}
	.tile-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}
	.tile-title {
		font-family: var(--display);
		font-size: 17px;
		font-weight: 600;
	}
	.figures {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 22px;
	}
	.figure {
		font-family: var(--display);
		font-size: 26px;
		font-weight: 700;
		line-height: 1.1;
	}
	.figure-label,
	.tile-note,
	.small {
		font-size: 12px;
		color: var(--muted);
	}
	a.small {
		color: var(--link);
		font-size: 13px;
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 5px;
		padding-top: 10px;
		border-top: 1px solid var(--line);
		font-size: 13px;
		color: var(--fg-2);
	}
	.list-row {
		display: flex;
		justify-content: space-between;
		gap: 8px;
	}
	.hub {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 14px 32px;
		padding: 16px 20px;
		background: var(--mode-hub-bg);
		color: var(--fg-strong);
		text-decoration: none;
	}
	.hub-title {
		font-family: var(--display);
		font-size: 18px;
		font-weight: 700;
	}
	.hub-note,
	.hub-label {
		font-size: 12px;
		color: var(--mode-hub-label);
	}
	.hub-label {
		font-size: 11px;
		letter-spacing: 0.06em;
		text-transform: uppercase;
	}
	.hub-item {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	.hub-value {
		display: flex;
		align-items: center;
		gap: 7px;
		font-weight: 500;
	}
	.dot {
		width: 8px;
		height: 8px;
		flex: none;
	}
	.columns {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 16px;
		align-items: start;
	}
	@media (max-width: 1100px) {
		.columns {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.column {
		display: flex;
		flex-direction: column;
		gap: 12px;
		min-width: 0;
		padding: 16px;
		background: var(--surface);
		border: 2px solid var(--line);
	}
	.column h2 {
		margin: 0;
		font-family: var(--display);
		font-size: 16px;
		font-weight: 600;
	}
	.count {
		color: var(--muted);
		font-weight: 500;
	}
	.attention {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 12px;
		background: var(--surface-2);
	}
	.attention-head {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.attention-title {
		font-weight: 500;
	}
	.level {
		padding: 1px 7px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
	}
	.level[data-severity='critical'] {
		background: var(--danger-bg);
		color: var(--danger);
	}
	.level[data-severity='warning'] {
		background: var(--warn-bg);
		color: var(--warn);
	}
	.level[data-severity='notice'] {
		background: var(--info-bg);
		color: var(--info);
	}
	.go {
		align-self: flex-start;
		display: inline-flex;
		align-items: center;
		min-height: 32px;
		padding: 0 12px;
		border: 2px solid var(--line-strong);
		background-color: var(--surface-2);
		box-shadow:
			inset 0 -3px 0 var(--bevel-lo),
			inset 0 2px 0 var(--bevel-hi);
		color: var(--fg-strong);
		text-decoration: none;
		font-size: 13px;
		font-weight: 500;
	}
	.who,
	.day {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.who li {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 40px;
		border-bottom: 1px solid var(--line-soft);
	}
	.who-name {
		flex: 0 0 84px;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		font-weight: 500;
		color: var(--fg-strong);
	}
	.who .dot {
		width: 9px;
		height: 9px;
	}
	.who-place {
		flex: 1 1 auto;
		min-width: 0;
		color: var(--fg-2);
	}
	.day li {
		display: flex;
		gap: 12px;
		padding: 9px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.day-at {
		flex: 0 0 42px;
		font-family: var(--mono);
		font-size: 12px;
		color: var(--muted);
	}
	.day-text {
		flex: 1 1 auto;
		min-width: 0;
		color: var(--fg-2);
	}
</style>
