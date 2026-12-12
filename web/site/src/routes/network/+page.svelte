<script lang="ts">
	import { onMount } from 'svelte';
	import { fetchStatus, type Status } from '$ui/status.ts';
	import Panorama from '#lib/components/Panorama.svelte';
	import { colourOf, guideOf } from '#lib/network.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const description =
		'The official server of Rustcraft: a lobby over the clouds, Le Brasier, and its mini-games, played with your Rustcraft account.';

	let status = $state<Status | null>(null);
	let reached = $state(false);

	onMount(() => {
		let alive = true;
		const refresh = async () => {
			const fresh = await fetchStatus();
			if (!alive) return;
			reached = true;
			if (fresh) status = fresh;
		};
		refresh();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') refresh();
		}, 60_000);
		return () => {
			alive = false;
			clearInterval(timer);
		};
	});

	const featured = $derived(status?.season?.featured.id ?? '');
	const lobbyLabel = $derived(
		!status
			? ''
			: { open: 'Open', starting: 'Starting', asleep: 'Asleep' }[status.network.lobby]
	);
</script>

<svelte:head>
	<title>The official network – Rustcraft</title>
	<meta name="description" content={description} />
	<meta property="og:title" content="The official network – Rustcraft" />
	<meta property="og:description" content={description} />
	<meta property="og:site_name" content="Rustcraft" />
</svelte:head>

