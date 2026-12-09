<!-- The head of a page: an eyebrow with its mode (`The hub`), the title, a sentence that says
     what the page is for, and the page's actions on the right. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import ModeDot from './ModeDot.svelte';
	import { MODE_LABEL, type Mode } from './modes.ts';
	import SearchButton from './SearchButton.svelte';

	let {
		title,
		subtitle,
		mode,
		eyebrow,
		search = false,
		actions,
		children
	}: {
		title: string;
		subtitle?: string;
		/** Shows the mode's dot and name above the title (`The hub`, `Realms`). */
		mode?: Mode;
		/** The text above the title, instead of the mode's name. */
		eyebrow?: string;
		/** The search field that opens the palette (Ctrl K), as on the Map. */
		search?: boolean;
		/** The buttons on the right: `Button` and `LinkButton`, the primary one last. */
		actions?: Snippet;
		/** More under the subtitle: a breadcrumb, pills. */
		children?: Snippet;
	} = $props();

	const above = $derived(eyebrow ?? (mode && mode !== 'plain' ? MODE_LABEL[mode] : undefined));
</script>

<header class="page-header">
	<div class="text">
		{#if above}
			<div class="eyebrow" data-mode={mode}>
				{#if mode}<ModeDot {mode} />{/if}{above}
			</div>
		{/if}
		<h1>{title}</h1>
		{#if subtitle}<p class="sub">{subtitle}</p>{/if}
		{#if children}{@render children()}{/if}
	</div>
	{#if search}<div class="search"><SearchButton /></div>{/if}
	{#if actions}<div class="actions">{@render actions()}</div>{/if}
</header>

<style>
	.page-header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 16px;
	}
	.text {
		flex: 1 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.eyebrow {
		display: flex;
		align-items: center;
		gap: 8px;
		font-family: var(--display);
		font-size: 0.6875rem;
		font-weight: 600;
		letter-spacing: 0.1em;
		text-transform: uppercase;
		color: var(--muted);
	}
	.eyebrow[data-mode='hub'] {
		color: var(--mode-hub-label);
	}
	.sub {
		color: var(--muted);
	}
	.search {
		min-width: 0;
		max-width: 100%;
	}
	/* Under 760px the sidebar is a band at the top with its own search: one is enough */
	@media (max-width: 760px) {
		.search {
			display: none;
		}
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
</style>
