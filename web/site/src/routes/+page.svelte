<script lang="ts">
	import { onMount } from 'svelte';
	import { count, fetchStatus, type Status } from '#lib/status.ts';

	const repo = 'https://github.com/rustcraft-dev/rustcraft';
	// The launcher's binaries, written by each nightly (tools/dev/nightly_release.py)
	const launcher = `${repo}/releases/download/nightly-builds/rustcraft-launcher`;
	const wiki = 'https://wiki.rustcraft.dev';
	// The account page of this site: logging in with the game's account, then its admin for staff.
	const account = '/account/';
	// The browser game, which Caddy serves beside this site, not SvelteKit: a link to it is
	// external, so that the browser loads it and the prerendering does not look for a route.
	const play = '/play/';
	// The hub caches its status for 30 s; reading it again each minute is plenty.
	const REFRESH_MS = 60_000;

	let menuOpen = $state(false);
	let status = $state<Status | null>(null);

	onMount(() => {
		let alive = true;
		const refresh = async () => {
			const fresh = await fetchStatus();
			// A later failure keeps what was shown rather than removing it under the reader.
			if (alive && (fresh || !status)) status = fresh;
		};
		refresh();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') refresh();
		}, REFRESH_MS);
		return () => {
			alive = false;
			clearInterval(timer);
		};
	});

	const lobby = $derived(status?.network.lobby);
	const pillState = $derived(
		!status
			? ''
			: status.network.lobby === 'open'
				? `${status.network.players} playing`
				: status.network.lobby
	);
	const serverLine = $derived(
		!status
			? ''
			: status.network.lobby === 'open'
				? `Lobby open · ${count(status.network.players, 'player', 'players')} · ${count(status.network.games, 'game', 'games')} running`
				: status.network.lobby === 'asleep'
					? 'Asleep, wakes up when you join'
					: 'Starting up, open in a moment'
	);
	// Link previews (Discord, Mastodon…) need absolute URLs.
	const site = 'https://rustcraft.dev';
	const description =
		'Rustcraft is an open-source block sandbox game written in Rust with Bevy. Generated worlds, survival, crafting and multiplayer.';

	const features = [
		{
			title: 'Generated worlds',
			text: 'Plains, forests, deserts, jungles, ice spikes and a dozen more biomes, with rivers, oceans, caves and villages. Four world types, from large biomes to archipelagos.'
		},
		{
			title: 'Survival and creative',
			text: 'Ten hearts, hunger, falls, fire and lava, and seven hostile creatures that come out in the dark. Or fly around in creative and build.'
		},
		{
			title: 'Crafting',
			text: 'Tools from wood to diamond, a furnace that keeps smelting while you are away, and a recipe book that fills the crafting grid for you.'
		},
		{
			title: 'Multiplayer',
			text: 'Run a dedicated server and play with friends. The server list shows who is online and how far away each server is.'
		},
		{
			title: 'Weather and time',
			text: 'Days and nights, rain and thunderstorms, the same for every player and kept in the save.'
		},
		{
			title: 'Open source',
			text: 'Written in Rust with the Bevy engine. Read the code, build it yourself, write server mods in Rust compiled to WebAssembly, or send a pull request.'
		}
	];
</script>

<svelte:head>
	<title>Rustcraft</title>
	<meta name="description" content={description} />
	<link rel="canonical" href="{site}/" />

	<meta property="og:type" content="website" />
	<meta property="og:site_name" content="Rustcraft" />
	<meta property="og:title" content="Rustcraft" />
	<meta property="og:description" content={description} />
	<meta property="og:url" content="{site}/" />
	<meta property="og:image" content="{site}/og.jpg" />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content="A forest and a desert in Rustcraft" />
	<meta name="twitter:card" content="summary_large_image" />
</svelte:head>

<svelte:window onkeydown={(event) => event.key === 'Escape' && (menuOpen = false)} />

