<script lang="ts">
	import '@fontsource/pixelify-sans/500.css';
	import '@fontsource/pixelify-sans/700.css';
	import '@fontsource-variable/inter';
	import '$ui/tokens.css';
	import favicon from '#lib/assets/favicon.svg';
	import digits from '@fontsource/press-start-2p/files/press-start-2p-latin-400-normal.woff2?url';
	import { digitFaces } from '$ui/fonts.ts';
	import SiteHeader from '$ui/SiteHeader.svelte';
	import SiteFooter from '$ui/SiteFooter.svelte';
	import type { NavKey } from '$ui/links.ts';
	import { page } from '$app/state';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	// The entry of the header a page is under: its first folder.
	const current = $derived(page.url.pathname.split('/')[1] as NavKey);
	// The home page lays the header over its picture.
	const overlay = $derived(page.url.pathname === '/');
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<meta name="theme-color" content="#0b0c10" />
	<!-- eslint-disable-next-line svelte/no-at-html-tags: our own constant CSS -->
	{@html `<style>${digitFaces(digits)}</style>`}
</svelte:head>

<SiteHeader {current} {overlay} />
<div class="page">{@render children()}</div>
<SiteFooter />

<style>
	.page {
		min-height: 60vh;
	}
</style>
