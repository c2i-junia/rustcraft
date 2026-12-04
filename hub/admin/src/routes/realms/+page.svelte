<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import { bytes, duration, realmContainer } from '#lib/api/machine.ts';
	import {
		realmsApi,
		type AdminRealm,
		type RealmDetail,
		type RealmPage,
		type RealmState
	} from '#lib/api/realms.ts';
	import { perfApi, TICK_BUDGET_MS, type WorldTick } from '#lib/api/perf.ts';
	import { ask } from '#lib/confirm.ts';
	import LogViewer from '#lib/components/LogViewer.svelte';
	import Time from '#lib/components/Time.svelte';
	import { clock, day, fullTime, plural, weekday } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import {
		Bars,
		Button,
		Chip,
		LinkButton,
		PageHeader,
		Panel,
		Pill,
		Stat,
		Table,
		type Tone
	} from '#lib/ui/index.ts';
	import { setQuery } from '#lib/url.ts';

	const REALM = 'var(--mode-realms)';

	/** The filters of the list, as the mockup has them; `all` is all but the archived ones. */
	const FILTERS: { id: 'all' | RealmState; label: string }[] = [
		{ id: 'all', label: 'All' },
		{ id: 'running', label: 'Running' },
		{ id: 'failed', label: 'Failed' },
		{ id: 'stopped', label: 'Stopped' },
		{ id: 'archived', label: 'Archived' }
	];

	const filter = $derived.by(() => {
		const given = page.url.searchParams.get('state');
		return FILTERS.some((item) => item.id === given) ? (given as RealmState) : 'all';
	});
	const selectedId = $derived(page.url.searchParams.get('realm'));

	let data = $state<RealmPage | null>(null);
	let detail = $state<RealmDetail | null>(null);
	let error = $state<string | null>(null);
	let detailError = $state<string | null>(null);
	let loading = $state(true);
	let showLogs = $state(false);

	/** The world shown on the right: the one chosen, or the first of the list. */
	const selected = $derived(
		data?.realms.find((realm) => realm.id === selectedId) ?? data?.realms[0] ?? null
	);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const next = await realmsApi.realms(filter === 'all' ? undefined : filter);
			if (ticket !== latest) return;
			data = next;
			error = null;
			// the realms' ticks are a plus: the page shows without them
			perfApi.ticks().then(
				(told) => (ticks = new Map(told.realms.map((tick) => [tick.realm_id, tick]))),
				() => (ticks = new Map())
			);
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	/** The tick of each realm whose server sends its telemetry, by realm. */
	let ticks = $state<Map<string, WorldTick>>(new Map());

	let latestDetail = 0;
	async function loadDetail(id: string | null) {
		const ticket = ++latestDetail;
		if (!id) {
			detail = null;
			return;
		}
		try {
			const next = await realmsApi.realm(id);
			if (ticket !== latestDetail) return;
			detail = next;
			detailError = null;
		} catch (failure) {
			if (ticket !== latestDetail) return;
			detailError = messageOf(failure);
		}
	}

	$effect(() => {
		void filter;
		load();
	});
	$effect(() => {
		const id = selected?.id ?? null;
		showLogs = false;
		loadDetail(id);
	});
	onTopics(['realms'], () => {
		load();
		loadDetail(selected?.id ?? null);
	});

	// The countdowns move on by themselves.
	let now = $state(Date.now() / 1000);
	$effect(() => {
		const timer = setInterval(() => (now = Date.now() / 1000), 15_000);
		return () => clearInterval(timer);
	});

	const stateLabel: Record<RealmState, string> = {
		running: 'Running',
		starting: 'Starting',
		stopping: 'Stopping',
		stopped: 'Stopped',
		failed: 'Failed',
		archived: 'Archived'
	};
	const stateTone: Record<RealmState, Tone> = {
		running: 'ok',
		starting: 'info',
		stopping: 'info',
		stopped: 'off',
		failed: 'warn',
		archived: 'off'
	};
	const startable = (realm: AdminRealm) => realm.state === 'stopped' || realm.state === 'failed';
	const stoppable = (realm: AdminRealm) =>
		realm.state === 'running' || realm.state === 'starting' || realm.state === 'stopping';

	function choose(realm: AdminRealm) {
		setQuery({ realm: realm.id });
	}

	function pickFilter(id: 'all' | RealmState) {
		setQuery({ state: id === 'all' ? null : id, realm: null });
	}

	function count(id: 'all' | RealmState): number | undefined {
		return data?.counts[id];
	}

	/** "now" for a world with players, "failed at 19:42", or when it was last played. */
	function lastLine(realm: AdminRealm): string | null {
		if (realm.state === 'running' && realm.players > 0) return 'now';
		if (realm.state === 'failed') return `failed at ${clock(realm.state_changed_at)}`;
		return null;
	}

	function hours(seconds: number): string {
		if (seconds === 0) return '0 h';
		if (seconds < 3600) return `${Math.max(1, Math.round(seconds / 60))} min`;
		const value = seconds / 3600;
		return `${value >= 10 ? Math.round(value) : value.toFixed(1)} h`;
	}

	function words(text: string | undefined): string | null {
		if (!text) return null;
		return text.charAt(0).toUpperCase() + text.slice(1).replaceAll('-', ' ').replaceAll('_', ' ');
	}

	const roleLabel = { owner: 'Owner', operator: 'Operator', member: 'Member' } as const;

	const outcomeLabel = {
		stopped: 'stopped',
		idle: 'saved and stopped with nobody in it',
		failed: 'failed',
		archived: 'archived'
	} as const;

	// Actions: audited by the hub; stopping and archiving ask first.

	async function start(realm: AdminRealm) {
		try {
			await realmsApi.startRealm(realm.id);
			toast.success(`“${realm.name}” is starting.`, {
				description: `As its owner ${realm.owner.username} would start it.`
			});
			await load();
		} catch (failure) {
			toast.error(`“${realm.name}” did not start`, { description: messageOf(failure) });
		}
	}

	async function stop(realm: AdminRealm) {
		const ok = await ask({
			title: `Save and stop “${realm.name}”?`,
			description: `The world of ${realm.owner.username} saves and shuts down${realm.players > 0 ? `, and its ${plural(realm.players, 'player')} are disconnected` : ''}. Any member can start it again.`,
			confirmLabel: 'Save and stop',
			destructive: true,
			run: () => realmsApi.stopRealm(realm.id)
		});
		if (ok) {
			toast.success(`“${realm.name}” is stopping.`, { description: 'It saves, then stops.' });
			await load();
		}
	}

	async function archive(realm: AdminRealm) {
		const ok = await ask({
			title: `Archive “${realm.name}”?`,
			description: `The world of ${realm.owner.username} leaves every list at once, as when its owner deletes it, and cannot be started again. Its files are moved to an archive on the disk, which the realm agent's daily purge removes after its archive_days (30 by default).`,
			confirmLabel: 'Archive world',
			destructive: true,
			run: () => realmsApi.archiveRealm(realm.id)
		});
		if (ok) {
			toast.success(`“${realm.name}” is archived.`);
			setQuery({ realm: null });
			await load();
		}
	}

	useCommands('realms', () =>
		(data?.realms ?? []).flatMap((realm) => [
			{
				id: `realms:open:${realm.id}`,
				label: `Open “${realm.name}”`,
				group: 'Realms',
				hint: realm.owner.username,
				run: () => choose(realm)
			},
			...(startable(realm)
				? [
						{
							id: `realms:start:${realm.id}`,
							label: `Start “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => start(realm)
						}
					]
				: []),
			...(stoppable(realm)
				? [
						{
							id: `realms:stop:${realm.id}`,
							label: `Save and stop “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => stop(realm)
						}
					]
				: []),
			...(realm.state !== 'archived'
				? [
						{
							id: `realms:archive:${realm.id}`,
							label: `Archive “${realm.name}”`,
							group: 'Realms',
							hint: realm.owner.username,
							run: () => archive(realm)
						}
					]
				: [])
		])
	);

	const capacity = $derived(data?.capacity ?? null);
	const memory = $derived(capacity?.memory ?? null);
	const files = $derived(capacity?.files ?? null);
	/** The world of `detail` if it is the one shown, so that a slow answer does not show another. */
	const shown = $derived(detail && selected && detail.id === selected.id ? detail : null);
