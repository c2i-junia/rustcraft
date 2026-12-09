<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input, InputClear, InputGroup } from '@ui-sdk/svelte/input';
	import { Button, PageHeader } from '#lib/ui/index.ts';
	import { messageOf } from '#lib/api/index.ts';
	import { logApi, type Area, type AuditItem } from '#lib/api/log.ts';
	import { actorLabel, AREAS } from '#lib/audit.ts';
	import AuditTable from '#lib/components/AuditTable.svelte';
	import FilterSelect from '#lib/components/FilterSelect.svelte';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import { setQuery } from '#lib/url.ts';

	const PAGE_SIZE = 50;

	let facets = $state<{ actions: string[]; actors: string[] }>({ actions: [], actors: [] });
	async function loadFacets() {
		try {
			facets = await logApi.auditFacets();
		} catch {
			// the filter keeps "Anyone"
		}
	}

	const accountFilter = $derived(page.url.searchParams.get('account') ?? '');
	/** An action asked by a link from elsewhere: shown as a filter that can be removed. */
	const action = $derived(page.url.searchParams.get('action') ?? '');
	const actor = $derived(page.url.searchParams.get('actor') ?? 'all');
	const area = $derived((page.url.searchParams.get('area') ?? '') as Area | '');
	const before = $derived(Number(page.url.searchParams.get('before')) || undefined);

	const actorItems = $derived.by(() => {
		const all = [...facets.actors];
		if (actor !== 'all' && !all.includes(actor)) all.push(actor);
		return [
			{ value: 'all', label: 'Anyone' },
			...all.map((name) => ({ value: name, label: actorLabel(name) }))
		];
	});

	// svelte-ignore state_referenced_locally
	let accountText = $state(accountFilter);
	let entries = $state<AuditItem[]>([]);
	let nextBefore = $state<number | null>(null);
	let matching = $state<number | null>(null);
	let total = $state<number | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function fetchPage() {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await logApi.audit({
				account: accountFilter || undefined,
				action: action || undefined,
				actor: isAdmin() && actor !== 'all' ? actor : undefined,
				area: area || undefined,
				before,
				limit: PAGE_SIZE
			});
			if (ticket !== latest) return;
			entries = result.entries;
			nextBefore = result.next_before;
			matching = result.matching;
			total = result.total;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void accountFilter;
		void action;
		void actor;
		void area;
		void before;
		fetchPage();
	});

	onMount(loadFacets);
	// what is done elsewhere comes in at once, on the newest page
	onTopics(['accounts', 'network', 'config', 'realms', 'reports', 'update', 'invites'], () => {
		if (before === undefined) fetchPage();
		loadFacets();
	});

	let timer: ReturnType<typeof setTimeout> | undefined;
	// A search typed just before leaving must not land in the next page's URL.
	onDestroy(() => clearTimeout(timer));
	function typed(value: string) {
		clearTimeout(timer);
		timer = setTimeout(() => setQuery({ account: value.trim(), before: null }), 300);
	}

	function pick(next: Area | '') {
		setQuery({ area: next || null, before: null });
	}
</script>

<svelte:head>
	<title>Log · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Log"
		mode="hub"
		subtitle={isAdmin()
			? 'Everything anyone did through this admin, the command line or the game’s Update screen. Nothing here can be edited.'
			: 'What you did as a moderator. Nothing here can be edited.'}
	>
		{#snippet actions()}
			{#if isAdmin()}
				<FilterSelect
					label="Done by"
					items={actorItems}
					value={actor}
					onchange={(next) => setQuery({ actor: next === 'all' ? null : next, before: null })}
				/>
			{/if}
			<Field class="fixed">
				<FieldLabel>Player</FieldLabel>
				<InputGroup>
					<Input
						type="search"
						bind:value={accountText}
						onValueChange={typed}
						placeholder="Exact username or id"
						autocomplete="off"
						spellcheck={false}
					/>
					<InputClear aria-label="Clear the player" />
				</InputGroup>
			</Field>
		{/snippet}
	</PageHeader>

	<div class="areas" role="group" aria-label="About">
		{#each [{ id: '' as const, label: 'All', color: 'var(--mode-plain)' }, ...AREAS] as item (item.id)}
			<button type="button" class="area" aria-pressed={area === item.id} onclick={() => pick(item.id)}
				><span class="dot" aria-hidden="true" style:background={item.color}></span>{item.label}</button
			>
		{/each}
		{#if action}
			<button type="button" class="area" aria-pressed="true" onclick={() => setQuery({ action: null, before: null })}
				>Action: {action.replaceAll('_', ' ')} <span aria-hidden="true">×</span><span class="visually-hidden"
					>, remove</span
				></button
			>
		{/if}
	</div>

	<section class="card flush" aria-labelledby="entries-title">
		<header class="head">
			<h2 id="entries-title">
				{matching === null ? 'Entries' : plural(matching, 'entry', 'entries')}
			</h2>
			{#if total !== null}
				<span class="muted small" aria-live="polite"
					>{total}
					{isAdmin() ? 'since the hub opened' : 'of yours in all'} · newest first{#if before}&nbsp;· an older page{/if}</span
				>
			{/if}
		</header>

		{#if error}
			<p class="empty form-error" role="alert">{error}</p>
		{:else if loading && entries.length === 0}
			<p class="empty" aria-live="polite">Loading…</p>
		{:else}
			<AuditTable {entries} />
		{/if}

		<footer class="table-foot">
			<span class="muted small"
				>Actions of the command line show as “admin-cli”, those of a moderator under their name.</span
			>
			<span class="pager">
				{#if before}
					<Button size="sm" onclick={() => setQuery({ before: null })}>Newest</Button>
				{/if}
				{#if nextBefore !== null}
					<Button size="sm" onclick={() => setQuery({ before: nextBefore })} disabled={loading}>
						{loading ? 'Loading…' : 'Older entries'}
					</Button>
				{/if}
			</span>
		</footer>
	</section>
</div>

<style>
	.areas {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.area {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		min-height: 34px;
		padding: 0 12px;
		border: 2px solid var(--line-strong);
		background: var(--surface-2);
		color: var(--fg-2);
		font: inherit;
		font-size: 13px;
		cursor: pointer;
	}
	.area[aria-pressed='true'] {
		border-color: var(--mode-invites);
		background: var(--mode-invites-bg);
		color: var(--fg-strong);
	}
	.dot {
		width: 9px;
		height: 9px;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		justify-content: space-between;
		gap: 4px 12px;
		padding: 14px 16px;
	}
	.head h2 {
		margin: 0;
		font-family: var(--display);
		font-size: 16px;
		font-weight: 600;
	}
	.small {
		font-size: 13px;
	}
	.pager {
		display: flex;
		gap: 8px;
	}
</style>