<header class="bar">
	<div class="inner">
		<a class="brand" href="/">Rustcraft</a>
		<div class="end">
			<button
				class="menu-toggle"
				type="button"
				aria-expanded={menuOpen}
				aria-controls="main-nav"
				onclick={() => (menuOpen = !menuOpen)}
			>
				Menu
			</button>
			<nav id="main-nav" aria-label="Main" class:open={menuOpen}>
				<a href="#download" onclick={() => (menuOpen = false)}>Download</a>
				<a href={wiki}>Wiki</a>
				<a href="/code/">Code</a>
				<a href={repo}>GitHub</a>
			</nav>
			<span class="pill-slot" aria-live="polite"
				>{#if status}<span class="pill"
						><span class="dot {lobby}" aria-hidden="true"></span><span
							>Official server<span class="state">{` · ${pillState}`}</span></span
						></span
					>{/if}</span
			>
			<a class="login" href={account}>
				<svg
					viewBox="0 0 16 16"
					width="16"
					height="16"
					aria-hidden="true"
					fill="currentColor"
					shape-rendering="crispEdges"
				>
					<path
						d="M3 4h4v1h1v1h7v2h-1v2h-2V8h-1v2H9V9H8v1H7v1H3v-1H2V5h1zM4 6v3h2V6z"
						fill-rule="evenodd"
					/>
				</svg>
				login
			</a>
		</div>
	</div>
</header>

<main>
	<section class="hero">
		<img
			src="/images/world.webp"
			alt="A forest and a desert in Rustcraft, with a small wooden house in the foreground"
			width="1600"
			height="621"
		/>
		<div class="hero-text inner">
			<h1>Rustcraft</h1>
			<p>
				An open-source sandbox made of blocks. Explore generated worlds, get through the night, and
				build alone or with friends.
			</p>
			<div class="actions">
				<a class="button primary" href={play} rel="external">Play in your browser</a>
				<a class="button" href="{repo}/releases">Download for Windows and Linux</a>
				<a class="button" href={wiki}>Read the wiki</a>
				<a class="button" href={repo}>View the source</a>
			</div>
			<p class="needs">
				In the browser: multiplayer, in a browser with WebGPU (Chrome or Edge on a computer,
				Firefox on Windows, Safari 26 on a Mac).
			</p>
		</div>
	</section>

	{#if status}
		<section class="inner server" aria-label="The official server">
			<div>
				<h2 class="kicker"><span class="dot {lobby}" aria-hidden="true"></span>Official server</h2>
				<p>{serverLine}</p>
			</div>
			{#if status.season}
				<div>
					<h2 class="kicker">
						Season {status.season.number} · week {status.season.week} of {status.season.weeks}
					</h2>
					<p>{status.season.featured.name} is the game of the week, for double experience.</p>
				</div>
			{/if}
		</section>
	{/if}

	<section class="inner features" aria-labelledby="features-title">
		<h2 id="features-title">What's in the game</h2>
		<ul>
			{#each features as feature (feature.title)}
				<li>
					<h3>{feature.title}</h3>
					<p>{feature.text}</p>
				</li>
			{/each}
		</ul>
	</section>

	<section class="inner download" id="download" aria-labelledby="download-title">
		<h2 id="download-title">Download</h2>
		<div class="ways">
			<div>
				<h3>In your browser</h3>
				<p>
					Nothing to install: <a href={play} rel="external">play at rustcraft.dev/play</a>, in
					multiplayer, with your Rustcraft account.
				</p>
				<p>
					It needs WebGPU: Chrome or Edge on a computer, Firefox on Windows, or Safari 26 on a Mac.
				</p>
			</div>
			<div>
				<h3>Windows and Linux</h3>
				<p>
					Take the launcher, for <a href="{launcher}-windows-x86_64.exe">Windows</a> or
					<a href="{launcher}-linux-x86_64">Linux</a>: it installs the releases and the nightlies,
					keeps them up to date and side by side, and plays them in one click.
				</p>
				<p>
					Or get the archive for your system from the <a href="{repo}/releases">releases page</a>,
					extract it, and run the game from its <code>bin</code> folder.
				</p>
			</div>
			<div>
				<h3>From source</h3>
				<p>
					You need Rust, <code>just</code> and a few system libraries. The
					<a href="{repo}#how-to-build">build guide</a> lists them for Windows, Arch, Debian and Fedora.
				</p>
			</div>
		</div>
	</section>
</main>

<footer class="inner">
	<p>
		Rustcraft is free and open source. Textures from the
		<a href="https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit">Pixel Perfection</a> resource
		pack by XSSheep and Nova_Wostra.
	</p>
	<p>
		When few people are online, players controlled by AI may fill the games of the official server.
		They earn no reward and appear in no ranking.
	</p>
	<p>Not affiliated with Mojang or Microsoft. <a href={account}>login</a></p>
</footer>

<style>
	.inner {
		max-width: 1080px;
		margin: 0 auto;
		padding-left: max(20px, env(safe-area-inset-left, 0px));
		padding-right: max(20px, env(safe-area-inset-right, 0px));
		box-sizing: border-box;
	}

	.bar {
		position: absolute;
		inset: 0 0 auto;
		z-index: 1;
	}
	.bar .inner {
		position: relative;
		display: flex;
		justify-content: space-between;
		align-items: center;
		padding-block: 18px;
	}
	.brand {
		font-family: var(--display);
		font-weight: 700;
		font-size: 1.3rem;
		color: var(--fg);
		text-decoration: none;
	}
	nav {
		display: flex;
		gap: 22px;
	}
	nav a {
		color: var(--fg);
		text-decoration: none;
		font-weight: 500;
	}
	nav a:hover {
		color: var(--rust);
	}
	.end {
		position: relative;
		display: flex;
		align-items: center;
		gap: 22px;
	}
	.menu-toggle {
		display: none;
	}

	.pill {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		font-size: 0.9rem;
		white-space: nowrap;
		padding: 4px 12px;
		background: rgb(22 19 15 / 0.6);
		border: 1px solid var(--line);
		animation: appear 300ms ease-out;
	}
	.pill-slot:empty {
		display: none;
	}
	.dot {
		flex: none;
		width: 8px;
		height: 8px;
		background: var(--muted);
		box-shadow: 0 0 0 2px rgb(0 0 0 / 0.35);
	}
	.dot.open {
		background: #7ccf5a;
	}
	.dot.starting {
		background: #e8c14a;
	}

	.login {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		font-family: var(--display);
		font-weight: 500;
		font-size: 1rem;
		color: var(--fg);
		text-decoration: none;
		padding: 6px 14px;
		border: 2px solid var(--rust);
		background: rgb(22 19 15 / 0.6);
		box-shadow: 3px 3px 0 rgb(0 0 0 / 0.5);
		transition: transform 80ms;
	}
	.login svg {
		color: var(--rust);
	}
	.login:hover {
		transform: translate(-2px, -2px);
	}
	.login:active {
		transform: translate(2px, 2px);
		box-shadow: 1px 1px 0 rgb(0 0 0 / 0.5);
	}

	/* On narrower screens the pill gets a row of its own under the bar, so the login button
	   always fits; on phones the links go into a menu. */
	@media (max-width: 900px) {
		.bar .inner {
			flex-wrap: wrap;
			row-gap: 10px;
		}
		.brand {
			margin-right: auto;
		}
		.end {
			display: contents;
		}
		nav {
			margin-right: 22px;
		}
		.pill-slot {
			order: 3;
			flex-basis: 100%;
			display: flex;
			justify-content: flex-end;
		}
	}
	@media (max-width: 640px) {
		.brand {
			font-size: 1.15rem;
		}
		.menu-toggle {
			display: block;
			font: 500 0.95rem var(--body);
			color: var(--fg);
			background: rgb(22 19 15 / 0.6);
			border: 1px solid var(--line);
			padding: 5px 10px;
			cursor: pointer;
			order: 1;
		}
		.login {
			order: 2;
			margin-left: 10px;
			padding: 5px 10px;
		}
		nav {
			display: none;
			position: absolute;
			top: 62px;
			right: max(20px, env(safe-area-inset-right, 0px));
			flex-direction: column;
			gap: 0;
			margin-right: 0;
			min-width: 10rem;
			background: var(--surface);
			border: 1px solid var(--line);
			box-shadow: 4px 4px 0 rgb(0 0 0 / 0.5);
		}
		nav.open {
			display: flex;
		}
		nav a {
			padding: 10px 16px;
		}
		.pill {
			padding: 3px 8px;
			font-size: 0.85rem;
		}
		/* Only the dot and the name stay; the state is still read out. */
		.pill .state {
			position: absolute;
			width: 1px;
			height: 1px;
			overflow: hidden;
			clip-path: inset(50%);
			white-space: nowrap;
		}
	}
	@keyframes appear {
		from {
			opacity: 0;
		}
	}

	.hero {
		position: relative;
		display: grid;
		min-height: min(78vh, 720px);
		align-items: end;
		overflow: hidden;
	}
	.hero img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		image-rendering: pixelated;
	}
	.hero::after {
		content: '';
		position: absolute;
		inset: 0;
		background:
			linear-gradient(to bottom, rgb(22 19 15 / 0.55), transparent 22%),
			linear-gradient(to top, var(--bg) 4%, rgb(22 19 15 / 0.75) 38%, transparent 72%);
	}
	.hero-text {
		position: relative;
		z-index: 1;
		width: 100%;
		padding-block: 120px 56px;
		display: flex;
		flex-direction: column;
		gap: 18px;
	}
	h1 {
		font-family: var(--display);
		font-weight: 700;
		font-size: clamp(3.2rem, 11vw, 6.5rem);
		line-height: 0.95;
		margin: 0;
		letter-spacing: 0.01em;
		text-shadow: 0 4px 0 var(--rust-deep);
	}
	.hero p {
		margin: 0;
		max-width: 34rem;
		font-size: 1.2rem;
		text-wrap: balance;
	}
	.hero p.needs {
		max-width: 40rem;
		font-size: 0.92rem;
		color: var(--muted);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin-top: 6px;
	}
	.button {
		font-family: var(--display);
		font-weight: 500;
		font-size: 1.05rem;
		text-decoration: none;
		color: var(--fg);
		padding: 12px 20px;
		border: 2px solid var(--fg);
		background: rgb(22 19 15 / 0.6);
		box-shadow: 4px 4px 0 rgb(0 0 0 / 0.5);
		transition: transform 80ms;
	}
	.button.primary {
		background: var(--rust);
		border-color: var(--rust);
		color: #1a0e06;
	}
	.button:hover {
		transform: translate(-2px, -2px);
	}
	.button:active {
		transform: translate(2px, 2px);
		box-shadow: 1px 1px 0 rgb(0 0 0 / 0.5);
	}

	h2 {
		font-family: var(--display);
		font-weight: 700;
		font-size: 2rem;
		margin: 0 0 24px;
	}
	h3 {
		font-family: var(--display);
		font-weight: 500;
		font-size: 1.25rem;
		margin: 0 0 6px;
		color: var(--rust);
	}

	.server {
		display: grid;
		grid-auto-flow: column;
		grid-auto-columns: minmax(0, 1fr);
		gap: 16px;
		padding-block: 8px 0;
		animation: appear 300ms ease-out;
	}
	.server > div {
		background: var(--surface);
		border: 1px solid var(--line);
		border-top: 3px solid var(--rust);
		padding: 14px 18px;
		min-width: 0;
	}
	.server .kicker {
		display: flex;
		align-items: center;
		gap: 8px;
		font-weight: 500;
		font-size: 1.1rem;
		margin: 0 0 4px;
		color: var(--fg);
	}
	.server p {
		margin: 0;
		color: var(--muted);
	}
	@media (max-width: 640px) {
		.server {
			grid-auto-flow: row;
		}
	}

	.features {
		padding-block: 48px;
	}
	.features ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
		gap: 32px 40px;
	}
	.features p,
	.download p {
		margin: 0;
		color: var(--muted);
	}

	.download {
		padding-block: 48px 64px;
	}
	.ways {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
		gap: 16px;
	}
	.ways > div {
		background: var(--surface);
		border: 1px solid var(--line);
		padding: 20px 22px;
		display: flex;
		flex-direction: column;
		gap: 10px;
		min-width: 0;
	}
	code {
		font-family: var(--mono);
		font-size: 0.92em;
	}

	footer {
		border-top: 1px solid var(--line);
		padding-block: 28px 40px;
		color: var(--muted);
		font-size: 0.92rem;
	}
	footer p {
		margin: 0 0 4px;
	}

	@media (prefers-reduced-motion: reduce) {
		.button,
		.login {
			transition: none;
		}
		.pill,
		.server {
			animation: none;
		}
	}
</style>
