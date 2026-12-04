<!-- Friend invites: the worlds of Singleplayer opened to friends through the hub's relay. How it
     works, the relay now, the invites open (by their host, never their code) with End, the last
     7 days in totals only, the limits (changed without a restart), the refusals, and what the
     hub never shows. Admins only. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import {
		binary,
		invitesApi,
		mibPerSecond,
		rateLimit,
		type InviteItem,
		type InvitesPage,
		type RelayLimits
	} from '#lib/api/invites.ts';
	import { duration } from '#lib/api/machine.ts';
	import { ask } from '#lib/confirm.ts';
	import Time from '#lib/components/Time.svelte';
	import { plural, sinceNow } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { Bars, Button, PageHeader, Panel, Pill, Stat, Table, type Bar } from '#lib/ui/index.ts';

	/** How often the rates are read again while invites are open: they move with every packet,
	 * which the live stream does not tell. */
	const RATES_EVERY_MS = 10_000;

	let data = $state<InvitesPage | null>(null);
	let error = $state<string | null>(null);
	let now = $state(Date.now() / 1000);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const page = await invitesApi.invites();
			if (ticket !== latest) return;
			data = page;
			now = Date.now() / 1000;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
	}

	onMount(() => {
		load();
		const timer = setInterval(() => {
			if (data && data.invites.length > 0 && document.visibilityState === 'visible') load();
		}, RATES_EVERY_MS);
		return () => clearInterval(timer);
	});
	onTopics(['invites'], load);

	const limits = $derived(data?.limits.current ?? null);
	const paused = $derived(limits?.paused ?? false);

	async function setPaused(pause: boolean) {
		if (!data) return;
		const next: RelayLimits = { ...data.limits.current, paused: pause };
		const ok = await ask({
			title: pause ? 'Pause new invites?' : 'Let players invite friends again?',
			description: pause
				? 'Nobody can open a new invite until you resume. The invites open now go on, and their friends can still join them.'
				: 'Players can open new invites again, within the limits below.',
			confirmLabel: pause ? 'Pause new invites' : 'Resume invites',
			run: () => invitesApi.setLimits(next)
		});
		if (ok) {
			toast.success(pause ? 'New invites are paused.' : 'Invites are open again.');
			await load();
		}
	}

	async function end(invite: InviteItem) {
		const came = arrived(invite).length;
		const ok = await ask({
			title: `End the invite of ${invite.host}?`,
			description:
				came > 0
					? `Their ${plural(came, 'friend')} ${came === 1 ? 'is' : 'are'} disconnected. ${invite.host} keeps playing alone, and can invite again.`
					: `${invite.host} keeps playing alone, and can invite again.`,
			confirmLabel: 'End the invite',
			destructive: true,
			run: () => invitesApi.end(invite.host_id)
		});
		if (ok) {
			toast.success(`The invite of ${invite.host} ended.`);
			await load();
		}
	}

	useCommands('invites', () => [
		...(data?.enabled
			? [
					{
						id: 'invites:pause',
						label: paused ? 'Resume friend invites' : 'Pause new friend invites',
						group: 'Friend invites',
						keywords: ['relay', 'pause', 'resume'],
						run: () => setPaused(!paused)
					}
				]
			: []),
		...(data?.invites ?? []).map((invite) => ({
			id: `invites:end:${invite.host_id}`,
			label: `End the invite of ${invite.host}`,
			group: 'Friend invites',
			hint: plural(arrived(invite).length, 'friend'),
			run: () => end(invite)
		}))
	]);

	function arrived(invite: InviteItem) {
		return invite.friends.filter((friend) => friend.arrived_at !== null);
	}

	function friendsLine(invite: InviteItem): string {
		const came = arrived(invite).map((friend) => friend.username);
		const waiting = invite.friends
			.filter((friend) => friend.arrived_at === null)
			.map((friend) => friend.username);
		const parts = [];
		if (came.length > 0) parts.push(`with ${came.join(', ')}`);
		if (waiting.length > 0) parts.push(`${waiting.join(', ')} on the way`);
		return parts.length > 0 ? parts.join(' · ') : 'no friend yet';
	}

	/** The slots of friends of a world: filled for those that came. */
	function pips(invite: InviteItem, max: number): boolean[] {
		const came = arrived(invite).length;
		return Array.from({ length: Math.max(max, came) }, (_, index) => index < came);
	}

	const weekday = new Intl.DateTimeFormat('en', { weekday: 'short', timeZone: 'UTC' });
	const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' });

	const bars = $derived<Bar[]>(
		(data?.week.by_day ?? []).map((day) => ({
			label: weekday.format(new Date(`${day.day}T00:00:00Z`)),
			value: day.invites
		}))
	);
	const busiest = $derived(
		bars.reduce<Bar | null>((top, bar) => (top === null || bar.value > top.value ? bar : top), null)
	);

	// Limits

	let editing = $state(false);
	let form = $state<RelayLimits>({
		paused: false,
		max_sessions: 50,
		max_guests: 4,
		rate_kib: 1024,
		idle_secs: 60
	});

	function edit() {
		if (!data) return;
		form = { ...data.limits.current };
		editing = true;
	}

	async function saveLimits(event: SubmitEvent) {
		event.preventDefault();
		const next = { ...form, paused };
		const ok = await ask({
			title: 'Change the limits of the relay?',
			description: `${next.max_sessions} invites at once, ${plural(next.max_guests, 'friend')} per world, ${rateLimit(next.rate_kib)} per invite, ending ${next.idle_secs} s after the host went silent. They apply at once, to the invites open too; those over a lower limit keep their friends.`,
			confirmLabel: 'Save',
			run: () => invitesApi.setLimits(next)
		});
		if (ok) {
			editing = false;
			toast.success('The limits are saved.');
			await load();
		}
	}

	function resetForm() {
		if (data) form = { ...data.limits.defaults, paused };
	}
