<script lang="ts">
	import '@fontsource/pixelify-sans/400.css';
	import '@fontsource/pixelify-sans/500.css';
	import '@fontsource/pixelify-sans/600.css';
	import '@fontsource/pixelify-sans/700.css';
	import '@fontsource/rubik/400.css';
	import '@fontsource/rubik/500.css';
	import '@fontsource/rubik/600.css';
	import '@ui-sdk/core/web.css';
	import '../app.css';
	import { beforeNavigate, goto } from '$app/navigation';
	import { resolve } from '$app/paths';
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
	import { api, ApiError, messageOf } from '#lib/api/index.ts';
	import ConfirmHost from '#lib/components/ConfirmHost.svelte';
	import Sidebar from '#lib/components/Sidebar.svelte';
	import TemporaryPassword from '#lib/components/TemporaryPassword.svelte';
	import { temporary } from '#lib/temporary.svelte.ts';
	import { navFor } from '#lib/nav.ts';
	import { isAdmin, session } from '#lib/session.svelte.ts';
	import { live } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const onLogin = $derived(page.route.id === '/login');
	/** Why /me failed: refused (403, the hub's message) or unreachable (anything else). */
	let failure = $state<{ refused: boolean; message: string } | null>(null);
	let attempt = $state(0);

	useCommands('navigation', () => [
		...navFor(isAdmin()).flatMap(({ pages }) =>
			pages.map((item) => ({
				id: `go:${item.id}`,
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
		{#if session.me}<Sidebar onlogout={logout} />{:else}<div class="side-placeholder"></div>{/if}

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
		background: var(--accent);
		color: var(--accent-fg);
	}
	.skip:focus {
		top: 8px;
	}

	.shell {
		display: grid;
		grid-template-columns: 232px minmax(0, 1fr);
		min-height: 100dvh;
	}
	.side-placeholder {
		background: var(--side);
		border-inline-end: 1px solid var(--surface-2);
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
		.side-placeholder {
			display: none;
		}
	}
</style>
