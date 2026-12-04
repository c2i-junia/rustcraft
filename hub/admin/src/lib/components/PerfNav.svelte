<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import FilterSelect from '#lib/components/FilterSelect.svelte';
	import { PERIODS, daysOf } from '#lib/telemetry.ts';
	import { setQuery } from '#lib/url.ts';

	/** Whether the page shows a period, to choose. */
	let { period = true }: { period?: boolean } = $props();

	const days = $derived(daysOf(page.url.searchParams));
	const query = $derived(days === 14 ? '' : `?days=${days}`);

	const views = [
		{ href: '/performance', label: 'Overview', match: (id: string) => id === '/performance' },
		{
			href: '/performance/sessions',
			label: 'Sessions',
			match: (id: string) => id.startsWith('/performance/sessions')
		},
		{
			href: '/performance/culprits',
			label: 'Hitches',
			match: (id: string) => id === '/performance/culprits'
		},
		{
			href: '/performance/machines',
			label: 'Machines',
			match: (id: string) => id === '/performance/machines'
		},
		{
			href: '/performance/servers',
			label: 'Servers',
			match: (id: string) => id.startsWith('/performance/servers')
		}
	] as const;
</script>

<div class="perf-nav">
	<nav aria-label="Performance">
		{#each views as view (view.href)}
			<a
				href={resolve(view.href) + query}
				aria-current={page.route.id && view.match(page.route.id) ? 'page' : undefined}
				>{view.label}</a
			>
		{/each}
	</nav>
	{#if period}
		<FilterSelect
			label="Period"
			items={PERIODS}
			value={String(days)}
			onchange={(next) => setQuery({ days: next === '14' ? null : next })}
		/>
	{/if}
</div>

<style>
	.perf-nav {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		justify-content: space-between;
		gap: 12px 16px;
	}
	nav {
		display: flex;
		flex-wrap: wrap;
		gap: 2px;
		padding: 3px;
		border: 1px solid var(--line);
		border-radius: var(--radius);
		background: var(--surface);
	}
	nav a {
		padding: 6px 12px;
		border-radius: 4px;
		color: var(--muted);
		font-weight: 600;
		font-size: 0.8125rem;
	}
	nav a:hover {
		color: var(--fg);
		text-decoration: none;
		background: var(--surface-2);
	}
	nav a[aria-current='page'] {
		background: var(--accent);
		color: var(--accent-fg);
	}
	@media (max-width: 640px) {
		.perf-nav {
			flex-direction: column;
			align-items: stretch;
		}
		nav {
			/* A percentage width: its tabs scroll, and do not widen the page. */
			width: 100%;
			overflow-x: auto;
			flex-wrap: nowrap;
		}
		nav a {
			white-space: nowrap;
		}
	}
</style>
