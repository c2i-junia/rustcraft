<script lang="ts">
	import { onMount } from 'svelte';
	import PageHead from '$ui/PageHead.svelte';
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
		if (!/^[A-Za-z0-9_]{3,20}$/.test(username.trim())) return 'Username: 3 to 20 letters, digits or _.';
		if ([...password].length < 10) return 'Password: at least 10 characters.';
		if (password !== confirmation) return 'The passwords differ.';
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
		if (!confirm(`Delete "${world.name}" from the cloud? Its backup goes with it.`)) return;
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
	<meta name="robots" content="noindex" />
</svelte:head>

<PageHead
	title="Your account"
	kicker="Rustcraft account"
	description="The same account as in the game: your profile, your worlds in the cloud and your friends."
/>

<div class="band">
	<main class="wrap inner">
		{#if loading}
			<p class="muted">Loading…</p>
		{:else if !account}
			<section class="panel login">
				<h2>{mode === 'login' ? 'Log in' : 'Create an account'}</h2>
				<p class="muted">
					{#if mode === 'login'}The same username and password as in the game.{:else}The same
						account as in the game: online play, friends, skin. Playing solo needs none.{/if}
				</p>
				<form onsubmit={submit}>
					<label>
						Username
						<input bind:value={username} autocomplete="username" required maxlength="32" />
					</label>
					<label>
						Password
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
							Confirm the password
							<input
								type="password"
								bind:value={confirmation}
								autocomplete="new-password"
								required
								maxlength="128"
							/>
						</label>
					{/if}
					<button class="btn primary" type="submit" disabled={busy}>
						{mode === 'login' ? 'Log in' : 'Create the account'}
					</button>
				</form>
				{#if error}<p class="error" role="alert">{error}</p>{/if}
				<p class="muted small switch">
					{#if mode === 'login'}
						No account? <button type="button" class="link" onclick={() => switchTo('create')}
							>Create one</button
						>
					{:else}
						Already have one? <button type="button" class="link" onclick={() => switchTo('login')}
							>Log in</button
						>
					{/if}
				</p>
			</section>
		{:else}
			{#if recoveryCode}
				<section class="panel recovery">
					<h2>Your recovery code</h2>
					<p class="muted">
						The only way back into your account if you forget your password. It is shown once: write
						it down.
					</p>
					<p class="code">{recoveryCode}</p>
					<button class="btn" type="button" onclick={() => (recoveryCode = '')}>I wrote it down</button>
				</section>
			{/if}
			<section class="panel profile">
				<div class="skin slot">
					<canvas bind:this={canvas} width="16" height="32" aria-label="Skin: {skin}"></canvas>
				</div>
				<div class="who">
					<h2>{account.username}</h2>
					<p class="muted">
						Joined {formatDate(account.created_at)}{#if account.roles.length}
							· {account.roles.join(', ')}{/if}
					</p>
					<p class="muted">Skin: {skin}</p>
					<ul class="stats" aria-label="On the official server">
						<li><span class="n">{account.played}</span> played</li>
						<li><span class="n">{account.wins}</span> won</li>
						<li><span class="n">{account.coins}</span> coins</li>
					</ul>
				</div>
				<div class="actions">
					{#if account.staff && account.admin_url}
						<a class="btn" href={account.admin_url}>Admin</a>
					{/if}
					<button class="btn" type="button" onclick={leave} disabled={busy}>Log out</button>
				</div>
			</section>

			{#if error}<p class="error" role="alert">{error}</p>{/if}

			<section class="panel">
				<h2>Worlds in the cloud</h2>
				{#if account.cloud.worlds.length === 0}
					<p class="muted">
						None. {#if account.cloud.can_upload}Turn a world's cloud on in the game, under
							Singleplayer.{:else}Keeping worlds in the cloud is for admins only for now.{/if}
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
									<button class="btn" type="button" onclick={() => download(world)}>Download</button>
									<button class="btn danger" type="button" onclick={() => remove(world)}>Delete</button>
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

			<section class="panel">
				<h2>Friends</h2>
				{#if account.friends.length === 0}
					<p class="muted">None yet.</p>
				{:else}
					<p>{account.friends.join(', ')}</p>
				{/if}
			</section>
		{/if}
	</main>
</div>

<style>
	.inner {
		display: grid;
		gap: 16px;
		max-width: 760px;
	}
	h2 {
		margin: 0 0 8px;
		font-size: 1.4rem;
	}
	.muted {
		color: var(--muted);
		margin: 4px 0;
	}
	.small {
		font-size: 0.9rem;
	}
	.error {
		margin: 12px 0 0;
		color: var(--red);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 14px;
		max-width: 340px;
		margin-top: 16px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		color: var(--muted);
		font-size: 0.92rem;
	}
	/* A text field of the game: a sunken slot */
	input {
		min-height: 44px;
		padding: 8px 12px;
		font: inherit;
		font-size: 1rem;
		color: var(--text);
		background: var(--slot);
		border: 0;
		border-radius: 0;
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	input:focus {
		outline: 2px solid var(--gold);
		outline-offset: 0;
	}
	button[type='submit'] {
		align-self: flex-start;
		margin-top: 4px;
	}
	.btn:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.danger {
		color: var(--red);
	}
	.link {
		padding: 0;
		font: inherit;
		color: var(--gold);
		background: none;
		border: none;
		text-decoration: underline;
		cursor: pointer;
	}
	.switch {
		margin-top: 16px;
	}
	.recovery {
		border-color: var(--gold-lo);
	}
	.code {
		margin: 12px 0 16px;
		padding: 12px 16px;
		font-family: var(--mono);
		font-size: 1.2rem;
		letter-spacing: 0.05em;
		color: var(--gold);
		background: var(--slot);
		user-select: all;
		overflow-wrap: anywhere;
	}
	.profile {
		display: flex;
		gap: 24px;
		align-items: center;
		flex-wrap: wrap;
	}
	.skin {
		width: 96px;
		height: 152px;
		flex: none;
	}
	canvas {
		width: 64px;
		height: 128px;
		image-rendering: pixelated;
	}
	.who {
		flex: 1;
		min-width: 200px;
	}
	.who h2 {
		font-size: 1.8rem;
	}
	.stats {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 20px;
		margin: 10px 0 0;
		padding: 0;
		list-style: none;
		color: var(--muted);
	}
	.stats .n {
		color: var(--gold);
		font-family: var(--display);
		font-size: 1.2rem;
	}
	.actions {
		display: flex;
		gap: 8px;
	}
	.worlds {
		list-style: none;
		padding: 0;
		margin: 0 0 8px;
	}
	.worlds li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
		padding: 12px 0;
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
