<script lang="ts">
	import '@fontsource/pixelify-sans/500.css';
	import '@fontsource/pixelify-sans/700.css';
	import favicon from '#lib/assets/favicon.svg';
	// The digits of the display font: Pixelify Sans draws them too thin to tell apart, so the
	// figures of titles and numbers come from JetBrains Mono, the letters stay pixel.
	import digits500 from '@fontsource/jetbrains-mono/files/jetbrains-mono-latin-500-normal.woff2?url';
	import digits700 from '@fontsource/jetbrains-mono/files/jetbrains-mono-latin-700-normal.woff2?url';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const DIGITS = 'U+0025, U+002B-002E, U+0030-003A, U+2212';
	const digitFaces = [
		[500, digits500],
		[700, digits700]
	]
		.map(
			([weight, url]) =>
				`@font-face{font-family:'Display Digits';font-style:normal;font-display:swap;font-weight:${weight};src:url(${url}) format('woff2');unicode-range:${DIGITS}}`
		)
		.join('');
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
