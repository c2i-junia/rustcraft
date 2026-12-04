<script lang="ts">
	import { PageHeader } from '#lib/ui/index.ts';
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input, InputClear, InputGroup } from '@ui-sdk/svelte/input';
	import { api, messageOf, type AuditItem } from '#lib/api/index.ts';
	import AuditTable from '#lib/components/AuditTable.svelte';
	import FilterSelect from '#lib/components/FilterSelect.svelte';
	import { onTopics } from '#lib/live.svelte.ts';
	import { setQuery } from '#lib/url.ts';

	const PAGE_SIZE = 50;

	// The actions known here, then those the log holds (`/audit/facets`): the lots after these
	// (the official server, the players, the machine) add theirs.
	const known = [
		'signup',
		'login',
		'login_failed',
		'password_changed',
		'recovery_used',
		'certificate_issued',
		'account_deleted',
		'admin_login',
		'admin_login_refused',
		'admin_logout',
		'role_granted',
		'role_revoked',
		'realm_quota_set',
		'suspended',
		'unsuspended',
		'password_reset',
		'sessions_ended',
		'realm_stopped',
		'realm_archived',
		'network_config_published',
		'network_lobby_woken',
		'network_warned',
		'network_muted',
		'network_announcement_created',
		'network_announcement_stopped',
		'network_record_removed'
	];

	let facets = $state<{ actions: string[]; actors: string[] }>({ actions: [], actors: [] });
	async function loadFacets() {
		try {
			facets = await api.auditFacets();
		} catch {
			// the filters keep the actions known here
		}
	}

	const accountFilter = $derived(page.url.searchParams.get('account') ?? '');
	const action = $derived(page.url.searchParams.get('action') ?? 'all');
	const actor = $derived(page.url.searchParams.get('actor') ?? 'all');

	const actionItems = $derived.by(() => {
		const all = new Set([...known, ...facets.actions]);
		if (action !== 'all') all.add(action);
		return [
			{ value: 'all', label: 'Any action' },
			...[...all].sort().map((name) => ({ value: name, label: name }))
		];
	});
	const actorItems = $derived.by(() => {
		const all = [...facets.actors];
		if (actor !== 'all' && !all.includes(actor)) all.push(actor);
		return [{ value: 'all', label: 'Anyone' }, ...all.map((name) => ({ value: name, label: name }))];
	});

	// svelte-ignore state_referenced_locally
	let accountText = $state(accountFilter);
	let entries = $state<AuditItem[]>([]);
	let nextBefore = $state<number | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function fetchPage(before?: number) {
		const ticket = ++latest;
		loading = true;
		try {
			const result = await api.audit({
				account: accountFilter || undefined,
				action: action === 'all' ? undefined : action,
				actor: actor === 'all' ? undefined : actor,
				before,
				limit: PAGE_SIZE
			});
			if (ticket !== latest) return;
			entries = before === undefined ? result.entries : [...entries, ...result.entries];
			nextBefore = result.next_before;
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
		fetchPage();
	});

	onMount(loadFacets);
	// what an admin does elsewhere comes in at once
	onTopics(['accounts', 'network', 'config', 'realms', 'reports', 'update'], () => {
		fetchPage();
		loadFacets();
	});

	let timer: ReturnType<typeof setTimeout> | undefined;
	// A search typed just before leaving must not land in the next page's URL.
	onDestroy(() => clearTimeout(timer));
	function typed(value: string) {
		clearTimeout(timer);
		timer = setTimeout(() => setQuery({ account: value.trim() }), 300);
	}
</script>

<svelte:head>
	<title>Log · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Log"
		mode="hub"
		subtitle="Everything anyone did through this admin, the command line or the game's Update screen. Nothing here can be edited."
	>
		{#snippet actions()}<Button onclick={() => fetchPage()}>Refresh</Button>{/snippet}
	</PageHeader>

	<section class="card flush">
		<form class="filters" role="search" onsubmit={(event) => event.preventDefault()}>
			<Field class="grow">
				<FieldLabel>Account</FieldLabel>
				<InputGroup>
					<Input
						type="search"
						bind:value={accountText}
						onValueChange={typed}
						placeholder="Exact username or account id"
						autocomplete="off"
						spellcheck={false}
					/>
					<InputClear aria-label="Clear the account" />
				</InputGroup>
			</Field>
			<FilterSelect
				label="Action"
				items={actionItems}
				value={action}
				onchange={(next) => setQuery({ action: next === 'all' ? null : next })}
			/>
			<FilterSelect
				label="By"
				items={actorItems}
				value={actor}
				onchange={(next) => setQuery({ actor: next === 'all' ? null : next })}
			/>
		</form>

		{#if error}
			<p class="empty form-error" role="alert">{error}</p>
		{:else if loading && entries.length === 0}
			<p class="empty" aria-live="polite">Loading…</p>
		{:else}
			<AuditTable {entries} />
		{/if}

		<footer class="table-foot">
			<span aria-live="polite">{entries.length} entr{entries.length === 1 ? 'y' : 'ies'} shown</span>
			{#if nextBefore !== null}
				<Button onclick={() => fetchPage(nextBefore ?? undefined)} disabled={loading}>
					{loading ? 'Loading…' : 'Load more'}
				</Button>
			{/if}
		</footer>
	</section>
</div>
