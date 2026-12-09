<!-- A filter that is on or off (`aria-pressed`): `Errors`, `Last 24 hours`. Several side by
     side make a filter bar; for one-of-many, set `pressed` from the chosen value. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		pressed = $bindable(false),
		color = 'var(--mode-invites)',
		count,
		dot,
		onclick,
		children
	}: {
		pressed?: boolean;
		/** The border of a pressed chip; its ground is a tint of it. */
		color?: string;
		/** A number after the label. */
		count?: number;
		/** A square dot before the label, of this color (a mode). */
		dot?: string;
		/** Called after `pressed` flips; without it the chip only toggles. */
		onclick?: (pressed: boolean) => void;
		children: Snippet;
	} = $props();
</script>

<button
	type="button"
	class="chip"
	aria-pressed={pressed}
	style:--chip-on={color}
	onclick={() => {
		pressed = !pressed;
		onclick?.(pressed);
	}}
>
	{#if dot}<span class="dot" aria-hidden="true" style:background={dot}></span>{/if}
	{@render children()}
	{#if count !== undefined}<span class="count">{count}</span>{/if}
</button>

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		min-height: 32px;
		padding: 0 12px;
		border: 1px solid var(--line-strong);
		border-radius: 0;
		background: transparent;
		color: var(--fg-2);
		font: inherit;
		font-family: var(--display);
		font-size: 0.8125rem;
		cursor: pointer;
	}
	.chip:hover {
		color: var(--fg);
		border-color: var(--muted);
	}
	.chip[aria-pressed='true'] {
		border-color: var(--chip-on);
		background: color-mix(in oklab, var(--chip-on) 18%, var(--bg));
		color: var(--fg-strong);
	}
	.dot {
		flex: none;
		width: 9px;
		height: 9px;
	}
	.count {
		font-family: var(--mono);
		font-size: 0.6875rem;
		color: var(--muted);
	}
</style>
