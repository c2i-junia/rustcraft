<!-- A short uppercase level: `Warning`, `Notice`, `Scheduled`. A Pill without a dot, louder. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Tone } from './modes.ts';

	let { tone = 'off', children }: { tone?: Tone; children: Snippet } = $props();
</script>

<span class="tag" data-tone={tone}>{@render children()}</span>

<style>
	.tag {
		display: inline-block;
		padding: 1px 7px;
		font-size: 0.6875rem;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		white-space: nowrap;
	}
	.tag[data-tone='ok'] {
		background: var(--ok-bg);
		color: var(--ok);
	}
	.tag[data-tone='warn'] {
		background: var(--warn-bg);
		color: var(--warn);
	}
	.tag[data-tone='info'] {
		background: var(--info-bg);
		color: var(--info);
	}
	.tag[data-tone='off'] {
		background: var(--off-bg);
		color: var(--off);
	}
	.tag[data-tone='danger'] {
		background: var(--danger-bg);
		color: var(--danger);
	}
</style>
