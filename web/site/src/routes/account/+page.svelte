<script lang="ts">
	import { onMount } from 'svelte';
	import {
		deleteWorld,
		downloadWorld,
		fetchAccount,
		formatDate,
		formatSize,
		HubError,
		logIn,
		logOut,
		signUp,
		type AccountPage,
		type CloudWorld
	} from '#lib/account.ts';

	// The skins of the game (`assets/graphics/skins`), copied to `static/skins`.
	const SKINS = [
		'Wanderer',
		'Miner',
		'Gardener',
		'Sailor',
		'Scholar',
		'Ranger',
		'Smith',
		'Baker',
		'Guard',
		'Courier',
		'Healer',
		'Fisher'
	];

	let account = $state<AccountPage | null>(null);
	let loading = $state(true);
	let error = $state('');
	let username = $state('');
	let password = $state('');
	let confirmation = $state('');
	let mode = $state<'login' | 'create'>('login');
	let recoveryCode = $state('');
	let busy = $state(false);
	let canvas = $state<HTMLCanvasElement | null>(null);

	const skin = $derived(
		account?.skin && SKINS.includes(account.skin) ? account.skin : SKINS[0]
	);

	async function load() {
		try {
			account = await fetchAccount();
			error = '';
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			loading = false;
		}
	}

	onMount(load);

	// The rules of the hub (`hub/src/password.rs`), said before it is asked: it checks them again.
	function check(): string {
		if (mode === 'login') return '';
		if (!/^[A-Za-z0-9_]{3,20}$/.test(username.trim())) return 'username: 3 to 20 letters, digits or _';
		if ([...password].length < 10) return 'password: at least 10 characters';
		if (password !== confirmation) return 'the passwords differ';
		return '';
	}

	function switchTo(next: 'login' | 'create') {
		mode = next;
		error = '';
		confirmation = '';
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		error = check();
		if (error) return;
		busy = true;
		try {
			if (mode === 'create') {
				recoveryCode = await signUp(username.trim(), password);
			} else {
				await logIn(username.trim(), password);
			}
			password = '';
			confirmation = '';
			await load();
		} catch (e) {
			error = e instanceof HubError ? e.message : String(e);
		} finally {
			busy = false;
		}
	}

	async function leave() {
		busy = true;
		try {
			await logOut();
		} catch {
			// the cookie is gone either way once it expires
		}
		account = null;
		busy = false;
	}

	async function download(world: CloudWorld) {
		error = '';
		try {
			await downloadWorld(world);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	async function remove(world: CloudWorld) {
		if (!confirm(`delete "${world.name}" from the cloud? its backup goes with it.`)) return;
		error = '';
		try {
			await deleteWorld(world.id);
			await load();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	// The front of the skin, from its 64x64 layout: head, body, arms and legs.
	$effect(() => {
		if (!canvas) return;
		const context = canvas.getContext('2d');
		if (!context) return;
		const image = new Image();
		image.onload = () => {
			context.imageSmoothingEnabled = false;
			context.clearRect(0, 0, 16, 32);
			const parts: [number, number, number, number, number, number][] = [
				[8, 8, 8, 8, 4, 0], // head
				[40, 8, 8, 8, 4, 0], // hat
				[20, 20, 8, 12, 4, 8], // body
				[44, 20, 4, 12, 0, 8], // right arm
				[36, 52, 4, 12, 12, 8], // left arm
				[4, 20, 4, 12, 4, 20], // right leg
				[20, 52, 4, 12, 8, 20] // left leg
			];
			for (const [sx, sy, w, h, dx, dy] of parts) {
				context.drawImage(image, sx, sy, w, h, dx, dy, w, h);
			}
		};
		image.src = `/skins/${skin}.png`;
	});
</script>

<svelte:head>
	<title>account · rustcraft</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<main class="inner">
	<p class="back"><a href="/">rustcraft</a></p>

	{#if loading}
		<p class="muted">loading…</p>
	{:else if !account}
		<section class="card login">
			<h1>{mode === 'login' ? 'login' : 'create an account'}</h1>
			<p class="muted">
				{#if mode === 'login'}the same username and password as in the game.{:else}the same
					account as in the game: online play, friends, skin. solo needs none.{/if}
			</p>
			<form onsubmit={submit}>
				<label>
					username
					<input bind:value={username} autocomplete="username" required maxlength="32" />
				</label>
				<label>
					password
					<input
						type="password"
						bind:value={password}
						autocomplete={mode === 'login' ? 'current-password' : 'new-password'}
						required
						maxlength="128"
					/>
				</label>
				{#if mode === 'create'}
					<label>
						confirm password
						<input
							type="password"
							bind:value={confirmation}
							autocomplete="new-password"
							required
							maxlength="128"
						/>
					</label>
				{/if}
				<button type="submit" disabled={busy}>
					{mode === 'login' ? 'log in' : 'create account'}
				</button>
			</form>
			{#if error}<p class="error" role="alert">{error}</p>{/if}
			<p class="muted small switch">
				{#if mode === 'login'}
					no account? <button type="button" class="link" onclick={() => switchTo('create')}
						>create one</button
					>
				{:else}
					already have one? <button type="button" class="link" onclick={() => switchTo('login')}
						>log in</button
					>
				{/if}
			</p>
		</section>
	{:else}
		{#if recoveryCode}
			<section class="card">
				<h2>your recovery code</h2>
				<p class="muted">
					the only way back into your account if you forget your password. shown once: write it
					down.
				</p>
				<p class="code">{recoveryCode}</p>
				<button type="button" onclick={() => (recoveryCode = '')}>i wrote it down</button>
			</section>
		{/if}
		<section class="card profile">
			<canvas bind:this={canvas} width="16" height="32" aria-label="skin: {skin}"></canvas>
			<div>
				<h1>{account.username}</h1>
				<p class="muted">
					joined {formatDate(account.created_at)}{#if account.roles.length}
						· {account.roles.join(', ')}{/if}
				</p>
				<p class="muted">skin: {skin.toLowerCase()}</p>
				<p class="muted">
					official server: {account.played} played · {account.wins} won · {account.coins} coins
				</p>
			</div>
			<div class="actions">
				{#if account.staff && account.admin_url}
					<a class="button" href={account.admin_url}>admin</a>
				{/if}
				<button type="button" onclick={leave} disabled={busy}>log out</button>
			</div>
		</section>

		{#if error}<p class="error" role="alert">{error}</p>{/if}

		<section class="card">
			<h2>worlds in the cloud</h2>
			{#if account.cloud.worlds.length === 0}
				<p class="muted">
					none. {#if account.cloud.can_upload}turn a world's cloud on in the game, under
						singleplayer.{:else}keeping worlds in the cloud is for admins only for now.{/if}
				</p>
			{:else}
				<ul class="worlds">
					{#each account.cloud.worlds as world (world.id)}
						<li>
							<div>
								<strong>{world.name}</strong>
								<span class="muted">
									{formatSize(world.size)} · {formatDate(world.uploaded_at)}{#if world.device}
										· {world.device}{/if}</span
								>
							</div>
							<div class="row-actions">
								<button type="button" onclick={() => download(world)}>download</button>
								<button type="button" class="danger" onclick={() => remove(world)}>delete</button>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
			<p class="muted small">
				{formatSize(account.cloud.limits.used_bytes)} of {formatSize(
					account.cloud.limits.max_total_bytes
				)} used, backups included.
			</p>
		</section>

		<section class="card">
			<h2>friends</h2>
			{#if account.friends.length === 0}
				<p class="muted">none yet.</p>
			{:else}
				<p>{account.friends.join(', ')}</p>
			{/if}
		</section>
	{/if}
</main>

<style>
	.inner {
		max-width: 720px;
		margin: 0 auto;
		padding: 24px max(16px, env(safe-area-inset-left, 0px)) 48px;
	}
	.back a {
		font-family: var(--display);
		color: var(--fg);
		text-decoration: none;
	}
	h1,
	h2 {
		font-family: var(--display);
		font-weight: 500;
		margin: 0 0 8px;
	}
	h1 {
		font-size: 1.6rem;
	}
	h2 {
		font-size: 1.15rem;
	}
	.card {
		background: var(--surface);
		border: 1px solid var(--line);
		padding: 20px;
		margin-bottom: 16px;
	}
	.muted {
		color: var(--muted);
		margin: 4px 0;
	}
	.small {
		font-size: 0.9rem;
	}
	.error {
		color: #e86a5a;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		max-width: 320px;
		margin-top: 12px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 4px;
		color: var(--muted);
	}
	input {
		font: inherit;
		color: var(--fg);
		background: var(--bg);
		border: 1px solid var(--line);
		padding: 8px 10px;
	}
	button,
	.button {
		font: 500 1rem var(--body);
		color: var(--fg);
		background: var(--bg);
		border: 1px solid var(--line);
		padding: 6px 14px;
		cursor: pointer;
		text-decoration: none;
	}
	button[type='submit'] {
		border-color: var(--rust);
		align-self: flex-start;
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.danger {
		color: #e86a5a;
	}
	.link {
		border: none;
		background: none;
		padding: 0;
		color: var(--fg);
		text-decoration: underline;
	}
	.switch {
		margin-top: 12px;
	}
	.code {
		font-family: var(--mono, monospace);
		font-size: 1.2rem;
		letter-spacing: 0.05em;
		user-select: all;
	}
	.profile {
		display: flex;
		gap: 20px;
		align-items: center;
		flex-wrap: wrap;
	}
	.profile > div:nth-child(2) {
		flex: 1;
		min-width: 200px;
	}
	canvas {
		width: 64px;
		height: 128px;
		image-rendering: pixelated;
		background: var(--bg);
		border: 1px solid var(--line);
	}
	.actions {
		display: flex;
		gap: 8px;
	}
	.worlds {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.worlds li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
		padding: 10px 0;
		border-top: 1px solid var(--line);
	}
	.worlds li > div:first-child {
		display: flex;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.row-actions {
		display: flex;
		gap: 8px;
	}
</style>
