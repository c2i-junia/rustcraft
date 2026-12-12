<script lang="ts">
	import { onMount } from 'svelte';
	import title from '$ui/assets/title.png';
	import Icon from '$ui/Icon.svelte';
	import { DISCORD, REPO, SITE, WIKI } from '$ui/links.ts';
	import Panorama from '#lib/components/Panorama.svelte';
	import ServerLine from '#lib/components/ServerLine.svelte';
	import { colourOf } from '#lib/network.ts';
	import { big, fetchCodebase, num, type Codebase } from '#lib/codebase.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const description =
		'Rustcraft is an open-source block sandbox written in Rust with Bevy: generated worlds, survival, the Abyss, and the mini-games of its official network.';

	// The portraits of the world's band, rendered from the game's models
	const creatures = [
		{ id: 'Fox', name: 'Fox' },
		{ id: 'Wolf', name: 'Wolf' },
		{ id: 'GustOwl', name: 'Gust Owl' },
		{ id: 'Cinderling', name: 'Cinderling' },
		{ id: 'EmberMother', name: 'Ember Mother' },
		{ id: 'Titan', name: 'Cairn Titan' }
	];
	const shown = $derived(data.games.slice(0, 6));

	// The codebase's totals, read live like /code/ does; the fixed facts stand in until then
	let codebase = $state<Codebase | null>(null);
	onMount(() => {
		let alive = true;
		fetchCodebase().then((fresh) => {
			if (alive) codebase = fresh;
		});
		return () => (alive = false);
	});
	const facts = $derived(
		codebase
			? [
					{ label: 'Lines', value: big(codebase.totals.lines) },
					{ label: 'Commits', value: big(codebase.totals.commits) },
					{ label: 'Commits this week', value: num(codebase.windows['7d'].commits) },
					{ label: 'Contributors', value: num(codebase.totals.contributors) }
				]
			: [
					{ label: 'Language', value: 'Rust' },
					{ label: 'Engine', value: 'Bevy' },
					{ label: 'Mods', value: 'WebAssembly' },
					{ label: 'Licence', value: 'MIT' }
				]
	);
</script>

<svelte:head>
	<title>Rustcraft</title>
	<meta name="description" content={description} />
	<link rel="canonical" href="{SITE}/" />
	<meta property="og:type" content="website" />
	<meta property="og:site_name" content="Rustcraft" />
	<meta property="og:title" content="Rustcraft" />
	<meta property="og:description" content={description} />
	<meta property="og:url" content="{SITE}/" />
	<meta property="og:image" content="{SITE}/og.jpg" />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content="A forest and a desert in Rustcraft" />
	<meta name="twitter:card" content="summary_large_image" />
</svelte:head>

