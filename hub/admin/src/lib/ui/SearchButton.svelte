<!-- A field that opens the command palette (Ctrl K / Cmd K), as in the Map's header. The palette
     itself lives once in the layout. -->
<script lang="ts">
	import { palette } from '#lib/palette.svelte.ts';

	let { label = 'Search a player, a realm, a command', compact = false }: { label?: string; compact?: boolean } =
		$props();

	const mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
</script>

<button type="button" class="search" class:compact onclick={() => (palette.open = true)} aria-keyshortcuts="Control+K Meta+K">
	<svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"
		><circle cx="11" cy="11" r="7"></circle><path d="M20 20l-3.5-3.5"></path></svg
	>
	<span class="label">{label}</span>
	<kbd>{mac ? '⌘K' : 'Ctrl K'}</kbd>
</button>

<style>
	.search {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 40px;
		padding: 0 12px;
		border: 2px solid var(--line);
		border-radius: 0;
		background: var(--surface);
		color: var(--muted);
		font: inherit;
		font-family: var(--display);
		cursor: pointer;
	}
	.search:hover {
		border-color: var(--line-strong);
		color: var(--fg);
	}
	.search svg {
		flex: none;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.compact {
		width: 100%;
		min-height: 36px;
		font-size: 0.8125rem;
	}
	kbd {
		flex: none;
		padding: 1px 6px;
		border: 2px solid var(--line);
		color: var(--fg-2);
		font-family: var(--mono);
		font-size: 0.6875rem;
	}
</style>
