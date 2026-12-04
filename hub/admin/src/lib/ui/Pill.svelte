<!-- A state: a tinted label with its dot. `Lobby open`, `1 failed`, `Muted`. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { toneDot, type Tone } from './modes.ts';

	let {
		tone = 'off',
		size = 'md',
		dot = true,
		children
	}: {
		tone?: Tone;
		/** `lg` for the state at the top of a page. */
		size?: 'md' | 'lg';
		dot?: boolean;
		children: Snippet;
	} = $props();
</script>

<span class="pill" data-tone={tone} data-size={size}>
	{#if dot}<span class="dot" aria-hidden="true" style:background={toneDot(tone)}></span>{/if}
	{@render children()}
</span>

<style>
	.pill {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 2px 9px;
		font-size: 0.75rem;
		font-weight: 500;
		line-height: 1.35;
		white-space: nowrap;
	}
	.pill[data-size='lg'] {
		gap: 7px;
		padding: 4px 12px;
		font-size: 0.875rem;
		font-weight: 600;
	}
	.dot {
		flex: none;
		width: 7px;
		height: 7px;
	}
	.pill[data-size='lg'] .dot {
		width: 8px;
		height: 8px;
	}
	.pill[data-tone='ok'] {
		background: var(--ok-bg);
		color: var(--ok);
	}
	.pill[data-tone='warn'] {
		background: var(--warn-bg);
		color: var(--warn);
	}
	.pill[data-tone='info'] {
		background: var(--info-bg);
		color: var(--info);
	}
	.pill[data-tone='off'] {
		background: var(--off-bg);
		color: var(--off);
	}
	.pill[data-tone='danger'] {
		background: var(--danger-bg);
		color: var(--danger);
	}
</style>
