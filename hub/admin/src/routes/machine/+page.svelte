<script lang="ts">
	import { PageHeader } from '#lib/ui/index.ts';
	import { onMount, tick } from 'svelte';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { Meter, MeterIndicator, MeterLabel, MeterTrack } from '@ui-sdk/svelte/meter';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf, type UpdateStatus } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import Badge, { type Tone } from '#lib/components/Badge.svelte';
	import LogViewer from '#lib/components/LogViewer.svelte';
	import Time from '#lib/components/Time.svelte';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import {
		bytes,
		duration,
		machineApi,
		ROLLBACK_WORD,
		type MachinePage,
		type WorkflowRun
	} from '#lib/api/machine.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	let machine = $state<MachinePage | null>(null);
	let loading = $state(false);
	let error = $state<string | null>(null);
	/** The container of the log viewer. */
	let logsOf = $state(page.url.searchParams.get('logs') ?? '');
	let logsCard = $state<HTMLElement | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const next = await machineApi.machine();
			if (ticket !== latest) return;
			machine = next;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	onMount(async () => {
		await load();
		if (logsOf) {
			await tick();
			logsCard?.scrollIntoView({ block: 'start' });
		}
	});
	onTopics(['update', 'pulse'], load);

	const hub = $derived(machine?.hub ?? null);
	const probe = $derived(machine?.probe ?? null);
	const overview = $derived(probe?.overview ?? null);
	const containers = $derived(overview?.containers.map((container) => container.name) ?? []);
	/** The viewer's choices: the containers listed, and the one asked by the link if it is gone. */
	const viewerChoices = $derived(
		logsOf && !containers.includes(logsOf) ? [logsOf, ...containers] : containers
	);
	const running = $derived(hub?.update?.state === 'running' || hub?.busy === true);

	function short(sha: string | null | undefined): string {
		if (!sha) return '—';
		return /^[0-9a-f]{7,}$/i.test(sha) ? sha.slice(0, 8) : sha;
	}

	const deployBlocked = $derived(
		!hub
			? 'Loading'
			: !hub.updates
				? 'This hub has no updater (HUB_UPDATE_DIR).'
				: running
					? 'An update or a rollback is under way.'
					: null
	);
	const rollbackBlocked = $derived(
		deployBlocked ??
			(hub && !hub.previous ? 'No previous version was kept: the next update keeps one.' : null)
	);

	async function deploy() {
		if (deployBlocked) {
			toast.error('Not now', { description: deployBlocked });
			return;
		}
		const behind = hub?.behind;
		const ok = await ask({
			title: 'Deploy main?',
			description: `The machine fetches main${behind ? ` (${plural(behind, 'commit')} ahead)` : ''}, stops the running worlds (they save), builds the images, restarts the hub and checks it answers. It takes several minutes; a failure goes back by itself.`,
			confirmLabel: 'Deploy main',
			run: () => machineApi.deploy()
		});
		if (ok) {
			toast.success('Deploying main.', { description: 'The steps show here as they go.' });
			await load();
		}
	}

	async function rollback() {
		if (rollbackBlocked) {
			toast.error('Not now', { description: rollbackBlocked });
			return;
		}
		const ok = await ask({
			title: `Roll back to ${short(hub?.previous)}?`,
			description: `The machine puts back the images of the version before (${short(hub?.previous)}) and restarts the hub and the agent on them. The database stays as it is: a migration of the newer version is not undone. The worlds take the older server at their next start.`,
			confirmLabel: 'Roll back',
			destructive: true,
			confirmWord: ROLLBACK_WORD,
			run: (typed) => machineApi.rollback(typed)
		});
		if (ok) {
			toast.success('Rolling back.', { description: 'The steps show here as they go.' });
			await load();
		}
	}

	async function showLogs(name: string) {
		logsOf = name;
		await tick();
		logsCard?.scrollIntoView({ behavior: 'smooth', block: 'start' });
	}

	useCommands('machine', () => [
		{
			id: 'machine:deploy',
			label: 'Deploy main',
			group: 'Machine',
			keywords: ['update', 'hub', 'release'],
			hint: hub?.behind ? `${plural(hub.behind, 'commit')} behind` : undefined,
			run: deploy
		},
		{
			id: 'machine:rollback',
			label: 'Roll back the hub',
			group: 'Machine',
			keywords: ['rollback', 'previous', 'undo'],
			hint: hub?.previous ? `to ${short(hub.previous)}` : undefined,
			run: rollback
		},
		...containers.map((name) => ({
			id: `machine:logs:${name}`,
			label: `Logs ${name}`,
			group: 'Machine',
			keywords: ['logs', 'journal', 'container'],
			run: () => showLogs(name)
		}))
	]);

	const updateTone: Record<UpdateStatus['state'], Tone> = {
		idle: 'muted',
		running: 'info',
		done: 'ok',
		failed: 'danger',
		unknown: 'muted'
	};
	const ciTone: Record<WorkflowRun['state'], Tone> = {
		success: 'ok',
		failure: 'danger',
		running: 'info',
		other: 'muted'
	};
	const ciLabel: Record<WorkflowRun['state'], string> = {
		success: 'passed',
		failure: 'failed',
		running: 'running',
		other: 'stopped'
	};

	function stepLabel(step: string | undefined): string {
		return step ? step.replaceAll('_', ' ') : '';
	}

	function seconds(iso: string | null): number | null {
		if (!iso) return null;
		const at = Date.parse(iso);
		return Number.isNaN(at) ? null : Math.floor(at / 1000);
	}

	function used(total: number, available: number): number {
		return total > 0 ? Math.round(((total - available) / total) * 100) : 0;
	}