</script>

<svelte:head>
	<title>Friend invites · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Friend invites"
		mode="invites"
		subtitle="Worlds of Singleplayer opened with Invite friends. They run on the host's PC, the hub only relays."
	>
		{#snippet actions()}
			{#if data?.enabled}
				{#if paused}
					<Button variant="primary" onclick={() => setPaused(false)}>Resume invites</Button>
				{:else}
					<Button onclick={() => setPaused(true)}>Pause new invites</Button>
				{/if}
			{/if}
		{/snippet}
	</PageHeader>

	{#if error}
		<p class="error" role="alert">{error}</p>
	{/if}

	{#if data && !data.enabled}
		<Panel title="No relay on this hub">
			<p class="muted">
				This hub was started without <code>--relay-public</code>: players cannot open their world to
				friends, and the game answers that inviting is unavailable.
			</p>
		</Panel>
	{/if}

	{#if paused}
		<div class="paused" role="status">
			<Pill tone="warn">Paused</Pill>
			<span>New invites are refused. The invites open go on, and their friends can still join.</span>
		</div>
	{/if}

	<section class="how" aria-label="How it works">
		<div class="end-box">
			<div class="kicker">Host's PC</div>
			<div class="strong">The world and its server</div>
			<div class="small">Same integrated server as Singleplayer. Nothing listens on the internet.</div>
		</div>
		<div class="arrow" aria-hidden="true">
			<span>outbound UDP</span>
			<svg width="64" height="14" viewBox="0 0 64 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"
				><path d="M2 7h58"></path><path d="M54 2l6 5-6 5"></path></svg
			>
		</div>
		<div class="relay-box">
			<div class="kicker">The hub's relay{data?.address ? ` · ${data.address}` : ''}</div>
			<div class="strong">Copies packets from one to the other</div>
			<div class="small">Keeps nothing, simulates nothing. Costs bandwidth only.</div>
		</div>
		<div class="arrow" aria-hidden="true">
			<span>outbound UDP</span>
			<svg width="64" height="14" viewBox="0 0 64 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"
				><path d="M4 7h58"></path><path d="M10 2L4 7l6 5"></path></svg
			>
		</div>
		<div class="end-box">
			<div class="kicker">Friend's PC</div>
			<div class="strong">Joins with the code</div>
			<div class="small">Sees a normal server. No port to open on either side.</div>
		</div>
	</section>

	{#if data && limits}
		{@const tiles = data.tiles}
		{@const ceiling = Math.max(tiles.open, 1) * limits.rate_kib * 1024}
		{@const seats = limits.max_sessions * (1 + limits.max_guests)}
		<section class="tiles" aria-label="The relay now">
			<Stat
				label="Invites open"
				value={tiles.open}
				unit="of {tiles.max_sessions}"
				gauge={tiles.open / Math.max(tiles.max_sessions, 1)}
				gaugeColor="var(--mode-invites)"
				gaugeLabel="Invites open of the most"
				note={paused ? 'Paused: no new invite opens.' : 'One per account at most.'}
			/>
			<Stat
				label="Relayed now"
				value={mibPerSecond(tiles.rate_now)}
				unit="MiB/s"
				gauge={Math.min(tiles.rate_now / ceiling, 1)}
				gaugeColor="var(--mode-invites)"
				gaugeLabel="Rate of the open invites, of their caps together"
				note="Each invite is capped at {rateLimit(limits.rate_kib)}."
			/>
			<Stat
				label="Relayed today"
				value={binary(tiles.relayed_today)}
				note={tiles.peak_today
					? `Peak ${mibPerSecond(tiles.peak_today.rate)} MiB/s at ${clock.format(new Date(tiles.peak_today.at * 1000))}.`
					: 'Nothing relayed since midnight (UTC).'}
			/>
			<Stat
				label="Players through the relay"
				value={tiles.hosts + tiles.friends}
				unit="{plural(tiles.hosts, 'host')}, {plural(tiles.friends, 'friend')}"
				gauge={(tiles.hosts + tiles.friends) / Math.max(seats, 1)}
				gaugeColor="var(--mode-invites)"
				gaugeLabel="Players through the relay, of the most it takes"
				note="Hosts count: their own packets go out too."
			/>
		</section>

		<div class="columns">
			<div class="main">
				<Panel title="Open now" count={data.invites.length}>
					{#snippet footer()}
						An invite shows by its host: its code never shows here, since whoever has it can join.
						Ending an invite disconnects the friends; the host keeps playing alone.
					{/snippet}
					{#if data.invites.length === 0}
						<p class="muted">Nobody is inviting friends right now.</p>
					{:else}
						<Table label="Invites open now" minWidth={620}>
							<thead>
								<tr>
									<th scope="col">Host</th>
									<th scope="col">Friends</th>
									<th scope="col">Open for</th>
									<th scope="col">Traffic now</th>
									<th scope="col">Host heard</th>
									<th scope="col"><span class="visually-hidden">Actions</span></th>
								</tr>
							</thead>
							<tbody>
								{#each data.invites as invite (invite.host_id)}
									{@const came = arrived(invite).length}
									<tr>
										<th scope="row">
											<a class="host" href={resolve('/players/[id]', { id: invite.host_id })}>{invite.host}</a>
											<div class="sub">{friendsLine(invite)}</div>
										</th>
										<td>
											<span class="pips" role="img" aria-label="{came} of {limits.max_guests} friends">
												{#each pips(invite, limits.max_guests) as filled, index (index)}
													<span class="pip" class:filled></span>
												{/each}
											</span>
											{came} of {limits.max_guests}
										</td>
										<td>{duration(Math.max(0, Math.round(now - invite.opened_at)))}</td>
										<td class="mono-small">
											{mibPerSecond(invite.rate)} MiB/s
											{#if invite.throttled > 0}
												<div class="sub" title="Packets dropped over the cap of the invite">
													{plural(invite.throttled, 'packet')} over the cap
												</div>
											{/if}
										</td>
										<td>{invite.heard_at === null ? 'not yet' : sinceNow(invite.heard_at, now)}</td>
										<td class="actions">
											<Button variant="danger" size="sm" aria-label="End the invite of {invite.host}" onclick={() => end(invite)}
												>End</Button
											>
										</td>
									</tr>
								{/each}
							</tbody>
						</Table>
					{/if}
				</Panel>

				<Panel title="Last 7 days">
					{#snippet footer()}
						Totals only: the hub keeps when each invite opened and closed, how many friends came and its
						bytes, never who joined whom. Days in UTC.
					{/snippet}
					<Bars
						{bars}
						height={130}
						label={busiest && busiest.value > 0
							? `Invites closed per day over the last 7 days, most on ${busiest.label} with ${busiest.value}`
							: 'No invite closed over the last 7 days'}
					/>
					<p class="summary">
						{plural(data.week.invites, 'invite')} · {plural(data.week.friends, 'friend')} joined ·
						{data.week.median_secs === null ? 'no median yet' : `median ${duration(data.week.median_secs)}`} ·
						{binary(data.week.bytes)} relayed
					</p>
				</Panel>
			</div>

			<div class="side">
				<Panel title="Limits">
					{#snippet aside()}
						{#if !editing}<Button size="sm" onclick={edit}>Change</Button>{/if}
					{/snippet}
					{#snippet footer()}
						{#if data?.limits.updated_by && data.limits.updated_at !== null}
							Set by {data.limits.updated_by.replace(/^(admin|moderator):/, '')}
							<Time at={data.limits.updated_at} />. They apply without a restart.
						{:else}
							From the hub's start (<code>--relay-max-sessions</code> and the built-in values). Changed
							here, they apply without a restart.
						{/if}
					{/snippet}
					{#if editing}
						{@const bounds = data.limits.bounds}
						<form class="limits-form" onsubmit={saveLimits}>
							<label>
								<span>Invites at once</span>
								<input type="number" required min={bounds.max_sessions[0]} max={bounds.max_sessions[1]} step="1" bind:value={form.max_sessions} />
							</label>
							<label>
								<span>Friends per world</span>
								<input type="number" required min={bounds.max_guests[0]} max={bounds.max_guests[1]} step="1" bind:value={form.max_guests} />
							</label>
							<label>
								<span>Per invite, KiB/s</span>
								<input type="number" required min={bounds.rate_kib[0]} max={bounds.rate_kib[1]} step="64" bind:value={form.rate_kib} />
							</label>
							<label>
								<span>Ends without its host after, s</span>
								<input type="number" required min={bounds.idle_secs[0]} max={bounds.idle_secs[1]} step="1" bind:value={form.idle_secs} />
							</label>
							<div class="form-actions">
								<Button type="button" size="sm" onclick={resetForm}>Defaults</Button>
								<span class="grow"></span>
								<Button type="button" size="sm" onclick={() => (editing = false)}>Cancel</Button>
								<Button type="submit" size="sm" variant="primary">Save</Button>
							</div>
						</form>
					{:else}
						<dl class="limits">
							<div><dt>Relay</dt><dd>{data.enabled ? (paused ? 'paused' : 'on') : 'off'}</dd></div>
							<div><dt>Invites at once</dt><dd>{limits.max_sessions}</dd></div>
							<div><dt>Friends per world</dt><dd>{limits.max_guests}</dd></div>
							<div><dt>Per invite</dt><dd>{rateLimit(limits.rate_kib)}</dd></div>
							<div><dt>Ends without its host after</dt><dd>{limits.idle_secs} s</dd></div>
						</dl>
					{/if}
				</Panel>

				<Panel title="Refused">
					{#snippet footer()}
						Since the hub started, <Time at={data?.refused.since ?? null} />. An address is blocked for 10 min
						after 10 wrong codes: a burst here means someone is guessing codes.
					{/snippet}
					<div class="refused">
						<Stat tile={false} size="sm" label="wrong codes" value={data.refused.unknown_code} />
						<Stat tile={false} size="sm" label="addresses blocked" value={data.refused.rate_limited} />
						<Stat tile={false} size="sm" label="worlds full" value={data.refused.session_full} />
						<Stat tile={false} size="sm" label="relay full" value={data.refused.relay_full} />
						<Stat tile={false} size="sm" label="while paused" value={data.refused.paused} />
					</div>
				</Panel>

				<Panel title="What we never show">
					<p class="small">
						The packets cross the relay unencrypted. This page counts them and never opens them: no chat,
						no positions, no world data. Nor the codes of the invites, and in the history, never who
						joined whom.
					</p>
				</Panel>
			</div>
		</div>
	{:else if !error}
		<p class="muted">Loading…</p>
	{/if}
</div>

<style>
	.error {
		margin: 0;
		color: var(--danger);
	}
	.paused {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		padding: 10px 14px;
		border: 2px solid var(--warn-line);
		background: var(--warn-bg);
		color: var(--fg);
	}
	.how {
		display: flex;
		flex-wrap: wrap;
		align-items: stretch;
		border: 2px solid var(--line);
	}
	.end-box,
	.relay-box {
		flex: 1 1 220px;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 16px 18px;
	}
	.end-box {
		background: var(--mode-invites-bg);
	}
	.end-box .kicker {
		color: var(--mode-invites);
	}
	.relay-box {
		background: var(--mode-hub-bg);
	}
	.relay-box .kicker,
	.relay-box .small {
		color: var(--mode-hub-fg);
	}
	.kicker {
		font-size: 11px;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.strong {
		font-weight: 600;
		color: var(--fg-strong);
	}
	.small {
		font-size: 13px;
		color: var(--fg-2);
		margin: 0;
	}
	.arrow {
		flex: 0 0 auto;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 2px;
		padding: 12px 14px;
		background: var(--surface);
		font-family: var(--mono);
		font-size: 11px;
		color: var(--muted);
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		gap: 12px;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.main {
		flex: 3 1 560px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.side {
		flex: 2 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.host {
		font-weight: 600;
	}
	.sub {
		font-weight: 400;
		font-size: 12px;
		color: var(--muted);
	}
	.pips {
		display: inline-flex;
		gap: 3px;
		vertical-align: middle;
		margin-right: 8px;
	}
	.pip {
		width: 9px;
		height: 14px;
		background: var(--line);
	}
	.pip.filled {
		background: var(--mode-invites);
	}
	.summary {
		margin: 8px 0 0;
		font-size: 13px;
		color: var(--fg-2);
	}
	.limits {
		margin: 0;
		display: flex;
		flex-direction: column;
	}
	.limits div {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		min-height: 38px;
		border-bottom: 1px solid var(--line-soft);
	}
	.limits dt {
		color: var(--fg-2);
	}
	.limits dd {
		margin: 0;
		font-family: var(--mono);
		font-size: 13px;
	}
	.limits-form {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.limits-form label {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.limits-form label span {
		color: var(--fg-2);
	}
	.limits-form input {
		width: 7em;
		height: 32px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		font-family: var(--mono);
	}
	.form-actions {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.grow {
		flex: 1;
	}
	.refused {
		display: flex;
		flex-wrap: wrap;
		gap: 12px 26px;
	}
</style>
