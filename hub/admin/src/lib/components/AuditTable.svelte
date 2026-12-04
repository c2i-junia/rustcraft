<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import { resolve } from '$app/paths';
	import type { AuditItem } from '#lib/api/index.ts';
	import { detailPairs } from '#lib/format.ts';
	import { hunksOf } from '#lib/api/official.ts';
	import Diff from './network/Diff.svelte';
	import Time from './Time.svelte';

	let {
		entries,
		showAccount = true,
		label = 'Audit log'
	}: { entries: AuditItem[]; showAccount?: boolean; label?: string } = $props();

	const destructive = new Set([
		'suspended',
		'password_reset',
		'sessions_ended',
		'role_revoked',
		'realm_archived',
		'realm_stopped',
		'account_deleted',
		'login_failed',
		'admin_login_refused',
		'network_muted',
		'network_record_removed'
	]);

	/** The rows whose diff is shown. */
	const expanded = new SvelteSet<number>();

	/** The unified diff of a row: a publication of the network's configuration. */
	function diffOf(entry: AuditItem): string | null {
		const diff = entry.details.diff;
		return typeof diff === 'string' && diff.length > 0 ? diff : null;
	}

	function toggle(id: number) {
		if (expanded.has(id)) expanded.delete(id);
		else expanded.add(id);
	}

	const columns = $derived(showAccount ? 5 : 4);
</script>

{#if entries.length === 0}
	<p class="empty">Nothing recorded yet.</p>
{:else}
	<div class="table-wrap">
		<table class="audit" aria-label={label}>
			<thead>
				<tr>
					<th scope="col">When</th>
					<th scope="col">Action</th>
					{#if showAccount}<th scope="col">Account</th>{/if}
					<th scope="col">By</th>
					<th scope="col">Details</th>
				</tr>
			</thead>
			<tbody>
				{#each entries as entry (entry.id)}
					{@const diff = diffOf(entry)}
					<tr>
						<td class="when nowrap"><Time at={entry.at} /></td>
						<td class="act">
							<code class="action" data-tone={destructive.has(entry.action) ? 'danger' : undefined}
								>{entry.action}</code
							>
						</td>
						{#if showAccount}
							<td class="acct">
								{#if entry.account_id && entry.username}
									<a href={resolve('/players/[id]', { id: entry.account_id })}>{entry.username}</a>
								{:else}
									<span class="faint">—</span>
								{/if}
							</td>
						{/if}
						<td class="by mono-small"><span class="phone-only faint by-word">by</span>{entry.actor}</td>
						<td class="details">
							{#each detailPairs(entry.details) as [key, value] (key)}
								<span class="pair"><span class="faint">{key}</span> {value}</span>
							{/each}
							{#if diff}
								<button
									type="button"
									class="diff-toggle"
									aria-expanded={expanded.has(entry.id)}
									onclick={() => toggle(entry.id)}
									>{expanded.has(entry.id) ? 'Hide the diff' : 'Show the diff'}</button
								>
							{/if}
						</td>
					</tr>
					{#if diff && expanded.has(entry.id)}
						<tr class="diff-row">
							<td colspan={columns}><Diff hunks={hunksOf(diff)} /></td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>
	</div>
{/if}

<style>
	.diff-toggle {
		padding: 0;
		border: 0;
		background: none;
		color: var(--info);
		font: inherit;
		text-decoration: underline;
		cursor: pointer;
	}
</style>
