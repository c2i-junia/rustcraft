<!-- The page of an address the site does not have, or of an error, in the look of the site. -->
<script lang="ts">
	import { page } from '$app/state';
	import { ISSUES, WIKI } from '$ui/links.ts';

	const missing = $derived(page.status === 404);
</script>

<svelte:head>
	<title>{missing ? 'Page not found' : 'Error'} – Rustcraft</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="lost" style:--picture="url(/game/shots/caves.jpg)">
	<div class="wrap">
		<p class="code">{page.status}</p>
		<h1>{missing ? 'Nothing down here' : 'Something broke'}</h1>
		<p class="lead">
			{#if missing}
				This page does not exist, or not any more.
			{:else}
				{page.error?.message ?? 'The page could not be shown.'}
			{/if}
		</p>
		<div class="row">
			<a class="btn primary big" href="/">Home</a>
			<a class="btn big" href="/download/">Download</a>
			<a class="btn big" href={WIKI}>Wiki</a>
		</div>
		<p class="report">A link of the site led here? <a href={ISSUES}>Report it</a>.</p>
	</div>
</section>

<style>
	.lost {
		display: grid;
		align-items: center;
		min-height: min(80vh, 720px);
		padding: clamp(96px, 12vw, 160px) var(--gutter) 64px;
		background:
			linear-gradient(180deg, rgb(11 12 16 / 0.8), rgb(11 12 16 / 0.94)),
			var(--picture) center / cover;
	}
	.lost .wrap {
		width: 100%;
	}
	.code {
		margin: 0;
		color: var(--gold);
		font: 700 clamp(4rem, 14vw, 9rem) / 1 var(--display);
		text-shadow: 0 6px 0 rgb(0 0 0 / 0.5);
	}
	h1 {
		margin: 8px 0 12px;
		font-size: clamp(2rem, 5vw, 3.4rem);
	}
	.lead {
		color: #ddd6c6;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin-top: 24px;
	}
	.report {
		margin-top: 28px;
		color: var(--muted);
		font-size: 0.92rem;
	}
</style>