<section class="hero">
	<Panorama place="lobby" seconds={200} />
	<div class="shade" aria-hidden="true"></div>
	<div class="wrap">
		<p class="kicker">The official network</p>
		<h1>{data.games.length} games, one lobby</h1>
		<p class="lead">{description}</p>
		<div class="row">
			<a class="btn primary big" href="/download/">Play now</a>
			<a class="btn big" href="/play/" rel="external">Play in the browser</a>
		</div>

		<dl class="live" aria-live="polite">
			<div>
				<dt>Lobby</dt>
				<dd class={status?.network.lobby}>{status ? lobbyLabel : reached ? 'Unknown' : '…'}</dd>
			</div>
			<div>
				<dt>Players online</dt>
				<dd>{status ? status.network.players : '–'}</dd>
			</div>
			<div>
				<dt>Games under way</dt>
				<dd>{status ? status.network.games : '–'}</dd>
			</div>
			<div>
				<dt>Season</dt>
				<dd>
					{#if status?.season}
						{status.season.number}<small>, week {status.season.week} of {status.season.weeks}</small>
					{:else}
						–
					{/if}
				</dd>
			</div>
		</dl>
	</div>
</section>

{#if data.lobby}
	<section class="band brasier">
		<div class="wrap split">
			<div>
				<p class="kicker">The lobby</p>
				<h2>Le Brasier</h2>
				<p class="lead">{data.lobby.summary}</p>
				<p>
					You arrive on the Heart, a sky island of gardens and waterfalls around the Heartcrystal, a
					monument that grows as the network plays more rounds of the season. Around it, the islets
					of the games, each with its portal, reached by jump pads. Step into a portal to wait for
					the next round.
				</p>
			</div>
			<figure class="frame">
				<img src="/game/panorama/lobby/north.png" alt="Islets of Le Brasier over the clouds" width="512" height="512" loading="lazy" />
				<img src="/game/panorama/lobby/east.png" alt="" width="512" height="512" loading="lazy" />
			</figure>
		</div>
	</section>
{/if}

<section class="band games-band" aria-labelledby="games-title">
	<div class="wrap">
		<p class="kicker">The games</p>
		<h2 id="games-title">Pick a portal</h2>
		<ul class="games">
			{#each data.games as game, i (game.id)}
				<li style:--colour={colourOf(game.id, i)} class:featured={featured === game.id}>
					<a href="/network/{game.id}/">
						{#if featured === game.id}<span class="badge">Game of the week</span>{/if}
						<h3>{game.name}</h3>
						<p>{game.summary}</p>
						<span class="tags">
							{#if game.players}<span class="tag">{game.players}</span>{/if}
							{#if game.timed}<span class="tag">Against the clock</span>{/if}
							{#if guideOf(game.id)}<span class="tag teal">Wiki guide</span>{/if}
						</span>
					</a>
				</li>
			{/each}
		</ul>
	</div>
</section>

<section class="band alt how">
	<div class="wrap">
		<p class="kicker">How it works</p>
		<h2>One account, every game</h2>
		<ul class="facts">
			<li>
				<h3>Your account</h3>
				<p>
					Log in with your Rustcraft account from the game or the browser. Your level, coins and
					friends follow you from game to game.
				</p>
			</li>
			<li>
				<h3>Never an empty round</h3>
				<p>
					A waiting room fills its free places with AI players, so a player alone finds a full
					game. Each player who comes takes one of their places.
				</p>
			</li>
			<li>
				<h3>Seasons</h3>
				<p>
					A season lasts six weeks. Each week puts one game forward, for double experience.
				</p>
			</li>
		</ul>
	</div>
</section>

<style>
	.hero {
		position: relative;
		padding: clamp(110px, 14vw, 180px) var(--gutter) clamp(48px, 6vw, 80px);
		overflow: hidden;
		isolation: isolate;
	}
	.shade,
	.hero :global(.panorama) {
		position: absolute;
		inset: 0;
	}
	.shade {
		background: linear-gradient(180deg, rgb(11 12 16 / 0.45), rgb(11 12 16 / 0.82) 70%, var(--bg));
	}
	.hero .wrap {
		position: relative;
	}
	h1 {
		margin: 0 0 14px;
		font-size: clamp(2.6rem, 7vw, 5rem);
		text-shadow: 0 4px 0 rgb(0 0 0 / 0.45);
	}
	.hero .lead {
		color: #eee8da;
		text-shadow: 0 2px 10px rgb(0 0 0 / 0.7);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin-top: 24px;
	}
	.live {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 10px;
		max-width: 820px;
		margin: 40px 0 0;
	}
	.live div {
		padding: 14px 18px;
		background: rgb(12 14 18 / 0.85);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.live dt {
		color: var(--muted);
		font-size: 0.85rem;
	}
	.live dd {
		margin: 4px 0 0;
		font: 700 1.6rem/1.1 var(--display);
	}
	.live dd small {
		color: var(--muted);
		font: 500 0.95rem var(--body);
	}
	.live dd.open {
		color: var(--green);
	}
	.live dd.starting {
		color: var(--gold);
	}

	h2 {
		margin: 0 0 16px;
		font-size: clamp(2rem, 4.4vw, 3.2rem);
	}
	.split {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		align-items: center;
		gap: clamp(28px, 5vw, 72px);
	}
	.brasier p:not(.kicker):not(.lead) {
		color: #cfc9bb;
	}
	.frame {
		display: grid;
		grid-template-columns: 1fr 1fr;
		margin: 0;
		padding: 8px;
		background: var(--slot);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.frame img {
		display: block;
		width: 100%;
		height: auto;
	}

	.games {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(270px, 1fr));
		gap: 14px;
		margin: 28px 0 0;
		padding: 0;
		list-style: none;
	}
	.games a {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 8px;
		height: 100%;
		padding: 24px 22px 20px;
		background:
			linear-gradient(160deg, color-mix(in srgb, var(--colour) 24%, transparent), transparent 62%),
			var(--panel);
		border: 1px solid var(--line);
		box-shadow: inset 0 4px 0 var(--colour);
		color: var(--text);
		text-decoration: none;
	}
	.games a:hover,
	.featured a {
		border-color: var(--colour);
	}
	.games h3 {
		margin: 0;
		color: var(--colour);
		font-size: 1.6rem;
	}
	.games p {
		flex: 1;
		margin: 0;
		color: #cfc9bb;
		font-size: 0.97rem;
	}
	.tags {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.badge {
		position: absolute;
		top: 12px;
		right: 12px;
		padding: 2px 8px;
		background: var(--gold);
		color: var(--ink-on-gold);
		font-size: 0.78rem;
		font-weight: 700;
	}

	.facts {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 14px;
		margin: 24px 0 0;
		padding: 0;
		list-style: none;
	}
	.facts li {
		padding: 22px;
		background: var(--bg);
		border: 1px solid var(--line);
	}
	.facts h3 {
		margin: 0 0 8px;
		color: var(--gold);
		font-size: 1.4rem;
	}
	.facts p {
		margin: 0;
		color: #cfc9bb;
	}

	@media (max-width: 860px) {
		.live {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		.split,
		.facts {
			grid-template-columns: 1fr;
		}
	}
</style>
