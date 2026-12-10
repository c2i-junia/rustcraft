<script lang="ts">
	import Page from '#lib/components/Page.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<Page title={data.title} description={data.description} kicker="Player guide">
	<!-- The Markdown of docs/play/, written in the repository: no player's text reaches it. -->
	<div class="doc">{@html data.html}</div>
</Page>

<style>
	.doc :global(table) {
		border-collapse: collapse;
		margin: 14px 0;
		display: block;
		overflow-x: auto;
	}
	.doc :global(th),
	.doc :global(td) {
		border: 1px solid var(--line);
		padding: 6px 10px;
		text-align: left;
		vertical-align: top;
	}
	.doc :global(th) {
		background: var(--surface);
	}
	.doc :global(pre) {
		background: var(--panel);
		border: 1px solid var(--line);
		padding: 10px 12px;
		overflow-x: auto;
	}
	.doc :global(pre code) {
		background: none;
		border: none;
		padding: 0;
	}
	.doc :global(img) {
		max-width: 100%;
		height: auto;
	}
	.doc :global(h2) {
		margin-top: 28px;
	}
</style>
