<!--
	The head of a page of the site: its <title> and description, and a band with its title over an
	optional picture of the game. Every page but the home page opens with one.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		title,
		description,
		kicker,
		image,
		children
	}: {
		title: string;
		description: string;
		kicker?: string;
		image?: string;
		children?: Snippet;
	} = $props();

	const full = $derived(title === 'Rustcraft' ? title : `${title} – Rustcraft`);
</script>

<svelte:head>
	<title>{full}</title>
	<meta name="description" content={description} />
	<meta property="og:title" content={full} />
	<meta property="og:description" content={description} />
	<meta property="og:site_name" content="Rustcraft" />
</svelte:head>

<section class="page-head" class:pictured={image} style:--image={image ? `url(${image})` : undefined}>
	<div class="wrap">
		{#if kicker}<p class="kicker">{kicker}</p>{/if}
		<h1>{title}</h1>
		<p class="lead">{description}</p>
		{#if children}<div class="more">{@render children()}</div>{/if}
	</div>
</section>

<style>
	.page-head {
		position: relative;
		padding: clamp(48px, 7vw, 96px) var(--gutter) clamp(32px, 4vw, 56px);
		background: var(--panel);
		border-bottom: 1px solid var(--line);
	}
	.page-head.pictured {
		background:
			linear-gradient(180deg, rgb(11 12 16 / 0.35), rgb(11 12 16 / 0.92)),
			var(--image) center / cover;
		padding-top: clamp(96px, 14vw, 180px);
	}
	h1 {
		margin: 0 0 12px;
		font-size: clamp(2.2rem, 5vw, 3.4rem);
	}
	.lead {
		margin: 0;
		color: #d4cec0;
	}
	.more {
		margin-top: 20px;
		display: flex;
		gap: 10px;
		flex-wrap: wrap;
	}
</style>
