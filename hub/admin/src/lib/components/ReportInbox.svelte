<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf, type AccountRef, type Case, type MuteItem } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import { place, plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import ActionButton from './ActionButton.svelte';
	import Badge from './Badge.svelte';
	import ChatExtract from './ChatExtract.svelte';
	import SanctionDialog from './SanctionDialog.svelte';
	import Time from './Time.svelte';

	/** The open reports, by player reported, the gravest first, and the players muted now. */

	let cases = $state<Case[]>([]);
	let mutes = $state<MuteItem[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	/** The players whose reports are unfolded. */
	let unfolded = $state<Record<string, boolean>>({});

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const inbox = await api.inbox();
			if (ticket !== latest) return;
			cases = inbox.cases;
			mutes = inbox.mutes;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	onMount(load);
	onTopics(['reports', 'accounts'], load);

	const severityTone = { high: 'danger', medium: 'warn', low: 'muted' } as const;

	// Sanctions

	let dialog = $state<{ kind: 'warn' | 'mute'; case: Case } | null>(null);
	let dialogOpen = $state(false);

	function sanction(kind: 'warn' | 'mute', item: Case) {
		dialog = { kind, case: item };
		dialogOpen = true;
	}

	async function dismiss(item: Case) {
		const name = item.reported.username;
		const ok = await ask({
			title: `Dismiss the reports about ${name}?`,
			description: `${plural(item.reports.length, 'open report')} leave the inbox. They stay in ${name}'s file.`,
			confirmLabel: 'Dismiss',
			run: () => api.dismissReports(item.reported.id)
		});
		if (ok) {
			toast.success(`The reports about ${name} are dismissed.`);
			await load();
		}
	}

	async function unmute(account: AccountRef) {
		const ok = await ask({
			title: `Unmute ${account.username}?`,
			description: 'They can chat on the official network again, within a minute.',
			confirmLabel: 'Unmute',
			run: () => api.unmute(account.id)
		});
		if (ok) {
			toast.success(`${account.username} can chat again.`);
			await load();
		}
	}

	function file(account: AccountRef) {
		return goto(resolve('/players/[id]', { id: account.id }));
	}

	// Sanctioning asks first, as the buttons do.
	useCommands('inbox', () =>
		cases.flatMap((item) => {
			const name = item.reported.username;
			const group = 'Reports';
			const hint = plural(item.reporters, 'reporter');
			return [
				{ id: `inbox:file:${item.reported.id}`, label: `Open ${name}'s file`, group, hint, run: () => file(item.reported) },
				{ id: `inbox:warn:${item.reported.id}`, label: `Warn ${name}`, group, hint, run: () => sanction('warn', item) },
				...(item.mute
					? []
					: [{ id: `inbox:mute:${item.reported.id}`, label: `Mute ${name}`, group, hint, run: () => sanction('mute', item) }]),
				{
					id: `inbox:dismiss:${item.reported.id}`,
					label: `Dismiss the reports about ${name}`,
					group,
					hint,
					keywords: ['resolve', 'close'],
					run: () => dismiss(item)
				}
			];
		})
	);
</script>

<section class="card flush" aria-labelledby="inbox-title" id="reports">
	<header>
		<h2 id="inbox-title">Reports</h2>
		{#if cases.length > 0}<Badge tone="warn">{plural(cases.length, 'player')} reported</Badge>{/if}
	</header>
	{#if error}
		<p class="empty form-error" role="alert">{error}</p>
	{:else if loading}
		<p class="empty" aria-live="polite">Loading…</p>
	{:else if cases.length === 0}
		<p class="empty">No open report.</p>
	{:else}
		<ul class="cases" aria-label="Players reported">
			{#each cases as item (item.reported.id)}
				{@const last = item.reports[0]}
				<li class="case">
					<div class="case-head">
						<div class="who">
							<Badge tone={severityTone[item.severity]}>{item.severity}</Badge>
							<a href={resolve('/players/[id]', { id: item.reported.id })}>{item.reported.username}</a>
							{#if item.status === 'suspended'}<Badge tone="danger">suspended</Badge>{/if}
							{#if item.mute}
								<Badge tone="warn"
									>muted{#if item.mute.expires_at}&nbsp;until <Time at={item.mute.expires_at} />{/if}</Badge
								>
							{/if}
						</div>
						<div class="actions">
							<ActionButton onclick={() => sanction('warn', item)}>Warn…</ActionButton>
							{#if !item.mute}
								<ActionButton variant="destructive" onclick={() => sanction('mute', item)}>Mute…</ActionButton>
							{/if}
							<ActionButton onclick={() => file(item.reported)}>File</ActionButton>
							<ActionButton onclick={() => dismiss(item)}>Dismiss</ActionButton>
						</div>
					</div>
					<p class="summary">
						<span class="reason">“{last.reason}”</span>
						<span class="muted">
							{plural(item.reporters, 'reporter')} · {plural(item.reports.length, 'open report')} ·
							{item.week} in 7 days · {place(last.place)} · <Time at={item.latest_at} />
						</span>
					</p>
					<button
						class="unfold"
						type="button"
						aria-expanded={unfolded[item.reported.id] ?? false}
						onclick={() => (unfolded[item.reported.id] = !unfolded[item.reported.id])}
						>{unfolded[item.reported.id] ? 'Hide the reports' : 'Read the reports'}</button
					>
					{#if unfolded[item.reported.id]}
						<ol class="reports">
							{#each item.reports as report (report.id)}
								<li>
									<p>
										<a href={resolve('/players/[id]', { id: report.reporter.id })}>{report.reporter.username}</a>:
										“{report.reason}”
										<span class="muted">· {place(report.place)} · <Time at={report.created_at} /></span>
									</p>
									{#if report.has_chat}
										<ChatExtract reportId={report.id} reported={item.reported.username} />
									{/if}
								</li>
							{/each}
						</ol>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if mutes.length > 0}
		<div class="table-wrap">
			<table aria-label="Muted now">
				<caption>Muted now</caption>
				<thead>
					<tr>
						<th scope="col">Player</th>
						<th scope="col">Reason</th>
						<th scope="col">Until</th>
						<th scope="col" class="hide-sm">By</th>
						<th scope="col"><span class="visually-hidden">Actions</span></th>
					</tr>
				</thead>
				<tbody>
					{#each mutes as mute (mute.account.id)}
						<tr>
							<td><a href={resolve('/players/[id]', { id: mute.account.id })}>{mute.account.username}</a></td>
							<td class="reason-cell">{mute.reason ?? '—'}</td>
							<td class="nowrap">
								{#if mute.expires_at}<Time at={mute.expires_at} />{:else}<span class="faint">unmuted by hand</span>{/if}
							</td>
							<td class="hide-sm">{mute.muted_by}</td>
							<td class="actions"><ActionButton onclick={() => unmute(mute.account)}>Unmute</ActionButton></td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</section>

{#if dialog}
	<SanctionDialog
		bind:open={dialogOpen}
		kind={dialog.kind}
		account={dialog.case.reported}
		openReports={dialog.case.reports.length}
		reason={dialog.case.reports[0]?.reason ?? ''}
		ondone={load}
	/>
{/if}

<style>
	.cases {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.case {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 12px 16px;
		border-top: 1px solid var(--line);
	}
	.case:first-child {
		border-top: none;
	}
	.case-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}
	.who {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		font-weight: 600;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.summary {
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 10px;
	}
	.summary .reason {
		overflow-wrap: anywhere;
	}
	.unfold {
		align-self: flex-start;
		padding: 0;
		border: none;
		background: none;
		color: var(--accent, inherit);
		font: inherit;
		font-size: 0.875rem;
		text-decoration: underline;
		cursor: pointer;
	}
	.reports {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin: 0;
		padding-inline-start: 18px;
	}
	.reports p {
		margin: 0 0 4px;
		overflow-wrap: anywhere;
	}
	caption {
		padding: 12px 16px 4px;
		text-align: start;
		font-weight: 600;
	}
	.reason-cell {
		max-width: 32ch;
		overflow-wrap: anywhere;
	}
</style>
