<!-- A list of what happened, newest first: the time, a colored point, the text. `Today` on the
     Map, a player's history, the Log. -->
<script lang="ts" module>
	import type { Tone } from './modes.ts';

	export interface TimelineEntry {
		/** A stable key: the row's id. */
		key: string | number;
		/** The time as shown: `20:31`, `Mon 19:42`. */
		at: string;
		/** The full date, for the tooltip and screen readers (ISO or words). */
		when?: string;
		text: string;
		/** The point's color: a tone, or any CSS color (a mode's). */
		tone?: Tone;
		color?: string;
		/** The text is a link there. */
		href?: string;
	}
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import { toneDot } from './modes.ts';

	let {
		entries,
		empty = 'Nothing yet.',
		row
	}: {
		entries: TimelineEntry[];
		/** Said when there is no entry. */
		empty?: string;
		/** Draws the text of an entry instead of `text`. */
		row?: Snippet<[TimelineEntry]>;
	} = $props();
</script>

{#if entries.length === 0}
	<p class="empty-line">{empty}</p>
{:else}
	<ol class="timeline">
		{#each entries as entry (entry.key)}
			<li>
				<time class="at" title={entry.when} datetime={entry.when}>{entry.at}</time>
				<span
					class="point"
					aria-hidden="true"
					style:background={entry.color ?? (entry.tone ? toneDot(entry.tone) : 'var(--mode-plain)')}
				></span>
				<span class="text">
					{#if row}{@render row(entry)}
					{:else if entry.href}<a href={entry.href}>{entry.text}</a>
					{:else}{entry.text}{/if}
				</span>
			</li>
		{/each}
	</ol>
{/if}

<style>
	.timeline {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: baseline;
		gap: 12px;
		padding: 9px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.at {
		flex: 0 0 42px;
		font-family: var(--mono);
		font-size: 0.75rem;
		color: var(--muted);
		white-space: nowrap;
	}
	.point {
		flex: none;
		width: 8px;
		height: 8px;
		align-self: center;
	}
	.text {
		flex: 1;
		min-width: 0;
		color: var(--fg-2);
		overflow-wrap: anywhere;
	}
	.empty-line {
		color: var(--muted);
	}
</style>
