<!-- The panel of a page not built yet in the rework: what it will hold, and where to go
     meanwhile. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import Panel from './Panel.svelte';

	let { children }: { children?: Snippet } = $props();
</script>

<Panel title="Coming in this rework">
	<div class="body">
		{#if children}{@render children()}{:else}<p>This page is being built.</p>{/if}
	</div>
</Panel>

<style>
	.body {
		display: flex;
		flex-direction: column;
		gap: 8px;
		color: var(--fg-2);
	}
</style>
