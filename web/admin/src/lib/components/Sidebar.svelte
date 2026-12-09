<!-- The sidebar: the brand, the search (Ctrl K), the pages in their four groups with their dots
     and badges, and at the foot whether the page is live, the hub's build and who is signed in.
     The pages are in src/lib/nav.ts; the badges' numbers are read here, from what the API
     already gives (the pulse, the inbox of reports, the presence, the invites), and stay empty
     when unknown. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, request, type Pulse } from '#lib/api/index.ts';
	import { perfApi } from '#lib/api/perf.ts';
	import { live, onTopics } from '#lib/live.svelte.ts';
	import { navFor, type NavBadge } from '#lib/nav.ts';
	import { isAdmin, session } from '#lib/session.svelte.ts';
	import { Button, ModeDot } from '#lib/ui/index.ts';
	import { invitesApi } from '#lib/api/invites.ts';
	import Palette from './Palette.svelte';

	let { onlogout }: { onlogout: () => void } = $props();

	const groups = $derived(navFor(isAdmin()));

	let pulse = $state<Pulse | null>(null);
	let openReports = $state<number | null>(null);
	let realmPlayers = $state<number | null>(null);
	let invitePlayers = $state<number | null>(null);
	/** Whether the build the hub runs is marked worse by the telemetry: an admin's only. */
	let perfWorse = $state(false);

	async function loadPulse() {
		try {
			pulse = await api.pulse();
		} catch {
			// The badges stay as they were: the page shown says what failed.
		}
	}
	async function loadReports() {
		try {
			const inbox = await api.inbox();
			openReports = inbox.cases.reduce((sum, item) => sum + item.reports.length, 0);
		} catch {
			openReports = null;
		}
	}
	async function loadRealms() {
		if (!isAdmin()) return;
		try {
			// the presence counts them as the realms' servers do, without measuring the disk
			const presence = await request<{ totals: { realm: number } }>('GET', '/presence');
			realmPlayers = presence.totals.realm;
		} catch {
			realmPlayers = null;
		}
	}

	/** The hosts and the friends that came, through the relay: an admin's only. */
	async function loadInvites() {
		if (!isAdmin()) return;
		try {
			const { tiles } = await invitesApi.invites();
			invitePlayers = tiles.hosts + tiles.friends;
		} catch {
			invitePlayers = null;
		}
	}

	/** The health of the build, read with the pulse: the telemetry tells no topic of its own. */
	async function loadPerf() {
		if (!isAdmin()) return;
		try {
			const health = await perfApi.health();
			perfWorse = health.build?.running === true && health.build.state === 'worse';
		} catch {
			perfWorse = false;
		}
	}

	onMount(() => {
		loadPulse();
		loadPerf();
		loadReports();
		loadRealms();
		loadInvites();
	});
	onTopics(['pulse', 'network', 'update'], loadPulse);
	onTopics(['pulse', 'update'], loadPerf);
	onTopics(['reports'], loadReports);
	onTopics(['realms'], loadRealms);
	onTopics(['invites'], loadInvites);

	/** What a badge shows, and whether it is an alert. Empty when there is nothing, or nothing known. */
	function badge(kind: NavBadge | undefined): { text: string; alert: boolean } | null {
		const shown = (count: number | null | undefined, alert = false) =>
			count ? { text: String(count), alert } : null;
		switch (kind) {
			case 'official':
				return shown(pulse?.network.players);
			case 'realms':
				return shown(realmPlayers);
			case 'moderation':
				return shown(openReports, true);
			case 'releases': {
				const hub = pulse?.hub;
				if (!hub) return null;
				const problems =
					(hub.ci?.state === 'failure' ? 1 : 0) +
					((hub.behind ?? 0) > 0 ? 1 : 0) +
					(hub.update?.state === 'failed' ? 1 : 0);
				return shown(problems, true);
			}
			case 'invites':
				return shown(invitePlayers);
			// an alert without a number: the build in service got worse
			case 'performance':
				return perfWorse ? { text: '!', alert: true } : null;
			default:
				return null;
		}
	}

	function short(sha: string): string {
		return /^[0-9a-f]{7,}$/i.test(sha) ? sha.slice(0, 7) : sha;
	}
</script>

