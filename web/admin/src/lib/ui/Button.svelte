<!-- A beveled button. `primary` is the one main action of a view (ember orange), `danger` an
     action that ends or removes something. Any attribute of <button> passes through. -->
<script lang="ts" module>
	export type ButtonVariant = 'default' | 'primary' | 'danger';
	export type ButtonSize = 'sm' | 'md' | 'lg';
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';

	let {
		variant = 'default',
		size = 'md',
		type = 'button',
		class: className = '',
		children,
		...rest
	}: HTMLButtonAttributes & {
		variant?: ButtonVariant;
		/** `sm` in a row of a table or a tile, `lg` in a page's header. */
		size?: ButtonSize;
		children: Snippet;
	} = $props();
</script>

<button {...rest} {type} class="btn {className}" data-variant={variant} data-size={size}
	>{@render children()}</button
>
