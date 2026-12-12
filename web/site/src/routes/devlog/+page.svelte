<!-- The devlog: notes from the development, newest first (src/content/devlog/). -->
<script lang="ts">
	import PageHead from '$ui/PageHead.svelte';
	import { longDate } from '#lib/dates.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head>
	<link rel="alternate" type="application/atom+xml" title="Rustcraft devlog" href="/devlog.xml" />
</svelte:head>

<PageHead
	title="Devlog"
	kicker="From the development"
	description="Posts about what is being built, why, and what a version brings. For every change of every version, see the changelog."
>
	<a class="btn" href="/changelog/">Changelog</a>
	<a class="btn" href="/devlog.xml">Atom feed</a>
</PageHead>

<section class="band">
	<div class="wrap">
		{#if data.posts.length === 0}
			<div class="panel empty">
				<h2>No posts yet</h2>
				<p>
					The first posts are being written. Until then, the <a href="/changelog/">changelog</a> lists
					what each version adds, and the <a href="/community/">Discord</a> follows the work day to day.
				</p>
			</div>
		{:else}
			<ol class="posts">
				{#each data.posts as post, i (post.slug)}
					<li class:first={i === 0}>
						<a class="panel post" href="/devlog/{post.slug}/">
							<time datetime={post.date}>{longDate(post.date)}</time>
							<h2>{post.title}</h2>
							{#if post.summary}<p>{post.summary}</p>{/if}
							<span class="more">Read the post</span>
							{#if post.draft}<span class="tag gold draft">Draft</span>{/if}
						</a>
					</li>
				{/each}
			</ol>
		{/if}
	</div>
</section>

<style>
	.empty {
		max-width: 680px;
	}
	.empty h2 {
		margin: 0 0 8px;
		font-size: 1.5rem;
	}
	.empty p {
		margin: 0;
		color: var(--muted);
	}
	.posts {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 340px), 1fr));
		gap: 16px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.posts li.first {
		grid-column: 1 / -1;
	}
	.post {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 8px;
		height: 100%;
		color: var(--text);
		text-decoration: none;
	}
	.post:hover {
		border-color: var(--bevel-hi);
	}
	.post:hover h2 {
		color: var(--gold);
	}
	time {
		color: var(--teal);
		font-size: 0.88rem;
	}
	h2 {
		margin: 0;
		font-size: 1.45rem;
	}
	.first h2 {
		font-size: clamp(1.6rem, 3.4vw, 2.2rem);
	}
	.post p {
		margin: 0;
		max-width: 70ch;
		color: var(--muted);
	}
	.more {
		margin-top: auto;
		padding-top: 6px;
		color: var(--gold);
		font-weight: 600;
		font-size: 0.92rem;
	}
	.draft {
		position: absolute;
		top: 16px;
		right: 16px;
	}
</style>
