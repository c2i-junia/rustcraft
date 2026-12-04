<!-- Moderation: the reports of the official server, one case per reported player, and the
     sanctions in force. The case open on the left (its reports, the chat before them, what the
     player already got, and the choices, each of which closes the reports and is in the log),
     the others in a list above it; on the right what is in force now, with its undo, what closed
     in 7 days, and where reports come from. A moderator has all of it. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { toast } from '@ui-sdk/svelte/toast';
	import {
		api,
		messageOf,
		type AccountRef,
		type Case,
		type ClosedItem,
		type ModerationOverview
	} from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ChatExtract from '#lib/components/ChatExtract.svelte';
	import SanctionDialog from '#lib/components/SanctionDialog.svelte';
	import Time from '#lib/components/Time.svelte';
	import { place, plural, sinceNow } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { Button, ModeDot, PageHeader, Panel, Stat, Tag } from '#lib/ui/index.ts';

	let cases = $state<Case[]>([]);
	let overview = $state<ModerationOverview | null>(null);
	let error = $state<string | null>(null);
	let loaded = $state(false);
	/** The account of the case open; the first when none or gone. */
	let chosen = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const [inbox, next] = await Promise.all([api.inbox(), api.moderationOverview()]);
			if (ticket !== latest) return;
			cases = inbox.cases;
			overview = next;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loaded = true;
		}
	}

	onMount(load);
	onTopics(['reports', 'accounts'], load);

	const open = $derived(cases.find((item) => item.reported.id === chosen) ?? cases[0] ?? null);

	function who(actor: string): string {
		return actor.replace(/^(admin|moderator):/, '');
	}

	const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
	const day = new Intl.DateTimeFormat(undefined, { weekday: 'long' });
	const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

	function when(seconds: number): string {
		const at = new Date(seconds * 1000);
		const today = new Date();
		if (at.toDateString() === today.toDateString()) return `today ${clock.format(at)}`;
		const yesterday = new Date(today.getTime() - 24 * 3600 * 1000);
		if (at.toDateString() === yesterday.toDateString()) return `yesterday ${clock.format(at)}`;
		return Date.now() / 1000 - seconds < 7 * 24 * 3600 ? day.format(at) : date.format(at);
	}

	// The case open

	function reportersOf(item: Case): number {
		return new Set(item.reports.map((report) => report.reporter.id)).size;
	}

	const caseLine = $derived.by(() => {
		if (!open) return '';
		const parts = [
			`${plural(open.reports.length, 'report')} from ${plural(reportersOf(open), 'player')}`,
			`latest ${sinceNow(open.latest_at)}`
		];
		if (open.online) parts.push(open.online === 'lobby' ? 'in the lobby now' : `playing ${open.online} now`);
		if (open.status === 'suspended') parts.push('suspended');
		return parts.join(' · ');
	});

	const chatReport = $derived(open?.reports.find((report) => report.has_chat) ?? null);

	const already = $derived.by(() => {
		if (!open) return [];
		const history = open.history;
		const lines: string[] = [];
		const warnings = history.warnings;
		if (warnings.length > 0) {
			const last = warnings[0];
			lines.push(
				`${plural(history.warnings_total, 'warning')}, the latest ${when(last.created_at)} by ${who(last.warned_by)}: “${last.reason}”. ${last.delivered_at === null ? 'They have not seen it yet.' : 'They have seen it.'}`
			);
		} else lines.push('Never warned.');
		const age = Math.floor((Date.now() / 1000 - history.created_at) / (24 * 3600));
		const made = age < 1 ? 'today' : age < 2 ? 'yesterday' : `${age} days ago`;
		const mutes = history.mutes === 0 ? 'never muted' : `muted ${plural(history.mutes, 'time')}`;
		const suspensions =
			history.suspensions === 0 ? 'never suspended' : `suspended ${plural(history.suspensions, 'time')}`;
		lines.push(`Account made ${made}. ${mutes[0].toUpperCase()}${mutes.slice(1)}, ${suspensions}.`);
		if (open.mute) {
			lines.push(
				`Muted now${open.mute.expires_at ? `, until ${clock.format(new Date(open.mute.expires_at * 1000))}` : ', until unmuted'}, by ${who(open.mute.muted_by)}.`
			);
		}
		return lines;
	});

	// The choices, each closing the reports

	let dialog = $state<{ kind: 'warn' | 'mute' | 'suspend'; hours: string; case: Case } | null>(null);
	let dialogOpen = $state(false);

	function sanction(kind: 'warn' | 'mute' | 'suspend', item: Case, hours = '24') {
		dialog = { kind, hours, case: item };
		dialogOpen = true;
	}

	async function dismiss(item: Case) {
		const name = item.reported.username;
		const ok = await ask({
			title: `Dismiss the reports about ${name}?`,
			description: `${plural(item.reports.length, 'open report')} close without a sanction. They stay in ${name}'s file, and the log says you dismissed them.`,
			confirmLabel: 'Dismiss',
			run: () => api.dismissReports(item.reported.id)
		});
		if (ok) {
			toast.success(`The reports about ${name} are dismissed.`);
			await load();
		}
	}

	// Undoing what is in force

	async function unmute(account: AccountRef) {
		const ok = await ask({
			title: `Unmute ${account.username}?`,
			description: 'They can chat on the official server again, within a minute.',
			confirmLabel: 'Unmute',
			run: () => api.unmute(account.id)
		});
		if (ok) {
			toast.success(`${account.username} can chat again.`);
			await load();
		}
	}

	async function withdraw(id: number, account: AccountRef) {
		const ok = await ask({
			title: `Withdraw the warning of ${account.username}?`,
			description: 'The game has not shown it to them yet: they will never see it. The log keeps that it was given and withdrawn.',
			confirmLabel: 'Withdraw',
			run: () => api.withdrawWarning(id)
		});
		if (ok) {
			toast.success('The warning is withdrawn.');
			await load();
		}
	}

	async function unsuspend(account: AccountRef) {
		const ok = await ask({
			title: `Unsuspend ${account.username}?`,
			description: 'They can log in again, in the game and everywhere else.',
			confirmLabel: 'Unsuspend',
			run: () => api.unsuspend(account.id)
		});
		if (ok) {
			toast.success(`${account.username} can log in again.`);
			await load();
		}
	}

	// The tiles

	const tiles = $derived.by(() => {
		if (!overview) return [];
		const mute = overview.mutes[0];
		const suspended = overview.suspended[0];
		return [
			{
				label: 'Open cases',
				value: overview.open_cases,
				note:
					overview.open_reports > 0
						? `${plural(overview.open_reports, 'report')}${cases[0] ? `, the latest ${sinceNow(cases[0].latest_at)}` : ''}`
						: 'No report to read'
			},
			{
				label: 'Muted now',
				value: overview.mutes.length,
				note: mute
					? `${mute.account.username}, ${mute.expires_at ? `until ${clock.format(new Date(mute.expires_at * 1000))}` : 'until unmuted'}${overview.mutes.length > 1 ? ` and ${overview.mutes.length - 1} more` : ''}`
					: 'Nobody'
			},
			{
				label: 'Warnings not seen yet',
				value: overview.warnings.length,
				note: "Shown at the player's next join"
			},
			{
				label: 'Suspended',
				value: overview.suspended.length,
				note: suspended
					? `${suspended.account.username}${suspended.since ? `, since ${when(suspended.since)}` : ''}`
					: 'Nobody now'
			}
		];
	});

	// Closed, last 7 days

	function closedText(item: ClosedItem): string {
		const actor = who(item.actor);
		const name = item.account?.username ?? 'a player';
		const details = item.details;
		const count = (key: string) => (Array.isArray(details[key]) ? (details[key] as unknown[]).length : 0);
		switch (item.action) {
			case 'network_warned':
				return `${actor} warned ${name}`;
			case 'network_muted': {
				const hours = details.hours as number | null;
				const length = hours === null ? 'until unmuted' : hours === 168 ? 'for 7 days' : `for ${hours} h`;
				return `${actor} muted ${name} ${length}`;
			}
			case 'network_unmuted':
				return `${actor} unmuted ${name}`;
			case 'network_reports_resolved':
				return `${actor} closed ${plural(count('report_ids'), 'report')} about ${name}`;
			case 'network_report_resolved':
				return `${actor} closed a report about ${name}`;
			case 'network_warning_withdrawn':
				return `${actor} withdrew a warning of ${name}`;
			case 'network_record_removed':
				return `${actor} removed a record of ${name} that looked wrong`;
			case 'suspended':
				return `${actor} suspended ${name}`;
			case 'unsuspended':
				return `${actor} unsuspended ${name}`;
			default:
				return `${actor}: ${item.action.replaceAll('_', ' ')} (${name})`;
		}
	}

	useCommands('moderation', () =>
		cases.flatMap((item) => {
			const name = item.reported.username;
			const group = 'Moderation';
			const hint = plural(item.reports.length, 'report');
			return [
				{ id: `moderation:open:${item.reported.id}`, label: `Open the case of ${name}`, group, hint, run: () => (chosen = item.reported.id) },
				{ id: `moderation:warn:${item.reported.id}`, label: `Warn ${name}`, group, hint, run: () => sanction('warn', item) },
				...(item.mute
					? []
					: [{ id: `moderation:mute:${item.reported.id}`, label: `Mute ${name}`, group, hint, run: () => sanction('mute', item) }]),
				{
					id: `moderation:dismiss:${item.reported.id}`,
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

<svelte:head>
	<title>Moderation · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		eyebrow="People"
		title="Moderation"
		subtitle="Reports from the official server, grouped by the player they are about, and the sanctions in force."
	/>

	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{/if}

	{#if overview}
		<section class="tiles" aria-label="Summary">
			{#each tiles as tile (tile.label)}
				<Stat label={tile.label} value={tile.value} note={tile.note} />
			{/each}
		</section>
	{/if}

	{#if loaded}
		<div class="columns">
			<div class="main">
				{#if cases.length > 1}
					<nav class="case-list" aria-label="Open cases">
						{#each cases as item (item.reported.id)}
							<button
								type="button"
								class="case-pick"
								aria-current={open?.reported.id === item.reported.id ? 'true' : undefined}
								onclick={() => (chosen = item.reported.id)}
							>
								<span class="pick-name">{item.reported.username}</span>
								<span class="pick-note">{plural(item.reports.length, 'report')} · {item.severity}</span>
							</button>
						{/each}
					</nav>
				{/if}

				{#if open}
					{@const name = open.reported.username}
					<section class="case" aria-labelledby="case-title">
						<div class="case-head">
							<div>
								<span class="eyebrow">Open case</span>
								<h2 id="case-title">
									<a href={resolve('/players/[id]', { id: open.reported.id })}>{name}</a>
								</h2>
							</div>
							<span class="muted">{caseLine}</span>
						</div>

						<div class="reports">
							{#each open.reports as report (report.id)}
								<div class="report">
									<div class="report-head">
										<span
											>by <a href={resolve('/players/[id]', { id: report.reporter.id })}>{report.reporter.username}</a></span
										>
										<span class="muted">{when(report.created_at)} · {place(report.place)}</span>
									</div>
									<div class="report-reason">“{report.reason}”</div>
								</div>
							{/each}
						</div>

						{#if chatReport}
							<div class="block">
								<h3>Chat of the {chatReport.place === 'lobby' ? 'lobby' : 'game'}, the lines before the report</h3>
								{#key chatReport.id}
									<ChatExtract reportId={chatReport.id} reported={name} open />
								{/key}
							</div>
						{/if}

						<div class="block">
							<h3>What {name} already got</h3>
							{#each already as line, index (index)}
								<p class="line">{line}</p>
							{/each}
						</div>

						<div class="choices">
							<Button onclick={() => sanction('warn', open!)}>
								{open.history.warnings_total > 0 ? 'Warn again' : 'Warn'}
							</Button>
							{#if !open.mute}
								<Button onclick={() => sanction('mute', open!, '1')}>Mute 1 h</Button>
								<Button onclick={() => sanction('mute', open!, '24')}>Mute 24 h</Button>
							{/if}
							{#if open.status !== 'suspended'}
								<Button variant="danger" onclick={() => sanction('suspend', open!)}>Suspend…</Button>
							{/if}
							<Button onclick={() => dismiss(open!)}>Dismiss the reports</Button>
						</div>
						<p class="muted small">
							Every choice here also closes their {plural(open.reports.length, 'report')} and is written in the
							log under your name.
						</p>
					</section>
				{:else}
					<Panel title="No open case">
						<p class="muted">Nobody was reported since the last case closed.</p>
					</Panel>
				{/if}
			</div>

			<div class="side">
				{#if overview}
					{@const empty =
						overview.mutes.length === 0 && overview.warnings.length === 0 && overview.suspended.length === 0}
					<Panel title="In force now">
						{#snippet footer()}
							A mute silences the chat of the official server only. A suspension closes the account
							everywhere.
						{/snippet}
						{#if empty}
							<p class="muted">No mute, no warning waiting, nobody suspended.</p>
						{/if}
						<ul class="force">
							{#each overview.mutes as mute (mute.account.id)}
								<li>
									<Tag tone="warn">Muted</Tag>
									<span class="force-text">
										<a href={resolve('/players/[id]', { id: mute.account.id })}>{mute.account.username}</a>
										<span class="muted"
											>{mute.expires_at ? `until ${clock.format(new Date(mute.expires_at * 1000))}` : 'until unmuted'} · by
											{who(mute.muted_by)}{mute.reason ? ` · “${mute.reason}”` : ''}</span
										>
									</span>
									<Button size="sm" aria-label="Unmute {mute.account.username}" onclick={() => unmute(mute.account)}
										>Unmute</Button
									>
								</li>
							{/each}
							{#each overview.warnings as warning (warning.id)}
								<li>
									<Tag tone="info">Warned</Tag>
									<span class="force-text">
										<a href={resolve('/players/[id]', { id: warning.account.id })}>{warning.account.username}</a>
										<span class="muted">not seen yet · by {who(warning.warned_by)} · “{warning.reason}”</span>
									</span>
									<Button
										size="sm"
										aria-label="Withdraw the warning of {warning.account.username}"
										onclick={() => withdraw(warning.id, warning.account)}>Withdraw</Button
									>
								</li>
							{/each}
							{#each overview.suspended as item (item.account.id)}
								<li>
									<Tag tone="danger">Suspended</Tag>
									<span class="force-text">
										<a href={resolve('/players/[id]', { id: item.account.id })}>{item.account.username}</a>
										<span class="muted"
											>{item.since ? `since ${when(item.since)}` : ''}{item.suspended_by
												? ` · by ${who(item.suspended_by)}`
												: ''}{item.reason ? ` · “${item.reason}”` : ''}</span
										>
									</span>
									<Button
										size="sm"
										aria-label="Unsuspend {item.account.username}"
										onclick={() => unsuspend(item.account)}>Unsuspend</Button
									>
								</li>
							{/each}
						</ul>
					</Panel>

					<Panel title="Closed, last 7 days">
						{#snippet footer()}
							<a href={resolve('/log')}>All moderation actions in the log</a>
						{/snippet}
						{#if overview.closed.length === 0}
							<p class="muted">Nothing in the last 7 days.</p>
						{:else}
							<ul class="closed">
								{#each overview.closed as item, index (index)}
									<li>
										<span class="muted when"><Time at={item.at} /></span>
										<span>{closedText(item)}</span>
									</li>
								{/each}
							</ul>
						{/if}
					</Panel>
				{/if}

				<Panel title="Where reports come from">
					<ul class="scope">
						<li><ModeDot mode="official" /> Official server: /report, with the chat extract.</li>
						<li><ModeDot mode="realms" /> Realms: none. Their owner and operators moderate.</li>
						<li><ModeDot mode="invites" /> Friend invites: none. The host decides who has the code.</li>
					</ul>
				</Panel>
			</div>
		</div>
	{:else if !error}
		<p class="muted">Loading…</p>
	{/if}
</div>

{#if dialog}
	<SanctionDialog
		bind:open={dialogOpen}
		kind={dialog.kind}
		hours={dialog.hours}
		alwaysResolve
		account={dialog.case.reported}
		openReports={dialog.case.reports.length}
		reason={dialog.case.reports[0]?.reason ?? ''}
		ondone={load}
	/>
{/if}

<style>
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
		gap: 12px;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.main {
		flex: 3 1 520px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.side {
		flex: 2 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.case-list {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.case-pick {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 2px;
		padding: 8px 12px;
		border: 2px solid var(--line);
		border-radius: 0;
		background: var(--surface);
		color: var(--fg);
		font: inherit;
		cursor: pointer;
	}
	.case-pick[aria-current='true'] {
		border-color: var(--accent);
		background: var(--surface-2);
	}
	.pick-name {
		font-weight: 600;
	}
	.pick-note {
		font-size: 12px;
		color: var(--muted);
	}
	.case {
		display: flex;
		flex-direction: column;
		gap: 16px;
		padding: 18px;
		border: 2px solid var(--warn-line);
		background: var(--surface);
	}
	.case-head {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		justify-content: space-between;
		gap: 8px 16px;
	}
	.eyebrow {
		font-size: 11px;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--muted);
	}
	h2 {
		margin: 0;
		font-family: var(--display);
		font-size: 24px;
	}
	h3 {
		margin: 0 0 6px;
		font-family: var(--display);
		font-size: 14px;
		font-weight: 600;
	}
	.reports {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
		gap: 10px;
	}
	.report {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 12px;
		background: var(--inset);
		border: 1px solid var(--line-soft);
	}
	.report-head {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		font-size: 13px;
	}
	.report-reason {
		overflow-wrap: anywhere;
	}
	.block .line {
		margin: 0 0 4px;
		color: var(--fg-2);
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.small {
		margin: 0;
		font-size: 13px;
	}
	.force,
	.closed,
	.scope {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.force li {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.force-text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		overflow-wrap: anywhere;
	}
	.force-text .muted,
	.closed li,
	.scope li {
		font-size: 13px;
	}
	.closed li {
		display: grid;
		grid-template-columns: 7.5em 1fr;
		gap: 8px;
	}
	.scope li {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--fg-2);
	}
</style>