<aside class="side">
	<a class="brand" href={resolve('/')}>
		<span class="name">Rustcraft</span>
		<span class="where">hub admin</span>
	</a>
	<div class="search"><Palette /></div>
	<nav aria-label="Admin">
		{#each groups as group (group.label)}
			<div class="group">
				<span class="group-label" aria-hidden="true">{group.label}</span>
				<ul aria-label={group.label}>
					{#each group.pages as item (item.id)}
						{@const count = badge(item.badge)}
						<li>
							<a
								href={item.href}
								aria-current={page.route.id && item.match(page.route.id) ? 'page' : undefined}
							>
								<ModeDot mode={item.mode} />
								<span class="label">{item.label}</span>
								{#if count}
									<span class="badge-count" data-alert={count.alert}
										>{count.text}<span class="visually-hidden"
											>{item.badge === 'moderation'
												? ' open reports'
												: item.badge === 'releases'
													? ' to look at'
													: item.badge === 'performance'
														? ': the build in service is worse'
														: ' players'}</span
										></span
									>
								{/if}
							</a>
						</li>
					{/each}
				</ul>
			</div>
		{/each}
	</nav>
	<div class="foot">
		<div class="live" data-on={live.connected}>
			<span class="live-dot" aria-hidden="true"></span>
			<span>{live.connected ? 'Live' : 'Reconnecting…'}</span>
		</div>
		{#if pulse}
			<div class="build">
				build {short(pulse.hub.commit)}{#if pulse.hub.behind === 0}&nbsp;= main{/if}
			</div>
		{/if}
		{#if session.me}
			<div class="who">
				<span class="me"
					>Signed in as <span class="name-me">{session.me.username}</span> · {session.me.role}</span
				>
				<Button size="sm" onclick={onlogout}>Log out</Button>
			</div>
		{/if}
	</div>
</aside>

<style>
	.side {
		position: sticky;
		top: 0;
		height: 100dvh;
		display: flex;
		flex-direction: column;
		gap: 20px;
		padding: 22px 14px 20px;
		border-inline-end: 1px solid var(--surface-2);
		background: var(--side);
		overflow-x: hidden;
		overflow-y: auto;
	}
	.brand {
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding: 0 10px;
		color: var(--fg);
		text-decoration: none;
	}
	.brand:hover {
		color: var(--fg-strong);
		text-decoration: none;
	}
	.name {
		font-family: var(--display);
		font-size: 1.5rem;
		font-weight: 600;
		letter-spacing: 0.02em;
		line-height: 1.1;
	}
	.where {
		font-family: var(--mono);
		font-size: 0.6875rem;
		color: var(--muted);
	}
	nav {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: 22px;
	}
	.group-label {
		display: block;
		padding: 0 10px 5px;
		font-family: var(--display);
		font-size: 0.6875rem;
		font-weight: 600;
		letter-spacing: 0.1em;
		text-transform: uppercase;
		color: var(--faint);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 3px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	nav a {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 36px;
		padding: 0 10px;
		color: var(--fg-2);
		text-decoration: none;
		white-space: nowrap;
	}
	nav a:hover {
		background: var(--surface-2);
		color: var(--fg-strong);
		text-decoration: none;
	}
	nav a[aria-current='page'] {
		background: var(--surface-2);
		color: var(--fg-strong);
		font-weight: 600;
	}
	.label {
		flex: 1 1 auto;
	}
	.badge-count {
		min-width: 20px;
		padding: 1px 6px;
		background: var(--surface-2);
		color: var(--fg-2);
		font-family: var(--mono);
		font-size: 0.6875rem;
		font-weight: 500;
		text-align: center;
	}
	nav a[aria-current='page'] .badge-count {
		background: var(--line-soft);
	}
	.badge-count[data-alert='true'],
	nav a[aria-current='page'] .badge-count[data-alert='true'] {
		background: var(--warn-bg);
		color: var(--warn);
	}
	.foot {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 12px 10px 0;
		border-top: 1px solid var(--line-soft);
		font-size: 0.75rem;
		color: var(--muted);
	}
	.live {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.live-dot {
		width: 8px;
		height: 8px;
		background: var(--faint);
	}
	.live[data-on='true'] .live-dot {
		background: var(--ok-dot);
	}
	.build {
		font-family: var(--mono);
		font-size: 0.6875rem;
	}
	.who {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 6px 8px;
	}
	.name-me {
		color: var(--fg);
	}

	@media (max-width: 760px) {
		.side {
			position: static;
			height: auto;
			display: grid;
			grid-template-columns: auto minmax(0, 1fr);
			grid-template-areas:
				'brand search'
				'nav nav'
				'foot foot';
			align-items: center;
			gap: 10px 12px;
			padding: 12px 16px 10px;
			border-inline-end: none;
			border-bottom: 1px solid var(--surface-2);
			overflow: visible;
		}
		.brand {
			grid-area: brand;
			padding: 0;
		}
		.name {
			font-size: 1.25rem;
		}
		.search {
			grid-area: search;
			min-width: 0;
		}
		nav {
			grid-area: nav;
			flex-direction: row;
			gap: 2px;
			overflow-x: auto;
			margin: 0 -16px;
			padding: 0 16px 4px;
		}
		.group {
			flex: none;
		}
		ul {
			flex-direction: row;
			gap: 2px;
		}
		.group-label {
			display: none;
		}
		.foot {
			grid-area: foot;
			flex-direction: row;
			flex-wrap: wrap;
			align-items: center;
			gap: 6px 14px;
			padding: 8px 0 0;
		}
		.who {
			flex: 1;
		}
		.build {
			display: none;
		}
	}
	@media (max-width: 430px) {
		.where {
			display: none;
		}
	}
</style>
