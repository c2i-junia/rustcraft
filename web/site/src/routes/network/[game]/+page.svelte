<script lang="ts">
	import { onMount } from 'svelte';
	import { fetchStatus, type Status } from '$ui/status.ts';
	import Panorama from '#lib/components/Panorama.svelte';
	import { colourOf, guideOf } from '#lib/network.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const game = $derived(data.game);
	const colour = $derived(colourOf(game.id, data.index));
	const guide = $derived(guideOf(game.id));
	const full = $derived(`${game.name} – Rustcraft`);

	let status = $state<Status | null>(null);
	onMount(() => {
		fetchStatus().then((s) => (status = s));
	});
	const featured = $derived(status?.season?.featured.id === game.id);
</script>

<svelte:head>
	<title>{full}</title>
	<meta name="description" content={game.summary} />
	<meta property="og:title" content={full} />
	<meta property="og:description" content={game.summary} />
	<meta property="og:site_name" content="Rustcraft" />
</svelte:head>

<section class="hero" style:--colour={colour}>
	<Panorama place="lobby" seconds={240} />
	<div class="shade" aria-hidden="true"></div>
	<div class="wrap">
		<a class="back" href="/network/">← The official network</a>
		{#if featured}<p class="badge">Game of the week: double experience</p>{/if}
		<h1>{game.name}</h1>
		<p class="lead">{game.summary}</p>
		<dl class="facts">
			{#if game.players}
				<div><dt>Players</dt><dd>{game.players}</dd></div>
			{/if}
			<div><dt>Goal</dt><dd>{game.timed ? 'Best time' : game.scored ? 'Score' : 'Win the round'}</dd></div>
			{#if game.nameFr}
				<div><dt>In French</dt><dd>{game.nameFr}</dd></div>
			{/if}
		</dl>
		<div class="row">
			<a class="btn primary big" href="/download/">Play now</a>
			<a class="btn big" href="/play/" rel="external">Play in the browser</a>
			{#if guide}<a class="btn big" href={guide}>Guide on the wiki</a>{/if}
		</div>
	</div>
</section>

<section class="band how">
	<div class="wrap split">
		<div>
			<p class="kicker">How to join</p>
			<h2>Through its portal</h2>
			<p class="lead">
				Log in to the official server and walk to the islet of {game.name} in Le Brasier, or type
				<code>/play {game.id}</code> in the chat. The waiting room fills the round with AI players
				when people are few.
			</p>
		</div>
		{#if data.notes.length}
			<div class="notes panel">
				<h2 class="small">Recent changes</h2>
				<ul>
					{#each data.notes as note, i (i)}
						<li>
							<span class="tag gold">{note.version}</span>
							<span>{note.text}</span>
						</li>
					{/each}
				</ul>
				<a href="/changelog/#{data.notes[0].version}">The whole changelog →</a>
			</div>
		{/if}
	</div>
</section>

<section class="band alt">
	<div class="wrap">
		<p class="kicker">More games</p>
		<ul class="next">
			{#each data.next as other, i (other.id)}
				<li style:--colour={colourOf(other.id, data.index + i + 1)}>
					<a href="/network/{other.id}/">
						<h3>{other.name}</h3>
						<p>{other.summary}</p>
					</a>
				</li>
			{/each}
		</ul>
	</div>
</section>

<style>
	.hero {
		position: relative;
		padding: clamp(110px, 14vw, 180px) var(--gutter) clamp(48px, 6vw, 80px);
		overflow: hidden;
		isolation: isolate;
		border-bottom: 4px solid var(--colour);
	}
	.shade {
		position: absolute;
		inset: 0;
		background:
			linear-gradient(160deg, color-mix(in srgb, var(--colour) 45%, transparent), transparent 70%),
			linear-gradient(180deg, rgb(11 12 16 / 0.6), rgb(11 12 16 / 0.92));
	}
	.hero .wrap {
		position: relative;
	}
	.back {
		display: inline-block;
		margin-bottom: 18px;
		color: #e2dccd;
		font-size: 0.92rem;
		text-decoration: none;
	}
	.back:hover {
		color: var(--gold);
	}
	.badge {
		display: inline-block;
		margin: 0 0 12px;
		padding: 3px 10px;
		background: var(--gold);
		color: var(--ink-on-gold);
		font-size: 0.85rem;
		font-weight: 700;
	}
	h1 {
		margin: 0 0 12px;
		color: var(--colour);
		font-size: clamp(2.8rem, 8vw, 5.6rem);
		text-shadow: 0 4px 0 rgb(0 0 0 / 0.55);
	}
	.hero .lead {
		color: #eee8da;
		font-size: 1.25rem;
	}
	.facts {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		margin: 26px 0 0;
	}
	.facts div {
		min-width: 150px;
		padding: 12px 18px;
		background: rgb(12 14 18 / 0.85);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.facts dt {
		color: var(--muted);
		font-size: 0.82rem;
	}
	.facts dd {
		margin: 2px 0 0;
		font: 700 1.3rem/1.2 var(--display);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin-top: 28px;
	}

	h2 {
		margin: 0 0 14px;
		font-size: clamp(1.9rem, 4vw, 2.8rem);
	}
	h2.small {
		font-size: 1.5rem;
	}
	.split {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: clamp(28px, 5vw, 64px);
		align-items: start;
	}
	.notes ul {
		display: grid;
		gap: 12px;
		margin: 0 0 16px;
		padding: 0;
		list-style: none;
	}
	.notes li {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 10px;
		align-items: start;
		color: #cfc9bb;
		font-size: 0.95rem;
	}
	.notes a {
		font-weight: 600;
	}

	.next {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 14px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.next a {
		display: block;
		height: 100%;
		padding: 20px;
		background: var(--bg);
		border: 1px solid var(--line);
		box-shadow: inset 0 4px 0 var(--colour);
		color: var(--text);
		text-decoration: none;
	}
	.next a:hover {
		border-color: var(--colour);
	}
	.next h3 {
		margin: 0 0 6px;
		color: var(--colour);
		font-size: 1.4rem;
	}
	.next p {
		margin: 0;
		color: #cfc9bb;
		font-size: 0.95rem;
	}
	@media (max-width: 860px) {
		.split,
		.next {
			grid-template-columns: 1fr;
		}
	}
</style>
