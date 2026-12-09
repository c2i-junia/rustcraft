<!-- A table in the admin's style that scrolls sideways on a small screen, instead of squeezing
     its columns. Write <thead>, <tbody>, <th scope="col">, <th scope="row"> inside; cells take
     the classes of app.css (`num`, `actions`, `mono-small`). -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		label,
		minWidth = 600,
		class: className = '',
		children
	}: {
		/** The table's name, for its scroll region and screen readers. */
		label: string;
		/** Below this width (px) the table scrolls instead of narrowing. */
		minWidth?: number;
		class?: string;
		children: Snippet;
	} = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroll region must be reachable by keyboard -->
<div class="table-wrap" role="region" aria-label={label} tabindex="0">
	<table class="ui-table {className}" style:min-width="{minWidth}px">
		{@render children()}
	</table>
</div>

<style>
	.table-wrap:focus-visible {
		outline-offset: -2px;
	}
	.ui-table {
		font-size: 0.8125rem;
	}
</style>