</script>

<svelte:head>
	<title>Machine · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Machine"
		mode="hub"
		subtitle="The one VPS behind everything: what runs on it, what it has left, and which build it runs."
	>
		{#snippet actions()}<Button onclick={load} disabled={loading}>Refresh</Button>{/snippet}
	</PageHeader>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if machine && hub}
		<section class="card" aria-labelledby="deploy-title">
			<header class="head">
				<h2 id="deploy-title">Hub deployment</h2>
				<div class="actions">
					<ActionButton variant="solid" blocked={deployBlocked} onclick={deploy}>Deploy main</ActionButton>
					<ActionButton variant="destructive" blocked={rollbackBlocked} onclick={rollback}
						>Roll back{#if hub.previous}&nbsp;to {short(hub.previous)}{/if}</ActionButton
					>
				</div>
			</header>
			<dl class="facts">
				<dt>Running</dt>
				<dd class="mono">{short(hub.commit)}</dd>
				<dt>main</dt>
				<dd>
					{#if hub.main}
						<a class="mono" href={hub.main.url} target="_blank" rel="noopener noreferrer">{short(hub.main.sha)}</a>
						<span class="muted">{hub.main.title}</span>
					{:else}<span class="faint">GitHub did not tell</span>{/if}
				</dd>
				<dt>Behind</dt>
				<dd>
					{#if hub.behind === null}
						<span class="faint">{hub.commit === 'unknown' ? 'built without its commit' : 'not compared'}</span>
					{:else if hub.behind === 0}
						up to date
					{:else if hub.compare_url}
						<a href={hub.compare_url} target="_blank" rel="noopener noreferrer">{plural(hub.behind, 'commit')}</a>
					{:else}
						{plural(hub.behind, 'commit')}
					{/if}
				</dd>
				<dt>Previous</dt>
				<dd>
					{#if hub.previous}<span class="mono">{short(hub.previous)}</span>
						<span class="faint">kept for a rollback</span>
					{:else}<span class="faint">none kept yet</span>{/if}
				</dd>
			</dl>

			{#if hub.update && hub.update.state !== 'idle'}
				{@const update = hub.update}
				<div class="update" aria-live="polite">
					<p>
						<Badge tone={updateTone[update.state]}>{update.state}</Badge>
						{#if update.step}<b>{stepLabel(update.step)}</b>{/if}
						{#if update.from || update.to}
							<span class="mono muted">{update.from ?? '?'} → {update.to ?? '?'}</span>
						{/if}
						{#if update.started_at}<span class="faint">started <Time at={update.started_at} /></span>{/if}
						{#if update.finished_at}<span class="faint">· ended <Time at={update.finished_at} /></span>{/if}
					</p>
					{#if update.error}<p class="form-error">{update.error}</p>{/if}
					{#if update.log.length > 0 && update.state !== 'done'}
						<pre class="update-log">{update.log.join('\n')}</pre>
					{/if}
				</div>
			{/if}
			{#if !hub.updates}
				<p class="muted">This hub has no update folder (HUB_UPDATE_DIR): it is updated by hand.</p>
			{/if}
		</section>

		{#if !probe?.installed}
			<section class="card" aria-labelledby="probe-title">
				<header><h2 id="probe-title">Probe not installed</h2></header>
				<p class="muted">
					The machine's probe tells its health, containers, logs and backups. It is not installed
					here, or its socket is not mounted: see “The machine's probe” in hub/README.md. The rest
					of the hub works without it.
				</p>
			</section>
		{:else if probe.error || !overview}
			<p class="card form-error" role="alert">The probe did not answer: {probe.error ?? 'no overview'}</p>
		{:else}
			{@const host = overview.host}
			<section class="grid health" aria-label="Health">
				<div class="card stack-tight">
					<h2>Disk</h2>
					{#if host.disk}
						{@const percent = used(host.disk.total, host.disk.available)}
						<Meter value={percent} max={100} format={{ style: 'decimal' }}>
							<div class="meter-head">
								<MeterLabel>{host.disk.path}</MeterLabel>
								<span class="meter-value" data-high={percent > 85}>{percent} %</span>
							</div>
							<MeterTrack><MeterIndicator /></MeterTrack>
						</Meter>
						<p class="muted">{bytes(host.disk.available)} free of {bytes(host.disk.total)}</p>
					{:else}<p class="faint">Not measured.</p>{/if}
				</div>
				<div class="card stack-tight">
					<h2>Memory</h2>
					{#if host.memory}
						{@const percent = used(host.memory.total, host.memory.available)}
						<Meter value={percent} max={100} format={{ style: 'decimal' }}>
							<div class="meter-head">
								<MeterLabel>In use</MeterLabel>
								<span class="meter-value">{percent} %</span>
							</div>
							<MeterTrack><MeterIndicator /></MeterTrack>
						</Meter>
						<p class="muted">
							{bytes(host.memory.available)} available of {bytes(host.memory.total)}{#if host.memory.swap_total > 0}
								· swap {bytes(host.memory.swap_total - host.memory.swap_free)} used{/if}
						</p>
					{:else}<p class="faint">Not read.</p>{/if}
				</div>
				<div class="card stack-tight">
					<h2>Load</h2>
					<p class="big">{host.load[0].toFixed(2)}<span class="unit">of {host.cpus} cores</span></p>
					<p class="muted">
						5 min {host.load[1].toFixed(2)} · 15 min {host.load[2].toFixed(2)} · up {duration(host.uptime_seconds)}
					</p>
				</div>
			</section>

			<section class="card flush" aria-labelledby="sites-title">
				<header><h2 id="sites-title">Sites</h2></header>
				<ul class="rows">
					{#each overview.sites as site (site.url)}
						<li>
							<Badge tone={site.checked_at === 0 ? 'muted' : site.ok ? 'ok' : 'danger'}
								>{site.checked_at === 0 ? 'not yet' : site.ok ? 'up' : 'down'}</Badge
							>
							<a class="what" href={site.url} target="_blank" rel="noopener noreferrer">{site.url}</a>
							<span class="muted nowrap">
								{#if site.status}{site.status}{/if}{#if site.ms !== null} · {site.ms} ms{/if}{#if site.error}{site.error}{/if}
							</span>
							{#if site.checked_at > 0}<span class="faint nowrap hide-sm"><Time at={site.checked_at} /></span>{/if}
						</li>
					{/each}
				</ul>
			</section>

			<section class="card flush" aria-labelledby="containers-title">
				<header><h2 id="containers-title">Containers</h2></header>
				{#if overview.docker_error}
					<p class="empty form-error" role="alert">Docker did not answer: {overview.docker_error}</p>
				{:else if overview.containers.length === 0}
					<p class="empty">No container of the project.</p>
				{:else}
					<div class="table-wrap">
						<table aria-label="Containers">
							<thead>
								<tr>
									<th scope="col">Name</th>
									<th scope="col">State</th>
									<th scope="col" class="hide-sm">Image</th>
									<th scope="col" class="num">Memory</th>
									<th scope="col"><span class="visually-hidden">Actions</span></th>
								</tr>
							</thead>
							<tbody>
								{#each overview.containers as container (container.name)}
									<tr>
										<td class="mono">{container.name}</td>
										<td>
											<Badge tone={container.state === 'running' ? 'ok' : container.state === 'exited' ? 'muted' : 'warn'}
												>{container.state}</Badge
											>
											<span class="faint nowrap">{container.status}</span>
										</td>
										<td class="hide-sm mono-small">{container.image}</td>
										<td class="num nowrap">{bytes(container.memory)}</td>
										<td class="actions">
											<ActionButton onclick={() => showLogs(container.name)}>Logs</ActionButton>
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
			</section>

			<section class="card flush" id="logs" bind:this={logsCard} aria-labelledby="logs-title">
				<header><h2 id="logs-title">Logs</h2></header>
				{#if viewerChoices.length === 0}
					<p class="empty">No container to read.</p>
				{:else}
					<LogViewer containers={viewerChoices} bind:container={logsOf} />
				{/if}
			</section>

			<section class="card flush" aria-labelledby="backups-title">
				<header><h2 id="backups-title">Backups</h2></header>
				{#if overview.backups.error}
					<p class="empty form-error" role="alert">
						The probe cannot read {overview.backups.dir}: {overview.backups.error}
					</p>
				{:else if overview.backups.files.length === 0}
					<p class="empty">No dump of the database yet: is rustcraft-backup.timer installed?</p>
				{:else}
					<div class="table-wrap">
						<table aria-label="Backups">
							<thead>
								<tr>
									<th scope="col">File</th>
									<th scope="col" class="hide-sm">Kind</th>
									<th scope="col" class="num">Size</th>
									<th scope="col">Written</th>
								</tr>
							</thead>
							<tbody>
								{#each overview.backups.files as file (file.name)}
									<tr>
										<td class="mono">{file.name}</td>
										<td class="hide-sm">
											<Badge tone={file.kind === 'daily' ? 'info' : 'muted'}
												>{file.kind === 'update' ? 'before an update' : file.kind}</Badge
											>
										</td>
										<td class="num nowrap">{bytes(file.size)}</td>
										<td class="nowrap"><Time at={file.modified} /></td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
				<footer class="table-foot"><span class="mono-small">{overview.backups.dir}</span></footer>
			</section>
		{/if}

		<section class="card flush" aria-labelledby="ci-title">
			<header><h2 id="ci-title">CI of main</h2></header>
			{#if machine.workflows.length === 0}
				<p class="empty">GitHub did not tell.</p>
			{:else}
				<div class="table-wrap">
					<table aria-label="Workflows">
						<thead>
							<tr>
								<th scope="col">Workflow</th>
								<th scope="col">Last run</th>
								<th scope="col" class="hide-sm">Commit</th>
								<th scope="col">When</th>
							</tr>
						</thead>
						<tbody>
							{#each machine.workflows as run (run.name)}
								<tr>
									<td><a href={run.url} target="_blank" rel="noopener noreferrer">{run.name}</a></td>
									<td><Badge tone={ciTone[run.state]}>{ciLabel[run.state]}</Badge></td>
									<td class="hide-sm mono">{short(run.sha)}</td>
									<td class="nowrap"><Time at={seconds(run.created_at)} /></td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</section>
	{:else if !error}
		<p class="muted" aria-live="polite">Loading…</p>
	{/if}
</div>

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 8px 12px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.facts {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		gap: 6px 16px;
		margin: 12px 0 0;
	}
	.facts dt {
		color: var(--muted);
	}
	.facts dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.update {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 14px;
		padding-top: 12px;
		border-top: 1px solid var(--line);
	}
	.update p {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 10px;
	}
	.update-log {
		max-height: 260px;
		overflow: auto;
		margin: 0;
		padding: 8px 10px;
		border-radius: var(--radius);
		background: var(--bg);
		font-family: var(--mono);
		font-size: 0.75rem;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.health {
		grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
	}
	.big {
		font-size: 1.5rem;
		font-weight: 650;
		font-variant-numeric: tabular-nums;
	}
	.unit {
		margin-inline-start: 0.3em;
		font-size: 0.875rem;
		font-weight: 500;
		color: var(--muted);
	}
	.meter-head {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 8px;
		margin: 6px 0;
		font-size: 0.8125rem;
	}
	.meter-value {
		font-variant-numeric: tabular-nums;
		color: var(--muted);
	}
	.meter-value[data-high='true'] {
		color: var(--danger);
		font-weight: 600;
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
		overflow-wrap: anywhere;
	}
	@media (max-width: 560px) {
		.rows li {
			flex-wrap: wrap;
		}
	}
</style>
