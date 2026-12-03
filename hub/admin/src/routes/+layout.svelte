<script lang="ts">
	import '@fontsource/pixelify-sans/600.css';
	import '@ui-sdk/core/web.css';
	import '../app.css';
	import { beforeNavigate, goto } from '$app/navigation';
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import {
		Toast,
		ToastClose,
		ToastDescription,
		ToastRegion,
		ToastTitle,
		toast
	} from '@ui-sdk/svelte/toast';
	import { api, ApiError, messageOf } from '#lib/api.ts';
	import ConfirmHost from '#lib/components/ConfirmHost.svelte';
	import Palette from '#lib/components/Palette.svelte';
	import TemporaryPassword from '#lib/components/TemporaryPassword.svelte';
	import { temporary } from '#lib/temporary.svelte.ts';
	import { isAdmin, session } from '#lib/session.svelte.ts';
	import { live } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const onLogin = $derived(page.route.id === '/login');
	/** Why /me failed: refused (403, the hub's message) or unreachable (anything else). */
	let failure = $state<{ refused: boolean; message: string } | null>(null);
	let attempt = $state(0);

	interface NavItem {
		href: string;
		label: string;
		match: (id: string) => boolean;
		keywords: string[];
		/** Not shown to a moderator, whom the hub refuses there. */
		adminOnly?: boolean;
	}

	const nav: { group: string; items: NavItem[] }[] = [
		{
			group: 'Overview',
			items: [
				{
					href: resolve('/'),
					label: 'Pulse',
					match: (id) => id === '/',
					keywords: ['overview', 'home', 'attention', 'feed']
				}
			]
		},
		{
			group: 'Game',
			items: [
				{
					href: resolve('/network'),
					label: 'Official server',
					match: (id) => id === '/network',
					keywords: ['network', 'lobby', 'games']
				},
				{
					href: resolve('/accounts'),
					label: 'Players',
					match: (id) => id.startsWith('/accounts'),
					keywords: ['accounts', 'users', 'roles', 'reports', 'mutes', 'moderation']
				},
				{
					href: resolve('/worlds'),
					label: 'Realms',
					match: (id) => id === '/worlds',
					keywords: ['worlds', 'realms'],
					adminOnly: true
				}
			]
		},
		{
			group: 'Project',
			items: [
				{
					href: resolve('/machine'),
					label: 'Machine',
					match: (id) => id === '/machine',
					keywords: ['deploy', 'update', 'roll back', 'logs', 'containers', 'disk', 'backups', 'ci'],
					adminOnly: true
				},
				{
					href: resolve('/performance'),
					label: 'Performance',
					match: (id) => id.startsWith('/performance'),
					keywords: ['performance', 'telemetry', 'fps', 'hitches', 'lag', 'gpu', 'ticks'],
					adminOnly: true
				},
				{
					href: resolve('/audit'),
					label: 'Log',
					match: (id) => id === '/audit',
					keywords: ['audit', 'history'],
					adminOnly: true
				}
			]
		}
	];

	/** The pages of the one logged in: a moderator's are fewer. */
	const shownNav = $derived(
		nav
			.map((section) => ({
				...section,
				items: section.items.filter((item) => !item.adminOnly || isAdmin())
			}))
			.filter((section) => section.items.length > 0)
	);

	useCommands('navigation', () => [
		...shownNav.flatMap(({ items }) =>
			items.map((item) => ({
				id: `go:${item.href}`,
				label: item.label,
				group: 'Go to',
				keywords: item.keywords,
				run: () => goto(item.href)
			}))
		),
		{ id: 'session:logout', label: 'Log out', group: 'Session', run: logout }
	]);

	// The live stream, while an admin is logged in.
	$effect(() => {
		if (onLogin || !session.me) return;
		live.start();
		return () => live.stop();
	});

	// Who is logged in, once per session of the page; a 401 sends to the login page.
	$effect(() => {
		void attempt;
		if (onLogin || session.me) return;
		failure = null;
		api.me().then(
			(me) => (session.me = me),
			(error) => {
				if (error instanceof ApiError && error.status === 403)
					failure = { refused: true, message: error.message };
				else if (!(error instanceof ApiError && error.status === 401))
					failure = { refused: false, message: messageOf(error) };
			}
		);
	});

	// Leaving while the hub resets a password would lose the only copy of the new one.
	// The login page always passes: it is where a lost session leads.
	beforeNavigate((navigation) => {
		if (temporary.resetting && navigation.to?.route.id !== '/login') navigation.cancel();
	});

	/** Leaves only once the hub has ended the session: a failed logout must not look done. */
	async function logout() {
		try {
			await api.logout();
		} catch (error) {
			// A 401 means there is no session left: as good as logged out.
			if (!(error instanceof ApiError && error.status === 401)) {
				toast.error('Not logged out', { description: messageOf(error) });
				return;
			}
		}
		session.me = null;
		failure = null;
		temporary.value = null;
		temporary.resetting = false;
		await goto(resolve('/login'), { replace: true });
	}
</script>

<svelte:head>
	<title>Rustcraft hub admin</title>
</svelte:head>