<main>
	<section class="hero" aria-labelledby="hero-title">
		<Panorama place="lobby" />
		<div class="shade" aria-hidden="true"></div>
		<div class="hero-inner">
			<h1 id="hero-title">
				<img class="pixel logo" src={title} alt="Rustcraft" width="190" height="31" />
			</h1>
			<p class="tagline">
				A sandbox of blocks: generated worlds to survive in, an Abyss to go down into, and the
				mini-games of an official network. Open source, written in Rust.
			</p>
			<div class="actions">
				<a class="btn primary big" href="/download/">Play now</a>
				<a class="btn big" href="/play/" rel="external">Play in the browser</a>
			</div>
			<p class="platforms">Windows · Linux · Android · Browser</p>
			<ServerLine />
		</div>

		{#if data.release}
			<a class="release panel" href="/changelog/#{data.release.version}">
				<span class="kicker">Latest version</span>
				<strong>Rustcraft {data.release.version}</strong>
				{#if data.release.when}<span class="date">{data.release.when}</span>{/if}
				<span class="summary">{data.release.summary}</span>
				<span class="more">What changed →</span>
			</a>
		{/if}
	</section>

	<section class="band pictured world" style:--picture="url(/game/shots/terrain.jpg)">
		<div class="wrap split">
			<div class="copy">
				<p class="kicker">The world</p>
				<h2>From the surface down to the Abyss, and up into space</h2>
				<p class="lead">
					Eighteen biomes with rivers, villages and dungeons. Caves that get harder with depth, down
					to the lair of the Ember Mother. A shaft 400 blocks across down to the Lagoon, and above
					the clouds the Voûte, the Void and a moon to land on.
				</p>
				<div class="row">
					<a class="btn primary" href="/world/">Explore the world</a>
					<a class="btn" href={WIKI}>Open the wiki</a>
				</div>
			</div>
			<ul class="slots" aria-label="Some of the creatures">
				{#each creatures as c (c.id)}
					<li class="slot" title={c.name}>
						<img src="/game/creatures/{c.id}.png" alt={c.name} width="256" height="256" loading="lazy" />
					</li>
				{/each}
			</ul>
		</div>
	</section>

	<section class="band network" aria-labelledby="network-title">
		<div class="wrap">
			<div class="head">
				<div>
					<p class="kicker">The official network</p>
					<h2 id="network-title">{data.games.length} games from one lobby</h2>
					<p class="lead">
						Log in and you land in Le Brasier, an archipelago over the clouds with a portal for each
						game. Rounds fill with AI players when people are few, and a season puts one game forward each
						week.
					</p>
				</div>
				<a class="btn" href="/network/">All the games</a>
			</div>
			<ul class="games">
				{#each shown as game, i (game.id)}
					<li style:--colour={colourOf(game.id, i)}>
						<a href="/network/{game.id}/">
							<h3>{game.name}</h3>
							<p>{game.summary}</p>
							{#if game.players}<span class="tag">{game.players}</span>{/if}
						</a>
					</li>
				{/each}
			</ul>
		</div>
	</section>

	<section class="band pictured community" style:--picture="url(/game/shots/abyss.jpg)">
		<div class="wrap">
			<p class="kicker">Community</p>
			<h2>Play together, and make it with us</h2>
			<div class="cards">
				<a class="card panel" href={DISCORD}>
					<Icon name="discord" size={32} />
					<h3>Discord</h3>
					<p>Find people to play with, ask for help, and follow the work on the game.</p>
					<span class="more">Join the server →</span>
				</a>
				<a class="card panel" href={REPO}>
					<Icon name="github" size={32} />
					<h3>GitHub</h3>
					<p>Report a bug, suggest a change, or send a pull request.</p>
					<span class="more">Open the repository →</span>
				</a>
			</div>
		</div>
	</section>

	<section class="band alt source" aria-labelledby="source-title">
		<div class="wrap split">
			<div class="copy">
				<p class="kicker">Open source</p>
				<h2 id="source-title">Every line of it is public</h2>
				<p class="lead">
					Rustcraft is written in Rust with the Bevy engine, under the MIT licence. Its mods are Rust
					compiled to WebAssembly, which the server loads and swaps while it runs. Build it yourself,
					read how it works, or write a mod.
				</p>
				<div class="row">
					<a class="btn primary" href="/code/">The code, live</a>
					<a class="btn" href={REPO}>GitHub</a>
				</div>
			</div>
			<a class="facts" href="/code/">
				<dl>
					{#each facts as fact (fact.label)}
						<div><dt>{fact.label}</dt><dd>{fact.value}</dd></div>
					{/each}
				</dl>
				<span class="more">
					{codebase ? 'Live from main, read every 2 minutes' : 'The codebase, live'} →
				</span>
			</a>
		</div>
	</section>
</main>

<style>
	/* The first screen: the lobby's panorama, the game's title, one action */
	.hero {
		position: relative;
		display: grid;
		align-content: center;
		min-height: min(100svh, 920px);
		padding: calc(var(--header-h) + 40px) var(--gutter) 48px;
		overflow: hidden;
		isolation: isolate;
	}
	.shade {
		position: absolute;
		inset: 0;
		background:
			radial-gradient(ellipse at 50% 45%, rgb(11 12 16 / 0.25), rgb(11 12 16 / 0.7) 75%),
			linear-gradient(180deg, rgb(11 12 16 / 0.1) 55%, var(--bg));
	}
	.hero-inner {
		position: relative;
		display: grid;
		justify-items: center;
		gap: 20px;
		text-align: center;
	}
	h1 {
		margin: 0;
		line-height: 0;
	}
	.logo {
		width: min(760px, 88vw);
		height: auto;
		filter: drop-shadow(0 6px 0 rgb(0 0 0 / 0.45)) drop-shadow(0 18px 40px rgb(0 0 0 / 0.5));
	}
	.tagline {
		max-width: 46ch;
		margin: 0;
		color: #f4efe3;
		font-size: clamp(1.05rem, 1.6vw, 1.3rem);
		text-shadow: 0 2px 12px rgb(0 0 0 / 0.7);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 12px;
		margin-top: 6px;
	}
	.actions .btn:not(.primary) {
		background: rgb(37 42 51 / 0.88);
	}
	.platforms {
		margin: 0;
		color: #e2dccd;
		font-family: var(--display);
		font-size: 1.05rem;
		letter-spacing: 0.04em;
		text-shadow: 0 2px 8px rgb(0 0 0 / 0.8);
	}
	.hero :global(.server-line) {
		color: #e2dccd;
		text-shadow: 0 2px 8px rgb(0 0 0 / 0.8);
	}

	.release {
		position: relative;
		justify-self: center;
		display: grid;
		gap: 4px;
		width: min(560px, 100%);
		margin-top: 40px;
		background: rgb(17 19 24 / 0.9);
		color: var(--text);
		text-decoration: none;
		box-shadow: inset 0 2px 0 var(--gold);
	}
	.release:hover {
		border-color: var(--bevel-hi);
	}
	.release .kicker {
		margin: 0;
	}
	.release strong {
		font: 700 1.5rem/1.1 var(--display);
	}
	.date {
		color: var(--muted);
		font-size: 0.9rem;
	}
	.summary {
		display: -webkit-box;
		margin-top: 6px;
		overflow: hidden;
		color: #d4cec0;
		font-size: 0.95rem;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
	}
	.more {
		margin-top: 6px;
		color: var(--gold);
		font-weight: 600;
		font-size: 0.92rem;
	}

	/* The bands */
	h2 {
		margin: 0 0 14px;
		font-size: clamp(2rem, 4.4vw, 3.2rem);
	}
	.pictured {
		position: relative;
		background:
			linear-gradient(90deg, rgb(11 12 16 / 0.94) 0%, rgb(11 12 16 / 0.78) 45%, rgb(11 12 16 / 0.3)),
			var(--picture) center / cover;
		padding-block: clamp(72px, 10vw, 140px);
	}
	.pictured .lead {
		color: #ddd6c6;
	}
	.split {
		display: grid;
		grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
		align-items: center;
		gap: clamp(28px, 5vw, 72px);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		margin-top: 24px;
	}

	.slots {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 10px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.slots .slot {
		aspect-ratio: 1;
		padding: 8%;
		background: rgb(12 14 18 / 0.82);
	}
	.slots img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}

	.network .head {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		justify-content: space-between;
		gap: 20px;
		margin-bottom: 32px;
	}
	.network .head .lead {
		margin: 0;
	}
	.games {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 14px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.games a {
		display: flex;
		flex-direction: column;
		gap: 8px;
		height: 100%;
		padding: 22px 22px 20px;
		background:
			linear-gradient(160deg, color-mix(in srgb, var(--colour) 22%, transparent), transparent 60%),
			var(--panel);
		border: 1px solid var(--line);
		box-shadow: inset 0 4px 0 var(--colour);
		color: var(--text);
		text-decoration: none;
	}
	.games a:hover {
		border-color: var(--colour);
	}
	.games h3 {
		margin: 0;
		color: var(--colour);
		font-size: 1.55rem;
	}
	.games p {
		flex: 1;
		margin: 0;
		color: #cfc9bb;
		font-size: 0.97rem;
	}
	.games .tag {
		align-self: start;
	}

	.community {
		background:
			linear-gradient(180deg, rgb(11 12 16 / 0.82), rgb(11 12 16 / 0.92)),
			var(--picture) center / cover;
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 16px;
		margin-top: 28px;
		max-width: 900px;
	}
	.card {
		display: grid;
		gap: 6px;
		color: var(--text);
		text-decoration: none;
		background: rgb(17 19 24 / 0.9);
	}
	.card:hover {
		border-color: var(--gold);
	}
	.card h3 {
		margin: 8px 0 0;
		font-size: 1.6rem;
	}
	.card p {
		margin: 0;
		color: #cfc9bb;
	}

	.facts {
		display: grid;
		gap: 12px;
		color: inherit;
		text-decoration: none;
	}
	.facts dl {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 10px;
		margin: 0;
	}
	.facts .more {
		color: var(--muted);
		font-size: 0.9rem;
		text-align: right;
	}
	.facts:hover .more,
	.facts:focus-visible .more {
		color: var(--gold);
	}
	.facts:hover div {
		background: var(--raise);
	}
	.facts div {
		padding: 20px;
		background: var(--slot);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.facts dt {
		color: var(--muted);
		font-size: 0.85rem;
	}
	.facts dd {
		margin: 4px 0 0;
		color: var(--gold);
		font: 700 clamp(1.4rem, 2.4vw, 1.9rem) / 1.1 var(--display);
	}

	@media (max-width: 860px) {
		.split {
			grid-template-columns: 1fr;
		}
		.games {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		.pictured {
			background:
				linear-gradient(180deg, rgb(11 12 16 / 0.88), rgb(11 12 16 / 0.8)),
				var(--picture) center / cover;
		}
	}
	@media (max-width: 560px) {
		.games,
		.cards {
			grid-template-columns: 1fr;
		}
		.actions {
			flex-direction: column;
			align-self: stretch;
			width: 100%;
		}
	}
</style>