</script>

<!-- The tick of a realm's server over its last minutes, to its page of the telemetry. -->
{#snippet tickPill(tick: WorldTick)}
	<a
		class="tick"
		href={resolve('/performance/servers/[id]', { id: tick.server_id })}
		title="The 95th percentile of its ticks over its last minutes; a tick has 50 ms"
		><Pill tone={tick.tick_p95 < TICK_BUDGET_MS ? 'ok' : 'warn'}>tick p95 {Math.round(tick.tick_p95)} ms</Pill></a
	>
{/snippet}

<svelte:head>
	<title>Realms · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Realms"
		mode="realms"
		subtitle="Private worlds we run for a player and their members. They start when a member joins."
	>
		{#snippet actions()}<LinkButton href={resolve('/staff')}>Who may create realms</LinkButton>{/snippet}
	</PageHeader>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if capacity}
		<section class="capacity" aria-label="Capacity">
			<div class="tile">
				<Stat
					tile={false}
					label="Running at once"
					value={capacity.slots.used}
					unit="of {plural(capacity.slots.max, 'slot')}"
				/>
				<div class="slots" aria-hidden="true">
					{#each Array.from({ length: capacity.slots.max }, (_, n) => n) as n (n)}
						<span class:used={n < capacity.slots.used}></span>
					{/each}
				</div>
				<p class="note">
					When all {capacity.slots.max} are taken, a member who clicks Join is told to try later.
				</p>
			</div>

			<div class="tile">
				{#if memory?.if_all_ran != null}
					<Stat
						tile={false}
						label="Memory if all {capacity.slots.max} ran"
						value={bytes(memory.if_all_ran)}
						unit={memory.available != null ? `of ${bytes(memory.available)} free` : undefined}
						gauge={memory.available ? memory.if_all_ran / memory.available : undefined}
						gaugeColor={REALM}
					/>
					<p class="note">
						From what {memory.running
							.map((world) => `${world.name} uses now (${bytes(world.bytes)})`)
							.join(', ')}{memory.available != null && memory.if_all_ran < memory.available
							? '. Room for more slots.'
							: '.'}
					</p>
				{:else}
					<Stat
						tile={false}
						label="Memory if all {capacity.slots.max} ran"
						value="—"
						unit={memory?.available != null ? `${bytes(memory.available)} free` : undefined}
					/>
					<p class="note">
						{memory
							? 'No realm runs now: there is nothing to measure it from.'
							: 'The machine’s probe does not answer: no memory to show.'}
					</p>
				{/if}
			</div>

			<div class="tile">
				{#if files}
					<Stat
						tile={false}
						label="World files"
						value={bytes(files.bytes + files.archive_bytes)}
						unit="{plural(files.worlds, 'realm')} + {files.archives} archived"
						gauge={files.bytes + files.archive_bytes > 0
							? files.bytes / (files.bytes + files.archive_bytes)
							: 0}
						gaugeColor={REALM}
					/>
					<p class="note">
						{#if files.archives > 0}
							Archives take {bytes(files.archive_bytes)}{#if files.oldest_archive_at}, the oldest
								from {day(files.oldest_archive_at)}{/if}. The realm agent’s daily purge removes an
							archive after its archive_days (30 by default).
						{:else}
							No archive on the disk.
						{/if}
					</p>
				{:else}
					<Stat tile={false} label="World files" value="—" />
					<p class="note">The machine’s probe does not answer: no sizes to show.</p>
				{/if}
			</div>
		</section>
	{/if}

	<div class="split">
		{#snippet hidden()}
			{plural(data?.counts.archived ?? 0, 'archived realm')} hidden: Archived shows them.
		{/snippet}
		<Panel
			title="All realms"
			flush
			class="list"
			footer={data && filter === 'all' && data.counts.archived > 0 ? hidden : undefined}
		>
			{#snippet aside()}
				<div class="chips" role="group" aria-label="Show">
					{#each FILTERS as item (item.id)}
						<Chip
							pressed={filter === item.id}
							color={REALM}
							count={count(item.id)}
							onclick={() => pickFilter(item.id)}>{item.label}</Chip
						>
					{/each}
				</div>
			{/snippet}
			{#if data && data.realms.length === 0 && !loading}
				<p class="empty">
					{filter === 'all' ? 'No realm yet.' : `No realm is ${stateLabel[filter].toLowerCase()}.`}
				</p>
			{:else if data}
				<Table label="Realms" minWidth={640}>
					<thead>
						<tr>
							<th scope="col">Realm</th>
							<th scope="col">Owner</th>
							<th scope="col">State</th>
							<th scope="col" class="num">Players</th>
							<th scope="col" class="num">Members</th>
							<th scope="col" class="num">Disk</th>
							<th scope="col">Last played</th>
						</tr>
					</thead>
					<tbody aria-busy={loading}>
						{#each data.realms as realm (realm.id)}
							{@const on = selected?.id === realm.id}
							<tr class:selected={on}>
								<th scope="row">
									<button
										type="button"
										class="pick"
										aria-current={on ? 'true' : undefined}
										onclick={() => choose(realm)}>{realm.name}</button
									>
								</th>
								<td>{realm.owner.username}</td>
								<td>
									<Pill tone={stateTone[realm.state]}>{stateLabel[realm.state]}</Pill>
									{#if ticks.get(realm.id)}{@render tickPill(ticks.get(realm.id)!)}{/if}
								</td>
								<td class="num">{realm.players}</td>
								<td class="num">{realm.member_count}</td>
								<td class="num mono-small">{bytes(realm.disk)}</td>
								<td class="last">
									{#if lastLine(realm)}{lastLine(realm)}{:else}<Time at={realm.last_played_at} />{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</Table>
			{:else if loading}
				<p class="empty" aria-live="polite">Loading…</p>
			{/if}
		</Panel>

		<aside class="detail" aria-label="The realm chosen">
			{#if selected}
				<Panel title={selected.name} level={2}>
					{#snippet aside()}
						<Pill tone={stateTone[selected.state]}>{stateLabel[selected.state]}</Pill>
					{/snippet}
					<p class="by">
						Owned by <a href={resolve('/players/[id]', { id: selected.owner.id })}
							>{selected.owner.username}</a
						>{#if selected.slot !== null}&nbsp;· slot {selected.slot}{/if}{#if shown?.last_start && selected.state !== 'stopped' && selected.state !== 'archived'}&nbsp;·
							started {clock(shown.last_start.at)}{#if shown.last_start.by}&nbsp;by {shown.last_start.by}{/if}{/if}{#if shown?.memory}&nbsp;·
							{bytes(shown.memory)} of memory{/if}
					</p>
					{#if ticks.get(selected.id)}
						<p class="by">Its server: {@render tickPill(ticks.get(selected.id)!)}</p>
					{/if}
					{#if selected.failed_reason}
						<p class="failed" role="note">{selected.failed_reason}</p>
					{/if}
					<div class="actions">
						{#if startable(selected)}
							<Button variant="primary" size="sm" onclick={() => start(selected)}>Start</Button>
						{/if}
						{#if selected.state !== 'archived'}
							<Button size="sm" aria-expanded={showLogs} onclick={() => (showLogs = !showLogs)}
								>{showLogs ? 'Hide logs' : 'Logs'}</Button
							>
						{/if}
						{#if stoppable(selected)}
							<Button size="sm" onclick={() => stop(selected)}>Save and stop</Button>
						{/if}
						{#if selected.state !== 'archived'}
							<Button variant="danger" size="sm" onclick={() => archive(selected)}>Archive</Button>
						{/if}
					</div>
					{#if showLogs}
						<div class="logs"><LogViewer containers={[realmContainer(selected.id)]} compact /></div>
					{/if}

					{#if detailError}
						<p class="form-error" role="alert">{detailError}</p>
					{:else if shown}
						{#if selected.state === 'running' || selected.state === 'starting'}
							<section class="part" aria-labelledby="in-now">
								<h3 id="in-now">In it now</h3>
								{#if shown.in_now.length > 0}
									<p>
										{#each shown.in_now as player, index (player.id)}{index > 0 ? ', ' : ''}<a
												href={resolve('/players/[id]', { id: player.id })}>{player.username}</a
											>{#if player.since}&nbsp;({duration(Math.max(0, now - player.since))}){/if}{/each}
									</p>
								{:else if shown.players > 0}
									<p>{plural(shown.players, 'player')}: its server does not tell their names.</p>
								{:else}
									<p class="muted">Nobody.</p>
								{/if}
								<p class="note">
									{#if shown.stops_at}
										Saves and stops by itself {shown.stops_at > now
											? `in ${duration(shown.stops_at - now)}`
											: 'at its next check'}, as nobody is in it.
									{:else}
										Saves and stops by itself {duration(shown.idle_timeout_secs)} after the last
										player leaves.
									{/if}
								</p>
							</section>
						{/if}

						<section class="part" aria-labelledby="members">
							<h3 id="members">Members, {shown.members.length}</h3>
							<ul class="members">
								{#each shown.members as member (member.id)}
									<li>
										<a href={resolve('/players/[id]', { id: member.id })}>{member.username}</a>
										<span class="role">{roleLabel[member.role]}</span>
									</li>
								{/each}
							</ul>
							<p class="note">Read-only here. The owner changes members from the game.</p>
						</section>

						<section class="part" aria-labelledby="week">
							<h3 id="week">Last 7 days</h3>
							<Bars
								bars={shown.week.days.map((d) => ({
									label: weekday(d.day),
									value: d.played_secs
								}))}
								label="Time played per day over the last 7 days: {shown.week.days
									.map((d) => `${weekday(d.day)} ${hours(d.played_secs)}`)
									.join(', ')}"
								color={REALM}
								height={90}
								format={(value) => (value > 0 ? hours(value) : '')}
							/>
							<p class="note">
								{hours(shown.week.played_secs)} played · {plural(shown.week.starts, 'start')} ·
								{plural(shown.week.failures, 'crash', 'crashes')}
							</p>
							{#if shown.last_start?.ended_at && shown.last_start.outcome}
								<p class="note">
									Last run: started {fullTime(shown.last_start.at)}{#if shown.last_start.by}&nbsp;by
										{shown.last_start.by}{/if}, {outcomeLabel[shown.last_start.outcome]}
									{clock(shown.last_start.ended_at)}{#if shown.last_start.peak_players > 0}, up to
										{plural(shown.last_start.peak_players, 'player')}{/if}.
								</p>
							{/if}
						</section>

						<dl class="facts-grid">
							<div>
								<dt>World</dt>
								<dd>
									{[words(shown.settings.game_mode), words(shown.settings.difficulty)]
										.filter(Boolean)
										.join(' · ') || 'Default settings'}{#if shown.settings.world_type}<span
											class="muted"> · {words(shown.settings.world_type)}</span
										>{/if}
								</dd>
							</div>
							<div>
								<dt>Files</dt>
								<dd>{bytes(shown.disk)}</dd>
							</div>
							<div>
								<dt>Created</dt>
								<dd>{day(shown.created_at)}</dd>
							</div>
							<div>
								<dt>Game version</dt>
								<dd>{shown.protocol !== null ? `protocol ${shown.protocol}` : '—'}</dd>
							</div>
							{#if shown.archived_at}
								<div>
									<dt>Archived</dt>
									<dd>{day(shown.archived_at)}</dd>
								</div>
							{/if}
						</dl>
					{:else}
						<p class="muted" aria-live="polite">Loading…</p>
					{/if}
				</Panel>
			{:else if data}
				<Panel label="The realm chosen">
					<p class="muted">Choose a realm in the list.</p>
				</Panel>
			{/if}
		</aside>
	</div>
</div>

<style>
	.tick {
		margin-inline-start: 6px;
	}
	.tick:hover {
		text-decoration: none;
	}
	.capacity {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr));
		gap: 12px;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 16px;
		border: 2px solid var(--line);
		background: var(--surface);
	}
	.slots {
		display: flex;
		gap: 4px;
	}
	.slots span {
		flex: 1;
		height: 8px;
		background: var(--chart-track);
	}
	.slots span.used {
		background: var(--mode-realms);
	}
	.note {
		font-size: 0.75rem;
		color: var(--muted);
	}
	.split {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.split > :global(.list) {
		flex: 3 1 560px;
	}
	.detail {
		flex: 2 1 340px;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	tr.selected > :global(*) {
		background: color-mix(in oklab, var(--mode-realms) 14%, var(--surface));
	}
	tr.selected > th {
		box-shadow: inset 3px 0 0 var(--mode-realms);
	}
	.pick {
		padding: 0;
		border: 0;
		background: none;
		color: var(--fg);
		font: inherit;
		font-weight: 600;
		text-align: left;
		cursor: pointer;
	}
	.pick:hover {
		color: var(--link-hover);
		text-decoration: underline;
		text-underline-offset: 3px;
	}
	.last {
		color: var(--fg-2);
		white-space: nowrap;
	}
	.by {
		color: var(--fg-2);
		font-size: 0.8125rem;
	}
	.failed {
		padding: 8px 10px;
		background: var(--warn-bg);
		color: var(--warn);
		font-size: 0.8125rem;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.logs {
		border: 2px solid var(--line-soft);
		background: var(--inset);
	}
	.part {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding-top: 12px;
		border-top: 1px solid var(--line-soft);
	}
	.members {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.members li {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		padding: 6px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.role {
		color: var(--muted);
		font-size: 0.8125rem;
	}
	.facts-grid {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 10px 16px;
		margin: 0;
		padding-top: 12px;
		border-top: 1px solid var(--line-soft);
	}
	.facts-grid dt {
		font-size: 0.6875rem;
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--muted);
	}
	.facts-grid dd {
		margin: 0;
	}
</style>
