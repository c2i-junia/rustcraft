<script lang="ts">
	import '@fontsource/pixelify-sans/500.css';
	import '@fontsource/pixelify-sans/700.css';
	import '@fontsource-variable/inter';
	import '$ui/tokens.css';
	import digits from '@fontsource/press-start-2p/files/press-start-2p-latin-400-normal.woff2?url';
	import { digitFaces } from '$ui/fonts.ts';
	import SiteHeader from '$ui/SiteHeader.svelte';
	import SiteFooter from '$ui/SiteFooter.svelte';
	import { REPO, SITE } from '$ui/links.ts';
	import favicon from '#lib/assets/favicon.svg';
	import Search from '#lib/components/Search.svelte';
	import { NAV } from '#lib/nav.ts';
	import { page } from '$app/state';
	import { afterNavigate } from '$app/navigation';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
	let menuOpen = $state(false);
	afterNavigate(() => (menuOpen = false));

	const current = (href: string) =>
		page.url.pathname === href || (href !== '/' && page.url.pathname.startsWith(href + '/'));
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<meta name="theme-color" content="#0b0c10" />
	<!-- eslint-disable-next-line svelte/no-at-html-tags: our own constant CSS -->
	{@html `<style>${digitFaces(digits)}</style>`}
</svelte:head>

<a class="skip" href="#content">Skip to the article</a>

<SiteHeader origin={SITE} current="wiki" brand="Rustcraft Wiki" brandHref="/">
	{#snippet extra()}<Search id="search" />{/snippet}
</SiteHeader>

<!-- On narrow screens the header hides its search: the menu of the wiki and the search come here -->
<div class="bar">
	<button
		class="btn menu"
		aria-expanded={menuOpen}
		aria-controls="sidebar"
		onclick={() => (menuOpen = !menuOpen)}>Contents</button
	>
	<div class="search"><Search id="search-narrow" /></div>
</div>

<div class="frame">
	<nav id="sidebar" class:open={menuOpen} aria-label="Wiki">
		{#each NAV as section (section.title)}
			<h2>{section.title}</h2>
			<ul>
				{#each section.links as link (link.href)}
					<li>
						<a href={link.href} aria-current={current(link.href) ? 'page' : undefined}>{link.title}</a>
					</li>
				{/each}
			</ul>
		{/each}
	</nav>

	<main id="content">
		{@render children()}
	</main>
</div>

<p class="note">
	The numbers on this wiki are read from the game's code: if one is wrong, the game changed. The wiki
	is open source, like <a href={REPO}>Rustcraft</a>.
</p>
<SiteFooter origin={SITE} />

<style>
	/*
	 * The names the wiki's pages used, mapped to the game's look of web/ui/tokens.css (which
	 * already aliases --fg, --surface, --rust, --rust-deep, --good and --bad): a slot is the
	 * game's, a dark face between its dark and its light bevel.
	 */
	:global(:root) {
		--slot-hover: var(--raise);
		--slot-deep: var(--bevel-lo);
		--slot-lit: var(--bevel-hi);
	}
	:global(h1, h2, h3) {
		line-height: 1.15;
	}
	:global(code) {
		font-family: var(--mono);
		font-size: 0.9em;
		background: var(--slot);
		padding: 0.05em 0.3em;
		border: 1px solid var(--line);
	}
	:global(kbd) {
		font-family: var(--display);
		font-size: 0.9em;
		padding: 0 0.4em;
		background: var(--raise);
		border: 2px solid;
		border-color: var(--slot-lit) var(--slot-deep) var(--slot-deep) var(--slot-lit);
		white-space: nowrap;
	}

	.skip {
		position: absolute;
		left: -9999px;
	}
	.skip:focus {
		left: 12px;
		top: 12px;
		z-index: 60;
		background: var(--bg);
		padding: 8px 12px;
	}

	.bar {
		display: none;
	}

	.frame {
		display: grid;
		grid-template-columns: 230px minmax(0, 1fr);
		gap: 40px;
		max-width: calc(var(--width) + 2 * var(--gutter));
		margin: 0 auto;
		padding: 0 var(--gutter);
	}
	nav {
		position: sticky;
		top: var(--header-h);
		align-self: start;
		max-height: calc(100vh - var(--header-h));
		overflow-y: auto;
		padding: 24px 4px 40px 0;
		font-size: 0.95rem;
		scrollbar-width: thin;
	}
	nav h2 {
		margin: 20px 0 6px;
		color: var(--teal);
		font-size: 0.95rem;
		font-weight: 500;
	}
	nav h2:first-child {
		margin-top: 0;
	}
	nav ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	nav a {
		display: block;
		padding: 4px 10px;
		color: #d9d3c5;
		text-decoration: none;
		border-left: 2px solid var(--line);
	}
	nav a:hover {
		color: var(--text);
		background: rgb(255 255 255 / 0.04);
		border-left-color: var(--bevel-hi);
	}
	nav a[aria-current='page'] {
		color: var(--gold);
		background: var(--raise);
		border-left-color: var(--gold);
	}
	main {
		padding: 28px 0 64px;
		min-width: 0;
	}

	.note {
		max-width: calc(var(--width) + 2 * var(--gutter));
		margin: 0 auto;
		padding: 20px var(--gutter);
		color: var(--muted);
		font-size: 0.9rem;
		border-top: 1px solid var(--line);
	}

	@media (max-width: 960px) {
		.bar {
			display: flex;
			gap: 10px;
			align-items: center;
			padding: 12px var(--gutter);
			background: var(--panel);
			border-bottom: 1px solid var(--line);
		}
		.bar .search {
			flex: 1;
			min-width: 0;
		}
		.menu {
			flex: none;
			min-height: 40px;
			padding: 8px 14px;
		}
		.frame {
			grid-template-columns: minmax(0, 1fr);
			gap: 0;
		}
		nav {
			display: none;
		}
		nav.open {
			display: block;
			position: static;
			max-height: none;
			padding-bottom: 20px;
			border-bottom: 1px solid var(--line);
		}
	}
</style>
