<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { Button, PageHeader, Panel, Pill, Stat, Table, type Tone } from '#lib/ui/index.ts';
	import { messageOf } from '#lib/api/index.ts';
	import {
		bytes,
		duration,
		machineApi,
		type Container,
		type MachinePage,
		type World
	} from '#lib/api/machine.ts';
	import { releasesApi, short, sameCommit, type ReleasesPage } from '#lib/api/releases.ts';
	import { logApi, type AuditItem } from '#lib/api/log.ts';
	import LogViewer from '#lib/components/LogViewer.svelte';
	import Time from '#lib/components/Time.svelte';
	import { plural, sinceNow, when } from '#lib/format.ts';
	import { perfApi } from '#lib/api/perf.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	let machine = $state<MachinePage | null>(null);
	/** The release band and the CI card; the page shows without them. */
	let releases = $state<ReleasesPage | null>(null);
	let recent = $state<AuditItem[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	/** The container of the log viewer. */
	let logsOf = $state(page.url.searchParams.get('logs') ?? '');
	let logsCard = $state<HTMLElement | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		const [next, release, log] = await Promise.allSettled([
			machineApi.machine(),
			releasesApi.releases(),
			logApi.audit({ limit: 6 })
		]);
		if (ticket !== latest) return;
		if (next.status === 'fulfilled') {
			machine = next.value;
			error = null;
		} else {
			error = messageOf(next.reason);
		}
		releases = release.status === 'fulfilled' ? release.value : null;
		recent = log.status === 'fulfilled' ? log.value.entries : [];
		loading = false;
		// the full reports of the telemetry, on a volume of their own: a plus, measured by the probe
		const [volumes, health] = await Promise.allSettled([machineApi.volumes(), perfApi.health()]);
		if (ticket !== latest) return;
		const volume =
			volumes.status === 'fulfilled'
				? volumes.value.overview?.volumes.find((item) => item.name.endsWith('_telemetry-snapshots'))
				: undefined;
		reports =
			volume && volume.size !== null && health.status === 'fulfilled'
				? { bytes: volume.size, budget: health.value.snapshot_budget }
				: null;
	}
	/** The volume of the telemetry's full reports and its cap, when the probe measured it. */
	let reports = $state<{ bytes: number; budget: number } | null>(null);

	onMount(async () => {
		await load();
		if (logsOf) {
			await tick();
			logsCard?.scrollIntoView({ block: 'start' });
		}
	});
	onTopics(['update', 'pulse', 'realms'], load);

	const probe = $derived(machine?.probe ?? null);
	const overview = $derived(probe?.overview ?? null);
	const host = $derived(overview?.host ?? null);
	const containers = $derived(overview?.containers ?? []);
	const names = $derived(containers.map((container) => container.name));
	/** The viewer's choices: the containers listed, and the one asked by the link if it is gone. */
	const viewerChoices = $derived(logsOf && !names.includes(logsOf) ? [logsOf, ...names] : names);

	async function showLogs(name: string) {
		logsOf = name;
		await tick();
		logsCard?.scrollIntoView({ behavior: 'smooth', block: 'start' });
	}

	useCommands('machine', () =>
		names.map((name) => ({
			id: `machine:logs:${name}`,
			label: `Logs ${name}`,
			group: 'Machine',
			keywords: ['logs', 'journal', 'container'],
			run: () => showLogs(name)
		}))
	);

	// What each container is.
	const worlds = $derived(new Map((machine?.worlds ?? []).map((world) => [world.container, world])));

	type Group = 'realm' | 'lobby' | 'game' | 'database' | 'hub';
	interface Kind {
		group: Group;
		/** What it is, in a row of the table. */
		what: string;
		/** Its slice of the memory bar: worlds alone, the games by name, the rest together. */
		slice: string;
		color: string;
		world: World | null;
	}

	function kindOf(container: Container): Kind {
		const world = worlds.get(container.name) ?? null;
		if (world?.kind === 'hosted')
			return { group: 'realm', what: `Realm · ${world.name}`, slice: `Realm ${world.name}`, color: 'var(--mode-realms)', world };
		if (world?.kind === 'lobby')
			return { group: 'lobby', what: 'Official server · lobby', slice: 'Lobby', color: 'var(--mode-official)', world };
		if (world?.kind === 'game') {
			const game = world.game ?? world.name;
			return { group: 'game', what: `Official server · ${game}`, slice: game, color: 'var(--mode-official)', world };
		}
		if (container.kind === 'realm')
			return { group: 'realm', what: 'A world the hub no longer knows', slice: 'Other worlds', color: 'var(--mode-realms)', world: null };
		const name = container.name;
		if (/realm-agent/.test(name))
			return { group: 'hub', what: 'Starts and stops worlds', slice: 'Hub, agent, other', color: 'var(--mode-hub-label)', world: null };
		if (/(^|[-_])db([-_]|$)|postgres/.test(name))
			return { group: 'database', what: 'The database', slice: 'Database', color: 'var(--mode-hub)', world: null };
		if (/probe/.test(name))
			return { group: 'hub', what: 'The machine’s probe', slice: 'Hub, agent, other', color: 'var(--mode-hub-label)', world: null };
		if (/caddy/.test(name))
			return { group: 'hub', what: 'The web server', slice: 'Hub, agent, other', color: 'var(--mode-hub-label)', world: null };
		if (/hub/.test(name))
			return { group: 'hub', what: 'The hub', slice: 'Hub, agent, other', color: 'var(--mode-hub-label)', world: null };
		return { group: 'hub', what: container.image, slice: 'Hub, agent, other', color: 'var(--mode-hub-label)', world: null };
	}

	const rows = $derived(containers.map((container) => ({ container, kind: kindOf(container) })));

	const memoryTotal = $derived(host?.memory?.total ?? 0);
	const memoryUsed = $derived(host?.memory ? host.memory.total - host.memory.available : 0);

	/** The slices of the memory bar: the containers by what they are, then the system. */
	const slices = $derived.by(() => {
		const order: Group[] = ['realm', 'lobby', 'game', 'database', 'hub'];
		const sums = new Map<string, { label: string; bytes: number; color: string; group: Group }>();
		for (const { container, kind } of rows) {
			if (!container.memory || container.state !== 'running') continue;
			const slice = sums.get(kind.slice) ?? { label: kind.slice, bytes: 0, color: kind.color, group: kind.group };
			slice.bytes += container.memory;
			sums.set(kind.slice, slice);
		}
		const list = [...sums.values()].sort(
			(a, b) => order.indexOf(a.group) - order.indexOf(b.group) || b.bytes - a.bytes
		);
		const counted = list.reduce((sum, slice) => sum + slice.bytes, 0);
		if (memoryUsed > counted)
			list.push({ label: 'The system and the rest', bytes: memoryUsed - counted, color: 'var(--off-dot)', group: 'hub' });
		return list;
	});

	/** An estimate of the memory if every slot ran a world, from the worlds running now. */
	const estimate = $derived.by(() => {
		if (!machine || !host?.memory) return null;
		const running = rows.filter(
			({ container, kind }) => container.state === 'running' && container.memory && kind.world
		);
		const average = (group: (g: Group) => boolean) => {
			const of = running.filter(({ kind }) => group(kind.group));
			return of.length === 0 ? null : of.reduce((sum, row) => sum + (row.container.memory ?? 0), 0) / of.length;
		};
		const official = average((group) => group === 'lobby' || group === 'game');
		const realm = average((group) => group === 'realm');
		if (official === null && realm === null) return null;
		const worldsNow = running.reduce((sum, row) => sum + (row.container.memory ?? 0), 0);
		const need =
			memoryUsed -
			worldsNow +
			(official ?? realm ?? 0) * machine.slots.official +
			(realm ?? official ?? 0) * machine.slots.realms;
		return { need, official, realm, guessed: official === null || realm === null };
	});

	function upFor(container: Container): string {
		const match = /^Up (.+?)( \(.*\))?$/.exec(container.status);
		return match ? match[1] : container.status;
	}

	function stateTone(container: Container): Tone {
		if (container.state === 'running') return /unhealthy/.test(container.status) ? 'warn' : 'ok';
		return container.state === 'exited' ? 'off' : 'warn';
	}

	function stateWord(container: Container): string {
		if (container.state !== 'running') return container.state;
		if (/\(healthy\)/.test(container.status)) return 'Healthy';
		if (/unhealthy/.test(container.status)) return 'Unhealthy';
		return 'Running';
	}

	function percent(part: number, whole: number): number {
		return whole > 0 ? part / whole : 0;
	}

	function gb(count: number): string {
		return (count / 1e9).toFixed(count >= 10e9 ? 0 : 1);
	}

	/** What an audit row did, in a few words. */
	function what(entry: AuditItem): string {
		const action = entry.action.replaceAll('_', ' ');
		const details = entry.details as Record<string, unknown>;
		if (entry.action === 'hub_update_requested') return 'asked to deploy main';
		if (entry.action === 'hub_rollback_requested')
			return `asked to roll back${typeof details.to === 'string' ? ` to ${short(details.to)}` : ''}`;
		return entry.username ? `${action}: ${entry.username}` : action;
	}

	function who(entry: AuditItem): string {
		return entry.actor === 'self' ? (entry.username ?? 'a player') : entry.actor.replace(/^(admin|moderator):/, '');
	}


	// The release band, read-only.
	const band = $derived.by(() => {
		if (!releases) return null;
		const { chain, actions } = releases;
		const current = chain.main ? sameCommit(chain.hub.commit, chain.main.sha) : false;
		const games = chain.games;
		const older = releases.protocols.games.filter((game) => !game.current);
		return [
			{
				label: 'Running',
				value: `${short(chain.hub.commit)}${current ? ', same as main' : chain.hub.behind ? `, ${plural(chain.hub.behind, 'commit')} behind` : ''}`,
				tone: (chain.hub.behind ?? 0) > 0 ? 'warn' : 'ok'
			},
			{ label: 'Protocol', value: String(chain.hub.protocol), tone: 'ok' },
			{
				label: 'Up for',
				value: chain.hub.up_since ? duration(Date.now() / 1000 - chain.hub.up_since) : '—',
				tone: 'ok'
			},
			{ label: 'Kept to go back to', value: actions.previous ? short(actions.previous) : 'nothing yet', tone: actions.previous ? 'ok' : 'off' },
			{
				label: 'CI of main',
				value: chain.ci.state === 'failure' ? 'failing' : chain.ci.state === 'success' ? 'passing' : chain.ci.state === 'running' ? 'running' : 'unknown',
				tone: chain.ci.state === 'failure' ? 'warn' : chain.ci.state === 'success' ? 'ok' : 'off'
			},
			{
				label: 'Players’ games',
				value:
					games.active === 0
						? 'none seen in 7 days'
						: [
								`${games.current} on ${chain.hub.protocol}`,
								...older.map((game) =>
									game.protocol === null ? `${game.accounts} unknown` : `${game.accounts} on ${game.protocol}`
								)
							].join(', '),
				tone: games.older > 0 ? 'warn' : games.active > 0 ? 'ok' : 'off'
			}
		] satisfies { label: string; value: string; tone: Tone }[];
	});

	// what the relay and the gateway carried of what the machine sent
	const trafficNote = $derived(
		[
			machine?.traffic.relayed
				? `The relay of friend invites forwarded ${bytes(machine.traffic.relayed)} of it, both ways.`
				: null,
			machine?.traffic.gateway
				? `The gateway of the browser game carried ${bytes(machine.traffic.gateway)}, both ways.`
				: null,
			'Since midnight UTC.'
		]
			.filter((part) => part !== null)
			.join(' ')
	);

	const backups = $derived(overview?.backups ?? null);
	const daily = $derived(backups?.files.filter((file) => file.kind === 'daily') ?? []);
	const lastBackup = $derived(
		backups?.files.reduce<(typeof backups.files)[number] | null>(
			(best, file) => (!best || file.modified > best.modified ? file : best),
			null
		) ?? null
	);
