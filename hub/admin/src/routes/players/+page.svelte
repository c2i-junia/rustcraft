<script lang="ts">
	import { onDestroy } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input, InputClear, InputGroup } from '@ui-sdk/svelte/input';
	import {
		Pagination,
		PaginationEllipsis,
		PaginationItem,
		PaginationLink,
		PaginationList,
		PaginationNext,
		PaginationPrevious
	} from '@ui-sdk/svelte/pagination';
	import {
		api,
		messageOf,
		type AccountItem,
		type Case,
		type Present,
		type PresenceMode,
		type PlayersSummary,
		type Role
	} from '#lib/api/index.ts';
	import { playersApi } from '#lib/api/players.ts';
	import Time from '#lib/components/Time.svelte';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import { Chip, LinkButton, ModeDot, PageHeader, Panel, Stat, Table, type Mode } from '#lib/ui/index.ts';
	import { setQuery } from '#lib/url.ts';

	const PAGE_SIZE = 50;

	/** The filters of the list: what `show` or `status` the hub is asked for. */
	const FILTERS = [
		{ id: 'all', label: 'All' },
		{ id: 'online', label: 'Online' },
		{ id: 'staff', label: 'Staff' },
		{ id: 'muted', label: 'Muted' },
		{ id: 'suspended', label: 'Suspended' }
	] as const;
	type FilterId = (typeof FILTERS)[number]['id'];

	const q = $derived(page.url.searchParams.get('q') ?? '');
	const shown = $derived.by((): FilterId => {
		const given = page.url.searchParams.get('show');
		return FILTERS.some((item) => item.id === given) ? (given as FilterId) : 'all';
	});
	const pageNumber = $derived(Math.max(1, Math.floor(Number(page.url.searchParams.get('page'))) || 1));

	// svelte-ignore state_referenced_locally
	let search = $state(q);
	let accounts = $state<AccountItem[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let summary = $state<PlayersSummary | null>(null);
	let where = $state<Map<string, Present>>(new Map());
	let topCase = $state<Case | null>(null);

	// Each change of the query loads its page; a slower answer to an older query is dropped.
	let latest = 0;
	/** Bumped when something changes on the hub, to read the page again. */
	let refresh = $state(0);
	onTopics(['accounts', 'reports', 'network', 'realms', 'invites', 'pulse'], () => refresh++);
	$effect(() => {
		void refresh;
		const query = {
			q,
			show: shown === 'online' || shown === 'staff' || shown === 'muted' ? shown : undefined,
			status: shown === 'suspended' ? 'suspended' : undefined,
			offset: (pageNumber - 1) * PAGE_SIZE,
			limit: PAGE_SIZE
		};
		const ticket = ++latest;
		loading = true;
		api.accounts(query).then(
			(result) => {
				if (ticket !== latest) return;
				accounts = result.accounts;
				total = result.total;
				error = null;
				loading = false;
			},
			(failure) => {
				if (ticket !== latest) return;
				error = messageOf(failure);
				loading = false;
			}
		);
	});

	// The tiles, who is where, and the first case of the inbox: each is a plus, the list shows
	// without them.
	$effect(() => {
		void refresh;
		playersApi.summary().then(
			(next) => (summary = next),
			() => {}
		);
		playersApi.presence().then(
			(next) => (where = new Map(next.players.map((present) => [present.account_id, present]))),
			() => {}
		);
		api.inbox().then(
			(inbox) => (topCase = inbox.cases[0] ?? null),
			() => {}
		);
	});
	// The presence has no topic of its own: it is read again every 30 s.
	$effect(() => {
		const timer = setInterval(() => refresh++, 30_000);
		return () => clearInterval(timer);
	});

	let timer: ReturnType<typeof setTimeout> | undefined;
	// A search typed just before leaving must not land in the next page's URL.
	onDestroy(() => clearTimeout(timer));
	function typed(value: string) {
		clearTimeout(timer);
		timer = setTimeout(() => setQuery({ q: value.trim(), page: null }), 250);
	}

	function pick(id: FilterId) {
		setQuery({ show: id === 'all' ? null : id, page: null });
	}

	const first = $derived(total === 0 ? 0 : (pageNumber - 1) * PAGE_SIZE + 1);
	const last = $derived(Math.min(pageNumber * PAGE_SIZE, total));

	const modeOf: Record<PresenceMode, Mode> = {
		official: 'official',
		realm: 'realms',
		invite_host: 'invites',
		invite_guest: 'invites'
	};

	const month = new Intl.DateTimeFormat('en', { month: 'short', year: 'numeric' });
	function since(created: number): string {
		const days = (Date.now() / 1000 - created) / 86400;
		if (days < 1) return 'since today';
		if (days < 2) return 'since yesterday';
		return `since ${month.format(new Date(created * 1000))}`;
	}

	const roleName: Record<Role, string> = {
		admin: 'Admin',
		moderator: 'Moderator',
		host: 'Realm creator'
	};
	const roleOrder: Role[] = ['admin', 'moderator', 'host'];
	function rights(account: AccountItem): string {
		const names = roleOrder.filter((role) => account.roles.includes(role)).map((role) => roleName[role]);
		return names.length ? names.join(' · ') : 'none';
	}

	function realms(account: AccountItem): string {
		if (account.roles.includes('host')) return `${account.realms_owned} of ${account.realm_quota}`;
		return String(account.realms_owned);
	}

	function old(account: AccountItem): boolean {
		const protocol = account.game?.protocol;
		return (
			protocol !== null &&
			protocol !== undefined &&
			summary !== null &&
			protocol < summary.versions.current
		);
	}

	function count(id: FilterId): number | undefined {
		return summary?.filters[id];
	}

	/** "5 on the official server, 2 in realms, 5 with friends". */
	const onlineNote = $derived.by(() => {
		if (!summary) return '';
		const online = summary.online;
		const parts = [`${online.official} on the official server`, `${online.realm} in realms`];
		if (online.invite_host !== null && online.invite_guest !== null)
			parts.push(`${online.invite_host + online.invite_guest} with friends`);
		return parts.join(', ');
	});

	const versionNote = $derived.by(() => {
		if (!summary) return '';
		const { old, unknown, seen_days } = summary.versions;
		const lead = old > 0 ? 'Cannot join the official server until updated' : 'Every game seen is up to date';
		const tail = unknown > 0 ? ` · ${unknown} too old to tell` : '';
		return `${lead}. Games used in the last ${seen_days} days${tail}.`;
	});
</script>

<svelte:head>
	<title>Players · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Players"
		eyebrow="People"
		subtitle="Every Rustcraft account, and where each player is right now."
	>
		{#snippet actions()}
			<form class="find" role="search" onsubmit={(event) => event.preventDefault()}>
				<Field>
					<FieldLabel>Find a player</FieldLabel>
					<InputGroup>
						<Input
							type="search"
							bind:value={search}
							onValueChange={typed}
							placeholder="Username"
							autocomplete="off"
							spellcheck={false}
							maxlength={64}
						/>
						<InputClear aria-label="Clear the search" />
					</InputGroup>
				</Field>
			</form>
		{/snippet}
	</PageHeader>

	{#if summary}
		<section class="tiles" aria-label="Summary">
			<Stat
				label="Accounts"
				value={summary.accounts.total}
				note="{summary.accounts.new_week} new this week · {summary.accounts.suspended} suspended{summary
					.accounts.deleted
					? ` · ${summary.accounts.deleted} deleted`
					: ''}"
			/>
			<Stat label="Online now" value={summary.online.total} note={onlineNote} />
			<Stat
				label="Open reports"
				value={summary.reports.open}
				note={summary.reports.open
					? `About ${plural(summary.reports.players, 'player')}`
					: 'Nothing waits for a moderator.'}
			/>
			<Stat label="On an old game version" value={summary.versions.old} note={versionNote} />
		</section>
	{/if}

	<div class="split">
		<Panel title="Accounts" flush class="list">
			{#snippet aside()}
				<div class="chips" role="group" aria-label="Show">
					{#each FILTERS as item (item.id)}
						<Chip
							pressed={shown === item.id}
							color="var(--info-dot)"
							count={count(item.id)}
							onclick={() => pick(item.id)}>{item.label}</Chip
						>
					{/each}
				</div>
			{/snippet}

			{#if error}
				<p class="empty form-error" role="alert">{error}</p>
			{:else if !loading && accounts.length === 0}
				<p class="empty">No account matches.</p>
			{:else}
				<Table label="Accounts" minWidth={720}>
					<thead>
						<tr>
							<th scope="col">Player</th>
							<th scope="col">Where now</th>
							<th scope="col">Rights</th>
							<th scope="col" class="num">Realms</th>
							<th scope="col">Status</th>
							<th scope="col">Game</th>
						</tr>
					</thead>
					<tbody aria-busy={loading}>
						{#each accounts as account (account.id)}
							{@const here = where.get(account.id)}
							<tr>
								<th scope="row">
									<a class="name" href={resolve('/players/[id]', { id: account.id })}>{account.username}</a>
									<span class="since">{since(account.created_at)}</span>
								</th>
								<td>
									{#if here}
										<span class="where"><ModeDot mode={modeOf[here.mode]} />{here.place}</span>
									{:else}
										<span class="where off"
											><ModeDot />Offline{#if account.game}, seen <Time at={account.game.seen_at} />{/if}</span
										>
									{/if}
								</td>
								<td class:muted={account.roles.length === 0}>{rights(account)}</td>
								<td class="num">{realms(account)}</td>
								<td>
									{#if account.status !== 'active'}
										<span class="alert" title={account.status_reason ?? undefined}
											>{account.status === 'suspended' ? 'Suspended' : 'Deleted'}</span
										>
									{:else if account.muted}
										<span class="alert">Muted</span>
									{:else}
										<span class="muted">Active</span>
									{/if}
								</td>
								<td class="mono-small" class:alert={old(account)}>
									{#if !account.game}—{:else if account.game.protocol === null}unknown{:else}{account.game
											.protocol}{#if old(account)}<span class="visually-hidden"> (old)</span>{/if}{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</Table>
			{/if}

			<footer class="table-foot">
				<span aria-live="polite">
					{#if loading}Loading…{:else if total > 0}{first}–{last} of {total}, online first{:else}0 accounts{/if}
				</span>
				{#if total > PAGE_SIZE}
					<Pagination
						aria-label="Pages of accounts"
						page={pageNumber}
						{total}
						pageSize={PAGE_SIZE}
						onPageChange={(next) => setQuery({ page: next === 1 ? null : next })}
					>
						<PaginationList>
							{#snippet children({ items })}
								<PaginationItem>
									<PaginationPrevious aria-label="Previous page">‹</PaginationPrevious>
								</PaginationItem>
								{#each items as item (item)}
									<PaginationItem>
										{#if typeof item === 'number'}
											<PaginationLink page={item} />
										{:else}
											<PaginationEllipsis />
										{/if}
									</PaginationItem>
								{/each}
								<PaginationItem>
									<PaginationNext aria-label="Next page">›</PaginationNext>
								</PaginationItem>
							{/snippet}
						</PaginationList>
					</Pagination>
				{/if}
			</footer>
		</Panel>

		<div class="side">
			<Panel title="Moderation inbox" count={summary ? plural(summary.reports.open, 'open report') : undefined}>
				{#if topCase}
					<div class="case">
						<div class="case-head">
							<a href={resolve('/players/[id]', { id: topCase.reported.id })}>{topCase.reported.username}</a>
							<span class="muted"
								>{plural(topCase.reports.length, 'report')}, {plural(topCase.reporters, 'player')}</span
							>
						</div>
						<p class="reasons">
							{topCase.reports
								.slice(0, 3)
								.map((report) => `“${report.reason}”`)
								.join(' · ')}
						</p>
					</div>
				{:else if summary}
					<p class="muted">No report waits.</p>
				{/if}
				<div><LinkButton size="sm" href={resolve('/moderation')}>Open the inbox</LinkButton></div>
				{#snippet footer()}
					Reports only come from the official server. Realms and friend invites are private: their
					owner deals with them.
				{/snippet}
			</Panel>

			{#if summary}
				<Panel title="Staff and rights">
					<dl class="roles">
						<div>
							<dt>Admin</dt>
							<dd>{summary.staff.admins.join(', ') || 'nobody'}</dd>
							<dd class="can">Everything, including the machine and deployments.</dd>
						</div>
						<div>
							<dt>Moderator</dt>
							<dd>{summary.staff.moderators.join(', ') || 'nobody'}</dd>
							<dd class="can">The map, the official server and the players. No machine, no rights.</dd>
						</div>
						<div>
							<dt>Realm creator</dt>
							<dd>
								{plural(summary.staff.hosts, 'player')}, {summary.staff.realms_used} of {summary.staff
									.realms_quota} realms used
							</dd>
							<dd class="can">May create realms, up to a quota each.</dd>
						</div>
					</dl>
					{#if isAdmin()}<div><LinkButton size="sm" href={resolve('/staff')}>Staff and rights</LinkButton></div>{/if}
					{#snippet footer()}Inviting friends needs no right: any account can.{/snippet}
				</Panel>

				<Panel title="At the door, 24 h">
					<div class="door">
						<Stat tile={false} size="sm" label="Sign-ups" value={summary.door.signups} />
						<Stat tile={false} size="sm" label="Failed logins" value={summary.door.failed_logins} />
						<Stat tile={false} size="sm" label="Addresses refused now" value={summary.door.limited_now} />
					</div>
					{#snippet footer()}
						The hub keeps no history of the addresses it refused: the last number is now, not over the
						day.
					{/snippet}
				</Panel>
			{/if}
		</div>
	</div>
</div>

<style>
	.find {
		min-width: min(260px, 100%);
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 200px), 1fr));
		gap: 12px;
	}
	.split {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.split > :global(.list) {
		flex: 3 1 620px;
	}
	.side {
		flex: 1 1 300px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.name {
		color: var(--fg);
		font-weight: 600;
	}
	.since {
		display: block;
		font-size: 0.75rem;
		font-weight: 400;
		color: var(--muted);
	}
	.where {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.where.off,
	.muted {
		color: var(--muted);
	}
	.alert {
		color: var(--warn);
	}
	.case {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 10px 12px;
		background: var(--surface-2);
	}
	.case-head {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 8px;
	}
	.case-head a {
		font-weight: 600;
	}
	.reasons {
		font-size: 0.8125rem;
		color: var(--fg-2);
		overflow-wrap: anywhere;
	}
	.roles {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin: 0;
	}
	.roles dt {
		font-weight: 600;
	}
	.roles dd {
		margin: 0;
		color: var(--fg-2);
	}
	.roles dd.can {
		font-size: 0.75rem;
		color: var(--muted);
	}
	.door {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 12px;
	}
</style>
