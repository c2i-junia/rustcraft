<!-- The square dot of a mode, or of any color. Decorative unless it has a `label`. -->
<script lang="ts">
	import { modeColor, type Mode } from './modes.ts';

	let {
		mode = 'plain',
		color,
		size = 9,
		label
	}: {
		mode?: Mode;
		/** Any CSS color, instead of the mode's. */
		color?: string;
		size?: number;
		/** Said by screen readers; without it the dot is hidden from them. */
		label?: string;
	} = $props();
</script>

<span
	class="dot"
	style:width="{size}px"
	style:height="{size}px"
	style:background={color ?? modeColor(mode)}
	role={label ? 'img' : undefined}
	aria-label={label}
	aria-hidden={label ? undefined : 'true'}
></span>

<style>
	.dot {
		display: inline-block;
		flex: none;
		vertical-align: middle;
	}
</style>
