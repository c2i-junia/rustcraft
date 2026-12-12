<!--
	Every version's notes, read at build time from docs/releases/ (written by `cargo xtask
	release`), and on top the next version's, from the fragments of changelog.d/. A column of the
	versions, a filter of the areas and kinds; each version has its anchor, #0.27.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import PageHead from '$ui/PageHead.svelte';
	import { longDate } from '#lib/dates.ts';
	import { REPO } from '$ui/links.ts';
	import type { Release } from '#lib/server/releases.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const shortDate = (date: string) => longDate(date, true);

	let area = $state('all');
	let kind = $state('all');
	let active = $state('');

	const all = $derived(data.next ? [data.next, ...data.releases] : data.releases);

	// The areas of every version, the most used first, and the kinds in their order.
	const areas = $derived.by(() => {
		const counts = new Map<string, number>();
		for (const release of all)
			for (const section of release.sections)
				for (const a of section.areas)
					if (a.title) counts.set(a.title, (counts.get(a.title) ?? 0) + a.count);
		return [...counts].sort((a, b) => a[0].localeCompare(b[0]));
	});
	const kinds = $derived.by(() => {
		const seen = new Set<string>();
		for (const release of all) for (const section of release.sections) seen.add(section.title);
		return ['New', 'Fixes', 'Balance', 'Mods', 'Performance'].filter((k) => seen.has(k));
	});

	const filtering = $derived(area !== 'all' || kind !== 'all');
	const shows = (sectionTitle: string, areaTitle: string) =>
		(kind === 'all' || sectionTitle === kind) && (area === 'all' || areaTitle === area);
	const matches = (release: Release) =>
		release.sections.reduce(
			(sum, s) => sum + s.areas.reduce((n, a) => n + (shows(s.title, a.title) ? a.count : 0), 0),
			0
		);

	onMount(() => {
		const observer = new IntersectionObserver(
			(entries) => {
				for (const entry of entries) if (entry.isIntersecting) active = entry.target.id;
			},
			{ rootMargin: '-30% 0px -60% 0px' }
		);
		for (const article of document.querySelectorAll('article.version')) observer.observe(article);
		return () => observer.disconnect();
	});

	// Keeps the current version in view in the column (the scroller on phones).
	$effect(() => {
		if (!active) return;
		const link = document.querySelector(`.versions a[data-version="${CSS.escape(active)}"]`);
		link?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
	});
</script>

{#snippet sections(release: Release)}
{#each release.sections as section (section.id)}
	{@const visible = section.areas.filter((a) => shows(section.title, a.title))}
	<section class="kind" hidden={visible.length === 0} id={section.id}>
		<h3>
			<span class="k k-{section.slug}">{section.title}</span>
			<span class="count">{section.count}</span>
		</h3>
		{#each section.areas as a (a.id)}
			<div class="area" id={a.id} hidden={!shows(section.title, a.title)}>
				{#if a.title}
					<h4><a href="#{a.id}">{a.title}</a></h4>
				{/if}
				<!-- eslint-disable-next-line svelte/no-at-html-tags: our release notes, rendered at build -->
				<div class="notes">{@html a.html}</div>
			</div>
		{/each}
	</section>
{/each}
{/snippet}

<svelte:head>
	<link rel="alternate" type="application/atom+xml" title="Rustcraft changelog" href="/changelog.xml" />
</svelte:head>

<PageHead
	title="Changelog"
	kicker="Notes of every version"
	description="What each version of Rustcraft adds, changes and fixes, the newest first. The notes come from the repository at each release."
>
	{#if data.releases[0]}
		<a class="btn primary" href="#{data.releases[0].version}">Latest: {data.releases[0].version}</a>
	{/if}
	<a class="btn" href="/changelog.xml">Atom feed</a>
	<a class="btn" href="{REPO}/releases">Releases on GitHub</a>
</PageHead>

<div class="band">
	<div class="wrap layout">
		<nav class="versions" aria-label="Versions">
			<h2 class="visually-hidden">Versions</h2>
			<ol>
				{#each all as release (release.version)}
					{@const id = release.version === 'next' ? 'next' : release.version}
					<li>
						<a
							href="#{id}"
							data-version={id}
							class:current={active === id}
							class:empty={filtering && matches(release) === 0}
						>
							<span class="v">{release.version === 'next' ? 'Next' : release.version}</span>
							<span class="d">{release.version === 'next' ? 'In progress' : shortDate(release.date)}</span>
						</a>
					</li>
				{/each}
			</ol>
		</nav>

		<div class="notes-col">
			<form class="filters panel" onsubmit={(e) => e.preventDefault()} aria-label="Filter the notes">
				<label>
					<span>Area</span>
					<select bind:value={area}>
						<option value="all">All areas</option>
						{#each areas as [title, count] (title)}
							<option value={title}>{title} ({count})</option>
						{/each}
					</select>
				</label>
				<div class="kinds" role="group" aria-label="Kind">
					<button type="button" class="chip" aria-pressed={kind === 'all'} onclick={() => (kind = 'all')}
						>All</button
					>
					{#each kinds as k (k)}
						<button type="button" class="chip" aria-pressed={kind === k} onclick={() => (kind = k)}
							>{k}</button
						>
					{/each}
				</div>
				{#if filtering}
					<button
						type="button"
						class="reset"
						onclick={() => {
							area = 'all';
							kind = 'all';
						}}>Clear</button
					>
				{/if}
			</form>
			{#if filtering && area !== 'all'}
				<p class="hint">Versions before 0.27 list their changes without areas and are hidden while an area is chosen.</p>
			{/if}

			{#each all as release (release.version)}
				{@const next = release.version === 'next'}
				{@const id = next ? 'next' : release.version}
				{@const shown = matches(release)}
				<article class="version" class:next {id} hidden={filtering && shown === 0}>
					<header>
						<div class="title">
							<h2>
								{#if next}Next version{:else}<a href="#{id}">{release.version}</a>{/if}
							</h2>
							{#if next}
								<span class="tag teal">In development</span>
							{:else if data.releases[0]?.version === release.version}
								<span class="tag gold">Latest</span>
							{/if}
						</div>
						<p class="meta">
							{#if next}
								Merged on main, not released yet: {release.count}
								{release.count === 1 ? 'change' : 'changes'}.
								{#if release.protocolChanged}It changes the network protocol.{/if}
							{:else}
								{#if release.date}<time datetime={release.date}>{longDate(release.date)}</time>{/if}
								{#if release.protocol !== null}
									<span class="sep">·</span> Protocol {release.protocol}
									{#if release.protocolChanged}<span class="tag gold">Changed</span>{/if}
								{/if}
								<span class="sep">·</span>
								{filtering ? `${shown} of ${release.count}` : release.count}
								{release.count === 1 ? 'entry' : 'entries'}
							{/if}
						</p>
						{#if release.protocolChanged && !next}
							<p class="warn">Games and servers of an earlier version cannot join this one.</p>
						{/if}
						{#if release.summary}
							<!-- eslint-disable-next-line svelte/no-at-html-tags: our release notes, rendered at build -->
							<div class="summary">{@html release.summary}</div>
						{/if}
					</header>

					{#if next}
						<details class="pending" open={filtering || undefined}>
							<summary>Show the {release.count} changes</summary>
							{@render sections(release)}
						</details>
					{:else}
						{@render sections(release)}
					{/if}
				</article>
			{/each}
		</div>
	</div>
</div>

<style>
	.band {
		padding-top: clamp(24px, 4vw, 48px);
	}
	.layout {
		display: grid;
		grid-template-columns: 200px minmax(0, 1fr);
		gap: clamp(24px, 4vw, 56px);
		align-items: start;
	}

	/* The column of the versions */
	.versions {
		position: sticky;
		top: calc(var(--header-h) + 16px);
		max-height: calc(100vh - var(--header-h) - 32px);
		overflow-y: auto;
		scrollbar-width: thin;
		background: var(--panel);
		border: 1px solid var(--line);
	}
	.versions ol {
		margin: 0;
		padding: 6px;
		list-style: none;
	}
	.versions a {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 8px;
		padding: 6px 10px;
		color: var(--text);
		text-decoration: none;
		border-left: 2px solid transparent;
	}
	.versions a:hover {
		background: var(--raise);
	}
	.versions a.current {
		border-left-color: var(--gold);
		background: var(--raise);
		color: var(--gold);
	}
	.versions a.empty {
		opacity: 0.35;
	}
	.versions .v {
		font-family: var(--display);
		font-size: 1rem;
	}
	.versions .d {
		color: var(--muted);
		font-size: 0.78rem;
		white-space: nowrap;
	}

	/* The filters */
	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 20px;
		margin-bottom: 12px;
	}
	.filters label {
		display: flex;
		align-items: center;
		gap: 10px;
		color: var(--muted);
		font-size: 0.9rem;
	}
	select {
		min-height: 40px;
		padding: 6px 10px;
		font: inherit;
		font-size: 0.95rem;
		color: var(--text);
		background: var(--slot);
		border: 0;
		border-radius: 0;
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.kinds {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip,
	.reset {
		min-height: 36px;
		padding: 6px 12px;
		font: 500 0.88rem var(--body);
		color: var(--muted);
		background: var(--raise);
		border: 0;
		cursor: pointer;
		box-shadow:
			inset 2px 2px 0 var(--bevel-hi),
			inset -2px -2px 0 var(--bevel-lo);
	}
	.chip:hover,
	.reset:hover {
		color: var(--text);
		background: var(--raise-hover);
	}
	.chip[aria-pressed='true'] {
		color: var(--ink-on-gold);
		background: var(--gold);
		box-shadow:
			inset 2px 2px 0 var(--gold-hi),
			inset -2px -2px 0 var(--gold-lo);
	}
	.reset {
		margin-left: auto;
		background: transparent;
		box-shadow: none;
		text-decoration: underline;
	}
	.hint {
		margin: 0 0 12px;
		color: var(--muted);
		font-size: 0.88rem;
	}

	/* A version */
	.version {
		padding: clamp(28px, 4vw, 44px) 0;
		border-bottom: 1px solid var(--line);
	}
	.version.next {
		margin-top: 12px;
		padding: clamp(18px, 2.4vw, 26px);
		background: var(--panel);
		border: 1px dashed var(--teal);
	}
	.pending summary {
		display: inline-flex;
		align-items: center;
		min-height: 40px;
		margin-top: 16px;
		padding: 8px 16px;
		font-weight: 600;
		font-size: 0.92rem;
		background: var(--raise);
		cursor: pointer;
		box-shadow:
			inset 2px 2px 0 var(--bevel-hi),
			inset -2px -2px 0 var(--bevel-lo);
	}
	.pending summary:hover {
		background: var(--raise-hover);
	}
	.pending[open] summary {
		display: none;
	}
	.version[hidden],
	.kind[hidden],
	.area[hidden] {
		display: none;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
	}
	.version h2 {
		margin: 0;
		font-size: clamp(1.9rem, 4vw, 2.6rem);
	}
	.version.next h2 {
		font-size: clamp(1.4rem, 3vw, 1.8rem);
	}
	.version h2 a {
		color: var(--text);
		text-decoration: none;
	}
	.version h2 a:hover {
		color: var(--gold);
	}
	.meta {
		margin: 8px 0 0;
		color: var(--muted);
		font-size: 0.95rem;
	}
	.sep {
		margin: 0 4px;
		opacity: 0.6;
	}
	.warn {
		margin: 6px 0 0;
		color: var(--gold);
		font-size: 0.9rem;
	}
	.summary {
		max-width: 72ch;
		margin-top: 14px;
		font-size: 1.08rem;
		color: #d9d3c5;
	}
	.summary :global(p) {
		margin: 0 0 10px;
	}

	/* A kind and its areas */
	.kind {
		margin-top: 28px;
	}
	.kind h3 {
		display: flex;
		align-items: center;
		gap: 10px;
		margin: 0 0 6px;
		font-size: 1.35rem;
	}
	.k::before {
		content: '';
		display: inline-block;
		width: 10px;
		height: 10px;
		margin-right: 10px;
		vertical-align: 2px;
		background: var(--muted);
	}
	.k-new::before {
		background: var(--green);
	}
	.k-fixes::before {
		background: var(--teal);
	}
	.k-balance::before {
		background: var(--gold);
	}
	.k-mods::before {
		background: #b48ce8;
	}
	.k-performance::before {
		background: var(--red);
	}
	.count {
		padding: 1px 8px;
		color: var(--muted);
		background: var(--raise);
		font: 500 0.8rem var(--body);
	}
	.area {
		margin-top: 16px;
		scroll-margin-top: calc(var(--header-h) + 16px);
	}
	h4 {
		margin: 0 0 4px;
		font-family: var(--body);
		font-size: 0.82rem;
		font-weight: 650;
		letter-spacing: 0.06em;
		text-transform: uppercase;
	}
	h4 a {
		color: var(--teal);
		text-decoration: none;
	}
	h4 a:hover {
		text-decoration: underline;
	}

	/* The Markdown of the notes */
	.notes {
		max-width: 80ch;
		font-size: 0.98rem;
	}
	.notes :global(ul) {
		margin: 0;
		padding-left: 1.2em;
	}
	.notes :global(li) {
		margin: 6px 0;
		padding-left: 4px;
	}
	.notes :global(li::marker) {
		color: var(--bevel-hi);
	}
	.notes :global(li:target) {
		background: rgb(240 181 74 / 0.08);
		outline: 1px solid var(--gold-lo);
		outline-offset: 4px;
	}
	.notes :global(p) {
		margin: 0 0 8px;
	}
	.notes :global(code),
	.summary :global(code) {
		padding: 0.05em 0.35em;
		font-family: var(--mono);
		font-size: 0.88em;
		background: var(--slot);
		border: 1px solid var(--line);
	}
	.notes :global(pre) {
		overflow-x: auto;
		padding: 12px;
		background: var(--slot);
		border: 1px solid var(--line);
	}
	.notes :global(pre code) {
		border: 0;
		padding: 0;
	}

	@media (max-width: 860px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
			gap: 16px;
		}
		.band {
			padding-top: 0;
		}
		/* A scroller of the versions under the header */
		.versions {
			top: var(--header-h);
			z-index: 10;
			max-height: none;
			margin-inline: calc(-1 * var(--gutter));
			overflow-x: auto;
			overflow-y: hidden;
			border-inline: 0;
			border-top: 0;
		}
		.versions ol {
			display: flex;
			gap: 4px;
			width: max-content;
			padding: 6px var(--gutter);
		}
		.versions a {
			flex-direction: column;
			align-items: flex-start;
			gap: 0;
			padding: 4px 12px;
			border-left: 0;
			border-bottom: 2px solid transparent;
		}
		.versions a.current {
			border-bottom-color: var(--gold);
		}
		.versions .d {
			font-size: 0.72rem;
		}
		.filters label {
			flex: 1 1 100%;
		}
		select {
			flex: 1;
			min-width: 0;
		}
	}
</style>
