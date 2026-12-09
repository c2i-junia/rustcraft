<!-- A panel (a card): a square box with a 2px border, its title, and what it holds. With `href`
     the whole panel is one link, like the tiles of the Map. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let uid = $props.id();

	let {
		title,
		level = 2,
		count,
		note,
		tone = 'default',
		href,
		flush = false,
		label,
		class: className = '',
		aside,
		footer,
		children
	}: {
		title?: string;
		/** The heading's level: 2 on a page, 3 inside another panel. */
		level?: 2 | 3;
		/** A number after the title, muted: `Needs attention 3`. */
		count?: number | string;
		/** A short muted text on the right of the title. */
		note?: string;
		/** `warn` draws the border in ember (`CI of main` failing), `danger` in red. */
		tone?: 'default' | 'warn' | 'danger';
		/** The whole panel is a link there. */
		href?: string;
		/** No padding: for a table that runs to the edges. */
		flush?: boolean;
		/** The accessible name of a panel without a title. */
		label?: string;
		class?: string;
		/** On the right of the title: a button, a filter. */
		aside?: Snippet;
		/** A small muted text at the bottom. */
		footer?: Snippet;
		children?: Snippet;
	} = $props();

	const titleId = `${uid}-title`;
</script>

{#snippet head()}
	{#if title || aside || note}
		<div class="head">
			{#if title}
				<svelte:element this={href ? 'span' : `h${level}`} id={titleId} class="title"
					>{title}{#if count !== undefined}
						<span class="count">{count}</span>{/if}</svelte:element
				>
			{/if}
			{#if note}<span class="note">{note}</span>{/if}
			{#if aside}<div class="aside">{@render aside()}</div>{/if}
		</div>
	{/if}
	{#if children}{@render children()}{/if}
	{#if footer}<div class="foot">{@render footer()}</div>{/if}
{/snippet}

{#if href}
	<a {href} class="panel link {className}" data-tone={tone} class:flush aria-label={label}>{@render head()}</a>
{:else}
	<section
		class="panel {className}"
		data-tone={tone}
		class:flush
		aria-labelledby={title ? titleId : undefined}
		aria-label={title ? undefined : label}
	>
		{@render head()}
	</section>
{/if}

<style>
	.panel {
		display: flex;
		flex-direction: column;
		gap: 12px;
		min-width: 0;
		padding: 16px;
		border: 2px solid var(--line);
		background: var(--surface);
		color: var(--fg);
	}
	.panel[data-tone='warn'] {
		border-color: var(--warn-line);
	}
	.panel[data-tone='danger'] {
		border-color: var(--danger-line);
	}
	.flush {
		padding: 0;
		gap: 0;
	}
	.flush > .head {
		padding: 14px 16px;
		border-bottom: 1px solid var(--line-soft);
	}
	.flush > .foot {
		padding: 10px 16px;
	}
	.link {
		text-decoration: none;
	}
	.link:hover {
		border-color: var(--line-strong);
		background: var(--surface-hover);
		color: var(--fg);
		text-decoration: none;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
	}
	.title {
		margin: 0;
		font-family: var(--display);
		font-size: 1rem;
		font-weight: 600;
		line-height: 1.25;
	}
	h3.title {
		font-size: 0.9375rem;
	}
	/* Svelte drops the space before the count: the margin puts it back. */
	.count {
		margin-inline-start: 0.4em;
		color: var(--muted);
		font-weight: 500;
	}
	.note {
		font-size: 0.75rem;
		color: var(--muted);
	}
	.aside {
		margin-inline-start: auto;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.foot {
		font-size: 0.75rem;
		color: var(--muted);
	}
</style>
