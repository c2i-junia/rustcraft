<!-- A post of the devlog. -->
<script lang="ts">
	import PageHead from '$ui/PageHead.svelte';
	import { longDate } from '#lib/dates.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const post = $derived(data.post);
</script>

<PageHead title={post.title} kicker="Devlog · {longDate(post.date)}" description={post.summary} />

<div class="band">
	<div class="wrap layout">
		<article class="prose">
			{#if post.draft}<p class="tag gold">Draft: not published</p>{/if}
			<!-- eslint-disable-next-line svelte/no-at-html-tags: our own posts, rendered at build -->
			{@html post.html}
		</article>
		<nav class="pager" aria-label="Other posts">
			<a class="btn" href="/devlog/">All posts</a>
			{#if data.newer}<a class="btn" href="/devlog/{data.newer.slug}/">Newer: {data.newer.title}</a>{/if}
			{#if data.older}<a class="btn" href="/devlog/{data.older.slug}/">Older: {data.older.title}</a>{/if}
		</nav>
	</div>
</div>

<style>
	.layout {
		max-width: 760px;
	}
	.prose {
		font-size: 1.08rem;
		line-height: 1.7;
	}
	.prose :global(h2) {
		margin: 2em 0 0.5em;
		font-size: 1.6rem;
	}
	.prose :global(h3) {
		margin: 1.6em 0 0.4em;
		font-size: 1.25rem;
	}
	.prose :global(p),
	.prose :global(ul),
	.prose :global(ol) {
		margin: 0 0 1em;
	}
	.prose :global(li) {
		margin: 0.3em 0;
	}
	.prose :global(li::marker) {
		color: var(--gold);
	}
	.prose :global(code) {
		padding: 0.05em 0.35em;
		font-family: var(--mono);
		font-size: 0.88em;
		background: var(--slot);
		border: 1px solid var(--line);
	}
	.prose :global(img) {
		display: block;
		margin: 1.5em 0;
		border: 1px solid var(--line);
	}
	.prose :global(blockquote) {
		margin: 1.5em 0;
		padding: 4px 18px;
		color: var(--muted);
		border-left: 3px solid var(--gold);
		background: var(--panel);
	}
	.pager {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		margin-top: 48px;
		padding-top: 24px;
		border-top: 1px solid var(--line);
	}
</style>