{#if onLogin}
	{@render children()}
{:else}
	<a class="skip" href="#main">Skip to content</a>
	<div class="shell">
		<aside class="side">
			<a class="brand" href={resolve('/')}>
				<img class="mark" src={asset('favicon.svg')} alt="" width="18" height="18" />
				<span class="name">Rustcraft hub</span>
				<span class="tag">admin</span>
			</a>
			<div class="search"><Palette /></div>
			<nav aria-label="Main">
				{#each shownNav as section (section.group)}
					<div class="section">
						<span class="section-label" aria-hidden="true">{section.group}</span>
						<ul aria-label={section.group}>
							{#each section.items as item (item.href)}
								<li>
									<a
										href={item.href}
										aria-current={page.route.id && item.match(page.route.id) ? 'page' : undefined}
										>{item.label}</a
									>
								</li>
							{/each}
						</ul>
					</div>
				{/each}
			</nav>
			<div class="who">
				{#if session.me}
					<span
						class="live"
						data-on={live.connected}
						title={live.connected ? 'Live: pages update by themselves' : 'Not live: reconnecting'}
						><span class="visually-hidden">{live.connected ? 'Live' : 'Not live'}</span></span
					>
					<span class="me" title="Logged in as {session.me.username}"
						><span class="visually-hidden">Logged in as </span>{session.me.username}</span
					>
				{/if}
				<Button onclick={logout}>Log out</Button>
			</div>
		</aside>

	<main id="main" tabindex="-1">
		{#if failure}
			<div class="page">
				<div class="card refused" role="alert">
					{#if failure.refused}
						<h1>No access</h1>
						<p>{failure.message}</p>
						<div><Button data-variant="solid" onclick={logout}>Log in again</Button></div>
					{:else}
						<h1>The hub did not answer</h1>
						<p>{failure.message}</p>
						<div><Button data-variant="solid" onclick={() => attempt++}>Retry</Button></div>
					{/if}
				</div>
			</div>
		{:else if session.me}
			{@render children()}
		{:else}
			<div class="page"><p class="muted" aria-live="polite">Loading…</p></div>
		{/if}
	</main>
	</div>
{/if}

<ConfirmHost />
{#if !onLogin}<TemporaryPassword />{/if}

<ToastRegion side="bottom" align="end">
	{#snippet children()}
		<Toast>
			<div class="stack-tight toast-text">
				<ToastTitle />
				<ToastDescription />
			</div>
			<ToastClose aria-label="Dismiss" />
		</Toast>
	{/snippet}
</ToastRegion>

<style>
	.skip {
		position: absolute;
		left: 8px;
		top: -40px;
		z-index: 100;
		padding: 6px 10px;
		border-radius: var(--radius);
		background: var(--accent);
		color: var(--accent-fg);
	}
	.skip:focus {
		top: 8px;
	}

	.shell {
		display: grid;
		grid-template-columns: 248px minmax(0, 1fr);
		min-height: 100dvh;
	}
	.side {
		position: sticky;
		top: 0;
		height: 100dvh;
		display: flex;
		flex-direction: column;
		gap: 16px;
		padding: 16px 12px;
		border-inline-end: 1px solid var(--line);
		background: var(--surface);
		overflow-x: hidden;
		overflow-y: auto;
	}
	.brand {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 0 6px;
		color: var(--fg);
		text-decoration: none;
		white-space: nowrap;
	}
	.mark {
		width: 18px;
		height: 18px;
	}
	.name {
		font-family: var(--display);
		font-weight: 600;
		font-size: 1.125rem;
		letter-spacing: 0.01em;
	}
	.tag {
		padding: 1px 6px;
		border-radius: 4px;
		background: var(--surface-2);
		color: var(--muted);
		font-size: 0.6875rem;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.06em;
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 14px;
		flex: 1;
	}
	.section-label {
		display: block;
		padding: 0 10px 4px;
		color: var(--faint);
		font-size: 0.6875rem;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.06em;
	}
	nav ul {
		display: flex;
		flex-direction: column;
		gap: 1px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	nav a {
		display: block;
		padding: 6px 10px;
		border-radius: 5px;
		color: var(--muted);
		font-weight: 500;
		white-space: nowrap;
		text-decoration: none;
	}
	nav a:hover {
		color: var(--fg);
		background: var(--surface-2);
	}
	nav a[aria-current='page'] {
		color: var(--fg);
		background: var(--surface-2);
		box-shadow: inset 2px 0 0 var(--accent);
	}
	.who {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 4px;
	}
	.me {
		flex: 1;
		min-width: 0;
		color: var(--muted);
		font-weight: 500;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.live {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--faint);
	}
	.live[data-on='true'] {
		background: var(--ok);
	}
	main {
		outline: none;
	}
	.refused {
		max-width: 480px;
	}
	.toast-text {
		flex: 1;
	}

	@media (max-width: 760px) {
		.shell {
			display: block;
		}
		.side {
			position: sticky;
			z-index: 20;
			height: auto;
			display: grid;
			grid-template-columns: auto 1fr auto;
			grid-template-areas:
				'brand search who'
				'nav nav nav';
			align-items: center;
			gap: 8px 12px;
			padding: 8px max(16px, env(safe-area-inset-left)) 0;
			border-inline-end: none;
			border-bottom: 1px solid var(--line);
			background: color-mix(in oklab, var(--surface) 92%, transparent);
			backdrop-filter: blur(8px);
			overflow: visible;
		}
		.brand {
			grid-area: brand;
			padding: 0;
		}
		.search {
			grid-area: search;
			min-width: 0;
		}
		.who {
			grid-area: who;
			padding: 0;
		}
		nav {
			grid-area: nav;
			flex-direction: row;
			gap: 2px;
			overflow-x: auto;
			margin: 0 -6px;
			padding-bottom: 6px;
		}
		nav ul {
			flex-direction: row;
		}
		.section-label {
			display: none;
		}
		nav a[aria-current='page'] {
			box-shadow: inset 0 -2px 0 var(--accent);
		}
		.me {
			display: none;
		}
	}
	@media (max-width: 430px) {
		.tag,
		.name {
			display: none;
		}
	}
</style>
