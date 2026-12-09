<!-- A link that looks like a button: it goes somewhere (another page, a filtered view, GitHub)
     instead of doing something. An `external` link opens in a new tab. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLAnchorAttributes } from 'svelte/elements';
	import type { ButtonSize, ButtonVariant } from './Button.svelte';

	let {
		href,
		variant = 'default',
		size = 'md',
		external = false,
		class: className = '',
		children,
		...rest
	}: HTMLAnchorAttributes & {
		href: string;
		variant?: ButtonVariant;
		size?: ButtonSize;
		external?: boolean;
		children: Snippet;
	} = $props();
</script>

<a
	{...rest}
	{href}
	class="btn {className}"
	data-variant={variant}
	data-size={size}
	target={external ? '_blank' : rest.target}
	rel={external ? 'noopener noreferrer' : rest.rel}
	>{@render children()}{#if external}<span aria-hidden="true">&nbsp;↗</span><span
			class="visually-hidden"> (opens in a new tab)</span
		>{/if}</a
>
