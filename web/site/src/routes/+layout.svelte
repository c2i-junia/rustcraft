<script lang="ts">
	import '@fontsource/pixelify-sans/500.css';
	import '@fontsource/pixelify-sans/700.css';
	import favicon from '#lib/assets/favicon.svg';
	// The digits of the display font: those of Pixelify Sans are hard to tell apart (5 and 6, 0
	// and 8), so the figures of titles and numbers come from Press Start 2P, pixel too but plainer.
	import digits from '@fontsource/press-start-2p/files/press-start-2p-latin-400-normal.woff2?url';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const DIGITS = 'U+0025, U+002B-002E, U+0030-003A, U+2212';
	// One weight for all of them (100 900): the browser draws no fake bold over the pixels.
	// Scaled down to the height of the letters of Pixelify Sans: its glyphs are much larger.
	const digitFaces = `@font-face{font-family:'Display Digits';font-style:normal;font-display:swap;font-weight:100 900;src:url(${digits}) format('woff2');unicode-range:${DIGITS};size-adjust:72%}`;
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<meta name="theme-color" content="#16130f" />
	<!-- eslint-disable-next-line svelte/no-at-html-tags: our own constant CSS -->
	{@html `<style>${digitFaces}</style>`}
</svelte:head>

{@render children()}

<style>
	:global(:root) {
		--bg: #16130f;
		--surface: #211c17;
		--line: #3a322a;
		--fg: #efe8df;
		--muted: #a99d90;
		--rust: #e8834a;
		--rust-deep: #b04a14;
		--display: 'Display Digits', 'Pixelify Sans', ui-monospace, monospace;
		--body: system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
		--mono: ui-monospace, 'SFMono-Regular', Menlo, Consolas, monospace;
		color-scheme: dark;
	}
	:global(body) {
		margin: 0;
		background: var(--bg);
		color: var(--fg);
		font-family: var(--body);
		font-size: 1.0625rem;
		line-height: 1.6;
	}
	:global(a) {
		color: var(--rust);
	}
	:global(:focus-visible) {
		outline: 2px solid var(--rust);
		outline-offset: 3px;
	}
</style>
