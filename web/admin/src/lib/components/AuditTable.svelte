<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import { resolve } from '$app/paths';
	import type { AuditItem } from '#lib/api/index.ts';
	import { detailPairs } from '#lib/format.ts';
	import { actorName, areaOf, TOLD, whatOf } from '#lib/audit.ts';
	import { hunksOf } from '#lib/api/official.ts';
	import Diff from './network/Diff.svelte';
	import Time from './Time.svelte';

	let {
		entries,
		showAccount = true,
		label = 'Audit log'
	}: { entries: AuditItem[]; showAccount?: boolean; label?: string } = $props();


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

	const columns = 5;

	/** The details a sentence does not already tell. */
	function details(entry: AuditItem): [string, string][] {
		return detailPairs(
			Object.fromEntries(Object.entries(entry.details).filter(([key]) => !TOLD.has(key)))
		);
	}
</script>

{#if entries.length === 0}
	<p class="empty">Nothing recorded yet.</p>
{:else}
	<div class="table-wrap">
		<table class="audit" aria-label={label}>
			<thead>
				<tr>
					<th scope="col">When</th>
					<th scope="col">Who</th>
					<th scope="col">Area</th>
					<th scope="col">What</th>
					<th scope="col">Details</th>
				</tr>
			</thead>
			<tbody>
				{#each entries as entry (entry.id)}
					{@const diff = diffOf(entry)}
					{@const who = actorName(entry)}
					{@const area = areaOf(entry.area)}
					<tr>
						<td class="when nowrap"><Time at={entry.at} /></td>
						<td class="by">
							<span class="who">{who.name}</span>{#if who.role}<span class="faint role"> · {who.role}</span>{/if}
						</td>
						<td class="area nowrap">
							{#if area}<span class="swatch" aria-hidden="true" style:background={area.color}></span>{area.label}{:else}<span class="faint">—</span>{/if}
						</td>
						<td class="what">
							<span title={entry.action}>
								{#each whatOf(entry) as part, index (index)}{#if part.account && entry.account_id && entry.username && showAccount}<a
											href={resolve('/players/[id]', { id: entry.account_id })}>{part.text}</a
										>{:else}{part.text}{/if}{/each}
							</span>
						</td>
						<td class="details">
							{#each details(entry) as [key, value] (key)}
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
	.swatch {
		display: inline-block;
		width: 9px;
		height: 9px;
		margin-right: 7px;
	}
	.who {
		font-weight: 500;
	}
	.role {
		font-size: 12px;
	}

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
