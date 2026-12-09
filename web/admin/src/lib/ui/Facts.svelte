<!-- A strip of short facts, each a small uppercase label over a dot and a value: `Build ·
     86a9b7d = main`. On a mode's band (`band="hub"`) it is the Map's hub strip or the
     Machine's release strip. -->
<script lang="ts" module>
	import type { Tone } from './modes.ts';

	export interface Fact {
		label: string;
		value: string;
		/** The dot's tone; no dot without one or `color`. */
		tone?: Tone;
		color?: string;
	}
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import { modeBackground, toneDot, type Mode } from './modes.ts';

	let {
		facts,
		band,
		label,
		href,
		lead
	}: {
		facts: Fact[];
		/** The mode whose band it sits on. */
		band?: Mode;
		/** The accessible name of the strip. */
		label?: string;
		/** The whole strip is a link there. */
		href?: string;
		/** First, before the facts: a title and a sentence. */
		lead?: Snippet;
	} = $props();
</script>

<svelte:element
	this={href ? 'a' : 'section'}
	{href}
	class="facts"
	class:link={href}
	data-band={band}
	style:background={band ? modeBackground(band) : undefined}
	aria-label={label}
>
	{#if lead}<div class="lead">{@render lead()}</div>{/if}
	{#each facts as fact (fact.label)}
		<div class="fact">
			<div class="label">{fact.label}</div>
			<div class="value">
				{#if fact.tone || fact.color}<span
						class="dot"
						aria-hidden="true"
						style:background={fact.color ?? toneDot(fact.tone!)}
					></span>{/if}<span>{fact.value}</span>
			</div>
		</div>
	{/each}
</svelte:element>

<style>
	.facts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 32px;
		padding: 16px 20px;
		color: var(--fg);
	}
	.facts:not([data-band]) {
		border: 2px solid var(--line);
		background: var(--surface);
	}
	.link {
		text-decoration: none;
	}
	.link:hover {
		color: var(--fg);
		text-decoration: none;
		filter: brightness(1.12);
	}
	.lead {
		flex: 0 0 auto;
	}
	.fact {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	.label {
		font-size: 0.6875rem;
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--muted);
	}
	[data-band='hub'] .label {
		color: var(--mode-hub-fg);
	}
	.value {
		display: flex;
		align-items: center;
		gap: 7px;
		font-weight: 500;
	}
	.dot {
		flex: none;
		width: 8px;
		height: 8px;
	}
</style>