</script>

<svelte:head>
	<title>Machine · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Machine"
		mode="hub"
		subtitle="The one VPS behind everything: what runs on it and what it has left."
	>
		{#snippet actions()}<Button onclick={load} disabled={loading}>Refresh</Button>{/snippet}
	</PageHeader>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if band}
		<section class="band" aria-label="The build it runs">
			{#each band as item (item.label)}
				<div class="band-item">
					<div class="band-label">{item.label}</div>
					<div class="band-value">
						<span class="dot" aria-hidden="true" style:background="var(--{item.tone}-dot)"></span>
						<span>{item.value}</span>
					</div>
				</div>
			{/each}
			<a class="band-link" href={resolve('/releases')}>Deploy and roll back on Releases</a>
		</section>
	{/if}

	{#if machine}
		{#if !probe?.installed}
			<Panel title="Probe not installed">
				<p class="muted">
					The machine's probe tells its health, containers, logs and backups. It is not installed
					here, or its socket is not mounted: see “The machine's probe” in hub/README.md. The rest
					of the hub works without it.
				</p>
			</Panel>
		{:else if probe.error || !overview || !host}
			<p class="card form-error" role="alert">The probe did not answer: {probe.error ?? 'no overview'}</p>
		{:else}
			<section class="gauges" aria-label="Resources">
				<Stat
					label="Processor"
					value={host.load[0].toFixed(2)}
					unit="load, {plural(host.cpus, 'core')}"
					gauge={Math.min(1, percent(host.load[0], host.cpus))}
					gaugeLabel="Load of the processor"
					note="5 min {host.load[1].toFixed(2)} · 15 min {host.load[2].toFixed(2)} · up {duration(host.uptime_seconds)}"
				/>
				{#if host.memory}
					<Stat
						label="Memory"
						value={gb(memoryUsed)}
						unit="of {gb(memoryTotal)} GB"
						gauge={percent(memoryUsed, memoryTotal)}
						gaugeLabel="Memory in use"
						note={host.memory.swap_total > 0
							? `Swap: ${bytes(host.memory.swap_total - host.memory.swap_free)} used of ${bytes(host.memory.swap_total)}.`
							: 'No swap.'}
					/>
				{:else}
					<Stat label="Memory" value="—" note="Not read." />
				{/if}
				{#if host.disk}
					{@const usedDisk = host.disk.total - host.disk.available}
					<Stat
						label="Disk"
						value={gb(usedDisk)}
						unit="of {gb(host.disk.total)} GB"
						gauge={percent(usedDisk, host.disk.total)}
						gaugeColor={percent(usedDisk, host.disk.total) > 0.85 ? 'var(--danger)' : undefined}
						gaugeLabel="Disk in use"
						note="{bytes(host.disk.available)} free on {host.disk.path}.{reports
							? ` Performance reports: ${bytes(reports.bytes)} of their ${Math.round(reports.budget / 2 ** 30)} GiB.`
							: ''}"
					/>
				{:else}
					<Stat label="Disk" value="—" note="Not measured." />
				{/if}
				{#if machine.traffic.sent !== null}
					<Stat
						label="Sent today"
						value={bytes(machine.traffic.sent).split(' ')[0]}
						unit={bytes(machine.traffic.sent).split(' ')[1]}
						note={trafficNote}
					/>
				{:else}
					<Stat
						label="Sent today"
						value="—"
						note="The probe does not tell the network bytes yet: update it (“The machine's probe”)."
					/>
				{/if}
			</section>

			{#if host.memory}
				<Panel title="Memory, by what uses it" note="{bytes(memoryUsed)} used of {bytes(memoryTotal)}">
					<div
						class="budget"
						role="img"
						aria-label="Memory in use: {slices.map((slice) => `${slice.label} ${bytes(slice.bytes)}`).join(', ')}, {bytes(memoryTotal - memoryUsed)} free"
					>
						{#each slices as slice (slice.label)}
							<div style:flex="0 0 {(percent(slice.bytes, memoryTotal) * 100).toFixed(2)}%" style:background={slice.color}></div>
						{/each}
					</div>
					<ul class="legend">
						{#each slices as slice (slice.label)}
							<li>
								<span class="swatch" aria-hidden="true" style:background={slice.color}></span>{slice.label} · {bytes(slice.bytes)}
							</li>
						{/each}
					</ul>
					<p class="muted estimate">
						{#if estimate}
							If every slot were taken ({machine.slots.official} on the official server, {plural(machine.slots.realms, 'realm')})
							it would need about {bytes(estimate.need)} of {bytes(memoryTotal)}, counting each world as
							much as those running now{#if estimate.guessed}&nbsp;(one kind runs no world: taken as the other){/if}.
							{#if estimate.need < memoryTotal * 0.8}There is room to raise the limits.{:else if estimate.need < memoryTotal}It fits, with little to spare.{:else}That is more than the machine has: keep the limits.{/if}
							A world grows with what its players explore: a guess, not a promise.
						{:else}
							No world runs now: nothing to estimate a full machine from ({machine.slots.official} slots on the official
							server, {plural(machine.slots.realms, 'realm')}).
						{/if}
					</p>
				</Panel>
			{/if}
		{/if}

		<div class="columns">
			<div class="main-col">
				{#if overview}
					<Panel title="Containers" flush>
						{#if overview.docker_error}
							<p class="empty form-error" role="alert">Docker did not answer: {overview.docker_error}</p>
						{:else if rows.length === 0}
							<p class="empty">No container of the project.</p>
						{:else}
							<Table label="Containers" minWidth={620}>
								<thead>
									<tr>
										<th scope="col">Container</th>
										<th scope="col">What it is</th>
										<th scope="col">State</th>
										<th scope="col" class="num">Memory</th>
										<th scope="col">Up for</th>
										<th scope="col"><span class="visually-hidden">Logs</span></th>
									</tr>
								</thead>
								<tbody>
									{#each rows as { container, kind } (container.name)}
										<tr>
											<th scope="row" class="mono-small">{container.name}</th>
											<td>
												<span class="what"><span class="swatch" aria-hidden="true" style:background={kind.color}></span>{kind.what}</span>
											</td>
											<td><span class="state" data-tone={stateTone(container)}>{stateWord(container)}</span></td>
											<td class="num nowrap">{bytes(container.memory)}</td>
											<td class="nowrap">{container.state === 'running' ? upFor(container) : '—'}</td>
											<td class="actions">
												<Button size="sm" aria-label="Logs of {container.name}" onclick={() => showLogs(container.name)}>Logs</Button>
											</td>
										</tr>
									{/each}
								</tbody>
							</Table>
						{/if}
					</Panel>

					<section class="card flush" id="logs" bind:this={logsCard} aria-labelledby="logs-title">
						<header><h2 id="logs-title">Logs of a container</h2></header>
						{#if viewerChoices.length === 0}
							<p class="empty">No container to read.</p>
						{:else}
							<LogViewer containers={viewerChoices} bind:container={logsOf} />
						{/if}
					</section>
				{/if}

				<Panel title="Log, latest">
					{#if recent.length === 0}
						<p class="muted">Nothing written yet.</p>
					{:else}
						<ul class="log">
							{#each recent as entry (entry.id)}
								<li>
									<span class="log-at" title={sinceNow(entry.at)}>{when(entry.at)}</span>
									<span class="log-who">{who(entry)}</span>
									<span class="log-what">{what(entry)}</span>
								</li>
							{/each}
						</ul>
					{/if}
					{#snippet footer()}<a href={resolve('/log')}>Every action, with filters</a>{/snippet}
				</Panel>
			</div>

			<div class="side-col">
				{#if releases}
					{@const ci = releases.chain.ci}
					<Panel title="CI of main" tone={ci.state === 'failure' ? 'warn' : 'default'}>
						{#snippet aside()}
							{#if ci.state}
								<Pill tone={ci.state === 'failure' ? 'warn' : ci.state === 'success' ? 'ok' : ci.state === 'running' ? 'info' : 'off'}
									>{ci.state === 'failure' ? 'Failing' : ci.state === 'success' ? 'Passing' : ci.state === 'running' ? 'Running' : 'Stopped'}</Pill
								>
							{/if}
						{/snippet}
						<p class="fg-2">
							{#if ci.total === 0}
								GitHub did not tell.
							{:else if ci.failing > 0}
								{ci.failing} of {plural(ci.total, 'workflow')} {ci.failing === 1 ? 'fails' : 'fail'} on {short(ci.sha)}. A deployment is
								not blocked by them: the hub builds main as it is.
							{:else}
								{plural(ci.total, 'workflow')} on {short(ci.sha)}{ci.running > 0 ? `, ${ci.running} still running` : ', all passed'}.
							{/if}
						</p>
						{#snippet footer()}<a href={resolve('/releases')}>Releases and CI runs</a>{/snippet}
					</Panel>
				{/if}

				{#if overview && backups}
					<Panel title="Backups">
						{#if backups.error}
							<p class="form-error" role="alert">The probe cannot read {backups.dir}: {backups.error}</p>
						{:else if !lastBackup}
							<p class="muted">No dump of the database yet: is rustcraft-backup.timer installed?</p>
						{:else}
							<p class="strong">
								<Time at={lastBackup.modified} /> · {bytes(lastBackup.size)} ·
								{lastBackup.kind === 'update' ? 'before an update' : 'the database'}
							</p>
							<p class="muted">
								{plural(daily.length, 'daily dump')} kept, one a night. They hold the database only: the
								worlds of realms and of the official server are not in them.
							</p>
						{/if}
						{#snippet footer()}<span class="mono-small">{backups.dir}</span>{/snippet}
					</Panel>

					<Panel title="Sites">
						{#if overview.sites.length === 0}
							<p class="muted">The probe checks no site.</p>
						{:else}
							<ul class="rows">
								{#each overview.sites as site (site.url)}
									<li>
										<span
											class="dot small"
											aria-hidden="true"
											style:background={site.checked_at === 0 ? 'var(--off-dot)' : site.ok ? 'var(--ok-dot)' : 'var(--danger)'}
										></span>
										<a class="site mono-small" href={site.url} target="_blank" rel="noopener noreferrer">{site.url.replace(/^https?:\/\//, '')}</a>
										<span class="faint nowrap">
											{#if site.checked_at === 0}not checked yet{:else if site.ok}{site.status}{#if site.ms !== null}&nbsp;· {site.ms} ms{/if}{:else}down{#if site.error}: {site.error}{/if}{/if}
										</span>
									</li>
								{/each}
							</ul>
						{/if}
					</Panel>
				{/if}
			</div>
		</div>
	{:else if !error}
		<p class="muted" aria-live="polite">Loading…</p>
	{/if}
</div>

<style>
	.band {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 28px;
		padding: 14px 18px;
		background: var(--mode-hub-bg);
		border: 2px solid var(--line);
	}
	.band-item {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	.band-label {
		font-size: 11px;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--mode-hub-label);
	}
	.band-value {
		display: flex;
		align-items: center;
		gap: 7px;
		font-weight: 500;
	}
	.band-link {
		margin-left: auto;
		font-size: 13px;
	}
	.dot {
		width: 8px;
		height: 8px;
		flex: none;
	}
	.gauges {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		gap: 12px;
	}
	.budget {
		display: flex;
		gap: 2px;
		height: 26px;
		overflow: hidden;
		background: var(--chart-track);
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 6px 22px;
		margin: 12px 0 0;
		padding: 0;
		list-style: none;
		font-size: 13px;
		color: var(--fg-2);
	}
	.swatch {
		display: inline-block;
		width: 9px;
		height: 9px;
		margin-right: 7px;
		flex: none;
	}
	.estimate {
		margin: 10px 0 0;
		font-size: 13px;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.main-col {
		flex: 3 1 560px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.side-col {
		flex: 2 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.what {
		display: inline-flex;
		align-items: center;
	}
	.state[data-tone='ok'] {
		color: var(--ok);
	}
	.state[data-tone='warn'] {
		color: var(--warn);
	}
	.state[data-tone='off'] {
		color: var(--muted);
	}
	.log,
	.rows {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.log li {
		display: flex;
		gap: 12px;
		padding: 9px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.log-at {
		flex: 0 0 42px;
		font-family: var(--mono);
		font-size: 12px;
		color: var(--muted);
	}
	.log-who {
		flex: 0 0 90px;
		font-weight: 500;
		overflow-wrap: anywhere;
	}
	.log-what {
		flex: 1 1 auto;
		min-width: 0;
		color: var(--fg-2);
	}
	.rows li {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 36px;
		border-bottom: 1px solid var(--line-soft);
	}
	.site {
		flex: 1 1 auto;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.strong {
		font-weight: 500;
	}
	.fg-2 {
		color: var(--fg-2);
	}
	@media (max-width: 560px) {
		.band-link {
			margin-left: 0;
		}
	}
</style>
