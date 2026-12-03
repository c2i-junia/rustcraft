<script lang="ts">
	import { onDestroy } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { Button } from '@ui-sdk/svelte/button';
	import {
		Dialog,
		DialogBackdrop,
		DialogClose,
		DialogContent,
		DialogDescription,
		DialogTitle
	} from '@ui-sdk/svelte/dialog';
	import { Field, FieldDescription, FieldError, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import {
		NumberInput,
		NumberInputControl,
		NumberInputDecrement,
		NumberInputGroup,
		NumberInputIncrement
	} from '@ui-sdk/svelte/number-input';
	import { Tabs, TabsList, TabsPanel, TabsTab } from '@ui-sdk/svelte/tabs';
	import { toast } from '@ui-sdk/svelte/toast';
	import {
		api,
		ApiError,
		messageOf,
		type AccountDetail,
		type PlayerFile,
		type ReportItem
	} from '#lib/api.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import AuditTable from '#lib/components/AuditTable.svelte';
	import Badge from '#lib/components/Badge.svelte';
	import ChatExtract from '#lib/components/ChatExtract.svelte';
	import SanctionDialog from '#lib/components/SanctionDialog.svelte';
	import RealmStateBadge from '#lib/components/RealmStateBadge.svelte';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { detailPairs, place, plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin, session } from '#lib/session.svelte.ts';
	import { temporary } from '#lib/temporary.svelte.ts';
	import { setQuery } from '#lib/url.ts';

	const id = $derived(page.params.id ?? '');

	let account = $state<AccountDetail | null>(null);
	let file = $state<PlayerFile | null>(null);
	let missing = $state(false);
	let error = $state<string | null>(null);

	// An action can finish after this page has gone (a question stays open in the layout): its
	// reload must then not run, nor read the state of the page.
	let alive = true;
	onDestroy(() => (alive = false));

	async function load() {
		if (!alive) return;
		const wanted = id;
		try {
			const [next, nextFile] = await Promise.all([api.account(wanted), api.file(wanted)]);
			if (!alive || wanted !== id) return;
			account = next;
			file = nextFile;
			quota = next.realm_quota;
			error = null;
			openAsked();
		} catch (failure) {
			if (!alive || wanted !== id) return;
			if (failure instanceof ApiError && failure.status === 404) missing = true;
			else error = messageOf(failure);
		}
	}

	$effect(() => {
		void id;
		account = null;
		file = null;
		missing = false;
		error = null;
		load();
	});

	onTopics(['accounts', 'realms', 'reports'], load);

	const self = $derived(account !== null && session.me?.id === account.id);
	const deleted = $derived(account?.status === 'deleted');
	const isAdmin_ = $derived(account?.roles.includes('admin') ?? false);
	const archivedWorlds = $derived(
		account?.realms.filter((realm) => realm.state === 'archived').length ?? 0
	);
	const isHost = $derived(account?.roles.includes('host') ?? false);
	const isModerator = $derived(account?.roles.includes('moderator') ?? false);
	/** An admin changes roles, quotas, passwords and sessions; a moderator only sanctions. */
	const admin = $derived(isAdmin());
	/** Why the one logged in cannot sanction this player, if they cannot. */
	const sanctionBlocked = $derived.by((): string | null => {
		if (deleted) return 'This account is deleted: nothing can be changed.';
		if (self) return 'You cannot sanction yourself.';
		if (!admin && (isAdmin_ || isModerator))
			return 'A moderator cannot sanction an admin or a moderator.';
		return null;
	});
	const openReports = $derived(
		file?.reports_received.filter((report) => report.resolved_at === null).length ?? 0
	);

	function blockedFor(selfReason: string | null): string | null {
		if (deleted) return 'This account is deleted: nothing can be changed.';
		if (self && selfReason) return selfReason;
		return null;
	}

	/** Asks, runs, then tells and reloads. */
	async function confirmThen(
		question: Parameters<typeof ask>[0],
		done: string
	): Promise<void> {
		if (await ask(question)) {
			toast.success(done);
			await load();
		}
	}

	// Roles

	function grantAdmin() {
		if (!account) return;
		const { id, username } = account;
		confirmThen(
			{
				title: `Make ${username} an admin?`,
				description: `${username} will be able to log in here and change every account, world and role, including yours.`,
				confirmLabel: 'Grant admin',
				run: () => api.grant(id, 'admin')
			},
			`${username} is now an admin.`
		);
	}

	function revoke(role: 'admin' | 'host' | 'moderator') {
		if (!account) return;
		const { id, username } = account;
		confirmThen(
			{
				title: `Revoke ${role} from ${username}?`,
				description:
					role === 'host'
						? `${username} can no longer create or start hosted worlds. Existing worlds stay.`
						: `${username} loses access to this admin at once, sessions here included.`,
				confirmLabel: `Revoke ${role}`,
				destructive: true,
				run: () => api.revoke(id, role)
			},
			`${username} is no longer ${role}.`
		);
	}

	function grantModerator() {
		if (!account) return;
		const { id, username } = account;
		confirmThen(
			{
				title: `Make ${username} a moderator?`,
				description: `${username} will be able to log in here, read the players and the official server, and warn, mute and suspend players.`,
				confirmLabel: 'Grant moderator',
				run: () => api.grant(id, 'moderator')
			},
			`${username} is now a moderator.`
		);
	}

	let grantOpen = $state(false);
	let grantQuota = $state<number | null>(1);
	let grantError = $state<string | null>(null);

	async function grantHost(event: SubmitEvent) {
		event.preventDefault();
		if (!account || grantQuota === null) return;
		grantError = null;
		try {
			await api.grant(account.id, 'host', grantQuota);
			grantOpen = false;
			toast.success(`${account.username} is now a host, with ${plural(grantQuota, 'world')}.`);
			await load();
		} catch (failure) {
			grantError = messageOf(failure);
		}
	}

	// Quota

	let quota = $state<number | null>(null);
	const quotaChanged = $derived(account !== null && quota !== null && quota !== account.realm_quota);

	async function saveQuota() {
		if (!account || quota === null) return;
		try {
			await api.setQuota(account.id, quota);
			toast.success(`Quota of ${account.username} set to ${plural(quota, 'world')}.`);
			await load();
		} catch (failure) {
			toast.error('The quota was not changed', { description: messageOf(failure) });
		}
	}

	// Suspension

	let suspendOpen = $state(false);
	let reason = $state('');
	let typedName = $state('');
	let suspendError = $state<string | null>(null);
	const nameTyped = $derived(
		account !== null && typedName.trim().toLowerCase() === account.username.toLowerCase()
	);

	function openSuspend() {
		reason = '';
		typedName = '';
		suspendError = null;
		suspendOpen = true;
	}

	async function suspend(event: SubmitEvent) {
		event.preventDefault();
		if (!account || !nameTyped) return;
		suspendError = null;
		try {
			await api.suspend(account.id, reason.trim());
			suspendOpen = false;
			reason = '';
			toast.success(`${account.username} is suspended.`, {
				description: 'Their sessions ended and their certificates were revoked.'
			});
			await load();
		} catch (failure) {
			suspendError = messageOf(failure);
		}
	}

	async function unsuspend() {
		if (!account) return;
		try {
			await api.unsuspend(account.id);
			toast.success(`${account.username} can log in again.`);
			await load();
		} catch (failure) {
			toast.error('Not unsuspended', { description: messageOf(failure) });
		}
	}

	// Password and sessions

	async function resetPassword() {
		if (!account) return;
		const { id, username } = account;
		await ask({
			title: `Reset the password of ${username}?`,
			description: `The current password stops working, every session of ${username} ends and their certificates are revoked. You will see a temporary password once.`,
			confirmLabel: 'Reset password',
			destructive: true,
			// Handed to the layout as soon as the hub answers: neither leaving this page nor the
			// question closing on Back can lose it.
			run: async () => {
				temporary.resetting = true;
				try {
					const { password } = await api.resetPassword(id);
					temporary.value = { username, password };
				} catch (failure) {
					// No answer is not a refusal: the hub may have reset it before the answer was lost.
					if (failure instanceof ApiError && failure.status === 0)
						throw new ApiError(
							0,
							failure.code,
							'The hub did not answer. The password may have been reset anyway; resetting again gives a new one.'
						);
					throw failure;
				} finally {
					temporary.resetting = false;
				}
			}
		});
		await load();
	}

	function endSessions() {
		if (!account) return;
		const { id, username } = account;
		confirmThen(
			{
				title: `End every session of ${username}?`,
				description: `${username} is logged out of the game and of this admin everywhere, and their certificates are revoked. Their password stays.`,
				confirmLabel: 'End sessions',
				destructive: true,
				run: () => api.endSessions(id)
			},
			`Every session of ${username} ended.`
		);
	}

	// Sanctions

	let sanctionKind = $state<'warn' | 'mute'>('warn');
	let sanctionOpen = $state(false);

	function sanction(kind: 'warn' | 'mute') {
		sanctionKind = kind;
		sanctionOpen = true;
	}

	/** `?act=mute`, from the palette: the mute dialog opens once the file is read. */
	function openAsked() {
		if (page.url.searchParams.get('act') !== 'mute') return;
		setQuery({ act: null });
		if (!sanctionBlocked && !file?.mute) sanction('mute');
	}

	async function unmute() {
		if (!account) return;
		const { id, username } = account;
		await confirmThen(
			{
				title: `Unmute ${username}?`,
				description: 'They can chat on the official network again, within a minute.',
				confirmLabel: 'Unmute',
				run: () => api.unmute(id)
			},
			`${username} can chat again.`
		);
	}

	async function dismissReports() {
		if (!account) return;
		const { id, username } = account;
		await confirmThen(
			{
				title: `Dismiss the reports about ${username}?`,
				description: `${plural(openReports, 'open report')} leave the inbox. They stay in this file.`,
				confirmLabel: 'Dismiss',
				run: () => api.dismissReports(id)
			},
			`The reports about ${username} are dismissed.`
		);
	}

	/** A line of the timeline in words. */
	function eventText(item: PlayerFile['timeline'][number]): string {
		if (item.kind === 'report_received') return `Reported by ${item.actor}: “${item.details.reason}”`;
		if (item.kind === 'report_sent') return `Reported ${item.actor}: “${item.details.reason}”`;
		return (item.action ?? '').replaceAll('_', ' ');
	}

	const sanctionActions = new Set([
		'network_warned',
		'network_muted',
		'network_unmuted',
		'suspended',
		'unsuspended',
		'network_reports_resolved',
		'network_report_resolved'
	]);

	function reportOther(report: ReportItem, received: boolean) {
		return received ? report.reporter : report.reported;
	}

	// What changes the account asks first, as the buttons do.
	useCommands('account', () => {
		if (!account || deleted || self) return [];
		const group = account.username;
		const commands = [];
		if (!sanctionBlocked) {
			commands.push({ id: 'account:warn', label: `Warn ${group}`, group, run: () => sanction('warn') });
			if (file?.mute)
				commands.push({ id: 'account:unmute', label: `Unmute ${group}`, group, run: unmute });
			else commands.push({ id: 'account:mute', label: `Mute ${group}`, group, run: () => sanction('mute') });
			if (account.status === 'suspended')
				commands.push({ id: 'account:unsuspend', label: 'Unsuspend', group, run: unsuspend });
			else commands.push({ id: 'account:suspend', label: `Suspend ${group}…`, group, run: openSuspend });
			if (openReports > 0)
				commands.push({ id: 'account:dismiss', label: 'Dismiss the open reports', group, run: dismissReports });
		}
		if (admin) {
			commands.push({ id: 'account:reset', label: 'Reset the password', group, run: resetPassword });
			commands.push({ id: 'account:sessions', label: 'End every session', group, run: endSessions });
			if (!isAdmin_) commands.push({ id: 'account:admin', label: 'Make admin', group, run: grantAdmin });
		}
		return commands;
	});
</script>

<svelte:head>
	<title>{account?.username ?? 'Account'} · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<nav class="crumb" aria-label="Breadcrumb"><a href={resolve('/accounts')}>Players</a> /</nav>

	{#if missing}
		<div class="card"><h1>No such account</h1><p class="muted">It may have been removed.</p></div>
	{:else if error && !account}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !account}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		<div class="page-head">
			<div class="title">
				<h1>{account.username}</h1>
				<StatusBadge status={account.status} />
				{#each account.roles as role (role)}
					<span class="badge" data-tone={role === 'admin' ? 'accent' : role === 'moderator' ? 'warn' : 'info'}
						>{role}</span
					>
				{/each}
				{#if self}<span class="faint">(you)</span>{/if}
			</div>
			<p class="sub">
				Joined <Time at={account.created_at} exact /> · <span class="mono-small">{account.id}</span>
			</p>
		</div>

		{#if error}
			<div class="card refresh-error" role="alert">
				<p><strong>Could not refresh this account.</strong> {error} What is shown may be out of date.</p>
				<Button onclick={load}>Retry</Button>
			</div>
		{/if}

		{#if account.status === 'suspended'}
			<div class="banner" role="status">
				<div>
					<strong>Suspended.</strong>
					{account.status_reason ?? 'No reason was given.'}
				</div>
				<ActionButton variant="solid" blocked={sanctionBlocked} onclick={unsuspend}>Unsuspend</ActionButton>
			</div>
		{:else if account.status === 'deleted'}
			<div class="banner muted-banner" role="status">
				<div>
					<strong>Deleted</strong>
					{#if account.deleted_at}<Time at={account.deleted_at} />{/if}. The account is kept for the
					record; nothing can be changed.
				</div>
			</div>
		{/if}

		<div class="grid two">
			{#if admin}
			<section class="card" aria-labelledby="roles-title">
				<header><h2 id="roles-title">Roles</h2></header>
				<div class="role-row">
					<div>
						<div class="role-name">Admin</div>
						<p class="muted small">Logs in here and changes everything.</p>
					</div>
					{#if isAdmin_}
						<ActionButton
							variant="destructive"
							blocked={blockedFor('You cannot revoke your own admin role.')}
							onclick={() => revoke('admin')}>Revoke</ActionButton
						>
					{:else}
						<ActionButton blocked={blockedFor(null)} onclick={grantAdmin}>Grant</ActionButton>
					{/if}
				</div>
				<div class="role-row">
					<div>
						<div class="role-name">Moderator</div>
						<p class="muted small">Logs in here, reads the players and sanctions them.</p>
					</div>
					{#if isModerator}
						<ActionButton variant="destructive" blocked={blockedFor(null)} onclick={() => revoke('moderator')}
							>Revoke</ActionButton
						>
					{:else}
						<ActionButton blocked={blockedFor(null)} onclick={grantModerator}>Grant</ActionButton>
					{/if}
				</div>
				<div class="role-row">
					<div>
						<div class="role-name">Host</div>
						<p class="muted small">Creates and runs hosted worlds, up to a quota.</p>
					</div>
					{#if isHost}
						<ActionButton variant="destructive" blocked={blockedFor(null)} onclick={() => revoke('host')}
							>Revoke</ActionButton
						>
					{:else}
						<ActionButton
							blocked={blockedFor(null)}
							onclick={() => {
								grantQuota = 1;
								grantError = null;
								grantOpen = true;
							}}>Grant</ActionButton
						>
					{/if}
				</div>
				<form
					class="quota"
					onsubmit={(event) => {
						event.preventDefault();
						saveQuota();
					}}
				>
					<Field disabled={deleted}>
						<FieldLabel>World quota</FieldLabel>
						<div class="row">
							<NumberInput bind:value={quota} min={0} max={100} step={1}>
								<NumberInputGroup>
									<NumberInputDecrement aria-label="Fewer worlds" />
									<NumberInputControl />
									<NumberInputIncrement aria-label="More worlds" />
								</NumberInputGroup>
							</NumberInput>
							<Button type="submit" disabled={!quotaChanged || deleted}>Save</Button>
						</div>
						<FieldDescription
							>How many worlds {account.username} may own, 0 to 100.{isHost
								? ''
								: ' It counts once the account is a host.'}</FieldDescription
						>
					</Field>
				</form>
			</section>
			{/if}

			<section class="card" aria-labelledby="security-title">
				<header><h2 id="security-title">Access</h2></header>
				<dl class="facts">
					<dt>Live sessions</dt>
					<dd>{account.sessions_total}</dd>
					<dt>Certificates</dt>
					<dd>{plural(account.active_certificates, 'active certificate')}</dd>
					<dt>Worlds</dt>
					<dd>
						{account.realms.length} owned{#if archivedWorlds > 0}, {archivedWorlds} of them archived{/if}
					</dd>
				</dl>
				{#if admin}
					<div class="danger-zone">
						<ActionButton
							variant="destructive"
							blocked={blockedFor('You cannot reset your own password here.')}
							onclick={resetPassword}>Reset password…</ActionButton
						>
						<ActionButton
							variant="destructive"
							blocked={blockedFor('You cannot end your own sessions here.')}
							onclick={endSessions}>End all sessions…</ActionButton
						>
					</div>
				{/if}
			</section>

			<section class="card" aria-labelledby="sanctions-title">
				<header><h2 id="sanctions-title">Sanctions</h2></header>
				<dl class="facts">
					<dt>Chat</dt>
					<dd>
						{#if file?.mute}
							<Badge tone="warn">muted</Badge>
							{#if file.mute.expires_at}until <Time at={file.mute.expires_at} exact />{:else}until unmuted{/if}
							{#if file.mute.reason}· “{file.mute.reason}”{/if}
							<span class="faint">by {file.mute.muted_by}</span>
						{:else}
							free
						{/if}
					</dd>
					<dt>Warnings</dt>
					<dd>{file?.warnings.length ?? 0}</dd>
					<dt>Open reports</dt>
					<dd>{openReports}</dd>
				</dl>
				{#if file && file.warnings.length > 0}
					<ul class="warnings" aria-label="Warnings">
						{#each file.warnings as warning (warning.id)}
							<li>
								“{warning.reason}”
								<span class="muted"
									>· {warning.warned_by} · <Time at={warning.created_at} /> ·
									{#if warning.delivered_at}seen <Time at={warning.delivered_at} />{:else}not seen yet{/if}</span
								>
							</li>
						{/each}
					</ul>
				{/if}
				<div class="danger-zone">
					<ActionButton blocked={sanctionBlocked} onclick={() => sanction('warn')}>Warn…</ActionButton>
					{#if file?.mute}
						<ActionButton blocked={sanctionBlocked} onclick={unmute}>Unmute</ActionButton>
					{:else}
						<ActionButton variant="destructive" blocked={sanctionBlocked} onclick={() => sanction('mute')}
							>Mute…</ActionButton
						>
					{/if}
					{#if account.status !== 'suspended'}
						<ActionButton variant="destructive" blocked={sanctionBlocked} onclick={openSuspend}
							>Suspend…</ActionButton
						>
					{/if}
					{#if openReports > 0}
						<ActionButton blocked={sanctionBlocked} onclick={dismissReports}>Dismiss reports</ActionButton>
					{/if}
				</div>
			</section>

			{#if file}
				{@const profile = file.profile}
				<section class="card" aria-labelledby="profile-title">
					<header><h2 id="profile-title">Official server</h2></header>
					<dl class="facts">
						<dt>Braise level</dt>
						<dd>{profile.level} <span class="faint">({profile.xp} xp)</span></dd>
						<dt>Coins</dt>
						<dd>{profile.coins} <span class="faint">(the Workshop's shards)</span></dd>
						<dt>Rounds</dt>
						<dd>{profile.played} played, {profile.wins} won</dd>
						<dt>Game Nights</dt>
						<dd>{profile.nights_played} played, {profile.nights_won} won</dd>
						<dt>Trophies</dt>
						<dd>
							{#if profile.trophies.length === 0}<span class="faint">none</span>{:else}<span class="ids"
									>{profile.trophies.join(', ')}</span
								>{/if}
						</dd>
						<dt>Cosmetics</dt>
						<dd>
							{#if profile.cosmetics.length === 0}<span class="faint">none</span>{:else}<span class="ids"
									>{profile.cosmetics.join(', ')}</span
								>{/if}
						</dd>
						<dt>Wears</dt>
						<dd>
							{#if Object.keys(profile.looks).length === 0}<span class="faint">nothing</span>{:else}<span
									class="ids"
									>{Object.entries(profile.looks)
										.map(([kind, id]) => `${kind}: ${id}`)
										.join(', ')}</span
								>{/if}
						</dd>
						<dt>Group</dt>
						<dd>
							{#if profile.party.length === 0}<span class="faint">none</span>{:else}
								{#each profile.party as member, index (member.id)}{#if index > 0},
									{/if}<a href={resolve('/accounts/[id]', { id: member.id })}>{member.username}</a
									>{#if member.leader}<span class="faint"> (leader)</span>{/if}{/each}
							{/if}
						</dd>
					</dl>
				</section>
			{/if}
		</div>

		<section class="card flush">
			<Tabs defaultValue="timeline">
				<TabsList aria-label="Details of the account">
					<TabsTab value="timeline">Timeline <span class="count">{file?.timeline.length ?? 0}</span></TabsTab>
					<TabsTab value="reports"
						>Reports <span class="count"
							>{(file?.reports_received.length ?? 0) + (file?.reports_sent.length ?? 0)}</span
						></TabsTab
					>
					<TabsTab value="sessions">Sessions <span class="count">{account.sessions_total}</span></TabsTab>
					<TabsTab value="worlds">Worlds <span class="count">{account.realms.length}</span></TabsTab>
					<TabsTab value="audit">Audit log <span class="count">{account.audit.length}</span></TabsTab>
				</TabsList>
				<TabsPanel value="timeline">
					{#if !file || file.timeline.length === 0}
						<p class="empty">Nothing yet.</p>
					{:else}
						<ol class="timeline" aria-label="Timeline of the player">
							{#each file.timeline as item, index (index)}
								<li
									data-kind={item.kind}
									data-sanction={item.action && sanctionActions.has(item.action) ? '' : undefined}
								>
									<span class="when nowrap"><Time at={item.at} /></span>
									<span class="what">
										{eventText(item)}
										{#if item.kind === 'audit'}
											<span class="faint">· {item.actor}</span>
											{#each detailPairs(item.details) as [key, value] (key)}
												<span class="pair"><span class="faint">{key}:</span> {value}</span>
											{/each}
										{:else}
											<span class="faint">· {place((item.details.place as string | null) ?? null)}</span>
										{/if}
									</span>
								</li>
							{/each}
						</ol>
						<div class="table-foot"><span>The latest 100 events.</span></div>
					{/if}
				</TabsPanel>
				<TabsPanel value="reports">
					{#each [{ received: true, list: file?.reports_received ?? [] }, { received: false, list: file?.reports_sent ?? [] }] as side (side.received)}
						<h3 class="sub-title">{side.received ? 'Received' : 'Sent'}</h3>
						{#if side.list.length === 0}
							<p class="empty">{side.received ? 'Nobody reported them.' : 'They reported nobody.'}</p>
						{:else}
							<ol class="report-list">
								{#each side.list as report (report.id)}
									{@const other = reportOther(report, side.received)}
									<li>
										<p>
											{side.received ? 'By' : 'About'}
											<a href={resolve('/accounts/[id]', { id: other.id })}>{other.username}</a>: “{report.reason}”
											<span class="muted">· {place(report.place)} · <Time at={report.created_at} /></span>
											{#if report.resolved_at === null}<Badge tone="warn">open</Badge>{:else}<span class="faint"
													>· dismissed by {report.resolved_by}</span
												>{/if}
										</p>
										{#if report.has_chat}
											<ChatExtract reportId={report.id} reported={report.reported.username} />
										{/if}
									</li>
								{/each}
							</ol>
						{/if}
					{/each}
				</TabsPanel>
				<TabsPanel value="sessions">
					{#if account.sessions.length === 0}
						<p class="empty">No live session.</p>
					{:else}
						{#if account.sessions.length < account.sessions_total}
							<p class="capped">
								The {account.sessions.length} most recently used of {account.sessions_total} live sessions.
							</p>
						{/if}
						<div class="table-wrap">
							<table aria-label="Live sessions">
								<thead>
									<tr>
										<th scope="col">Kind</th>
										<th scope="col">Device</th>
										<th scope="col">Started</th>
										<th scope="col">Last used</th>
										<th scope="col">Expires</th>
									</tr>
								</thead>
								<tbody>
									{#each account.sessions as item (item.id)}
										<tr>
											<td>
												<span class="badge" data-tone={item.kind === 'admin_web' ? 'accent' : 'info'}
													>{item.kind === 'admin_web' ? 'web admin' : 'game'}</span
												>
											</td>
											<td>{item.device_name ?? '—'}</td>
											<td class="nowrap"><Time at={item.created_at} /></td>
											<td class="nowrap"><Time at={item.last_used_at} /></td>
											<td class="nowrap"><Time at={item.expires_at} /></td>
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					{/if}
				</TabsPanel>
				<TabsPanel value="worlds">
					{#if account.realms.length === 0}
						<p class="empty">{account.username} owns no world.</p>
					{:else}
						<div class="table-wrap">
							<table aria-label="Worlds owned">
								<thead>
									<tr>
										<th scope="col">Name</th>
										<th scope="col">State</th>
										<th scope="col" class="num">Players</th>
										<th scope="col">Last played</th>
										<th scope="col">Created</th>
									</tr>
								</thead>
								<tbody>
									{#each account.realms as realm (realm.id)}
										<tr>
											<td>{realm.name}</td>
											<td>
												<RealmStateBadge state={realm.state} />
												{#if realm.failed_reason}<span class="reason" title={realm.failed_reason}
														>{realm.failed_reason}</span
													>{/if}
											</td>
											<td class="num">{realm.players}</td>
											<td class="nowrap"><Time at={realm.last_played_at} /></td>
											<td class="nowrap"><Time at={realm.created_at} /></td>
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					{/if}
				</TabsPanel>
				<TabsPanel value="audit">
					<AuditTable entries={account.audit} showAccount={false} label="Audit log of the account" />
					<div class="table-foot">
						<span>The latest 50 entries.</span>
						<a href="{resolve('/audit')}?account={encodeURIComponent(account.username)}">All of them</a>
					</div>
				</TabsPanel>
			</Tabs>
		</section>

		<SanctionDialog
			bind:open={sanctionOpen}
			kind={sanctionKind}
			account={{ id: account.id, username: account.username }}
			{openReports}
			ondone={load}
		/>

		<!-- Grant host, with its quota -->
		<Dialog bind:open={grantOpen}>
			<DialogBackdrop />
			<DialogContent>
				<div class="stack-tight">
					<DialogTitle>Make {account.username} a host</DialogTitle>
					<DialogDescription>A host creates and runs worlds on the hub, as many as the quota.</DialogDescription>
				</div>
				<form class="stack" onsubmit={grantHost}>
					<Field invalid={grantError ? true : undefined}>
						<FieldLabel>World quota</FieldLabel>
						<NumberInput bind:value={grantQuota} min={0} max={100} step={1} required>
							<NumberInputGroup>
								<NumberInputDecrement aria-label="Fewer worlds" />
								<NumberInputControl />
								<NumberInputIncrement aria-label="More worlds" />
							</NumberInputGroup>
						</NumberInput>
						<FieldError match>{grantError}</FieldError>
					</Field>
					<div class="dialog-actions">
						<DialogClose>Cancel</DialogClose>
						<Button type="submit" data-variant="solid" disabled={grantQuota === null}>Grant host</Button>
					</div>
				</form>
			</DialogContent>
		</Dialog>

		<!-- Suspend, with a reason -->
		<Dialog bind:open={suspendOpen}>
			<DialogBackdrop />
			<DialogContent>
				<div class="stack-tight">
					<DialogTitle>Suspend {account.username}?</DialogTitle>
					<DialogDescription>
						{account.username} is logged out everywhere, their certificates are revoked, and they cannot log
						in until you unsuspend them. They see the reason when they try.
					</DialogDescription>
				</div>
				<form class="stack" onsubmit={suspend}>
					<Field invalid={suspendError ? true : undefined}>
						<FieldLabel>Reason</FieldLabel>
						<Input
							bind:value={reason}
							required
							maxlength={200}
							autocomplete="off"
							onValueChange={() => (suspendError = null)}
						/>
						<FieldDescription>Up to 200 characters. {200 - reason.length} left.</FieldDescription>
						<FieldError match="valueMissing">Give a reason.</FieldError>
						{#if suspendError}<FieldError match>{suspendError}</FieldError>{/if}
					</Field>
					<Field>
						<FieldLabel>Type {account.username} to confirm</FieldLabel>
						<Input bind:value={typedName} required autocomplete="off" spellcheck={false} />
					</Field>
					<div class="dialog-actions">
						<DialogClose>Cancel</DialogClose>
						<Button type="submit" data-variant="destructive" disabled={!nameTyped}>Suspend</Button>
					</div>
				</form>
			</DialogContent>
		</Dialog>
	{/if}
</div>

<style>
	.capped {
		padding: 12px 16px 0;
		color: var(--muted);
		font-size: 0.875rem;
	}
	.refresh-error {
		flex-direction: row;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		border-color: color-mix(in oklab, var(--danger) 45%, transparent);
		color: var(--danger);
	}
	.small {
		font-size: 0.8125rem;
	}
	.banner {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 12px 16px;
		border: 1px solid color-mix(in oklab, var(--warn) 40%, transparent);
		border-radius: var(--radius);
		background: color-mix(in oklab, var(--warn) 10%, var(--surface));
	}
	.muted-banner {
		border-color: var(--line);
		background: var(--surface-2);
	}
	.role-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding-bottom: 12px;
		border-bottom: 1px solid var(--line);
	}
	.role-name {
		font-weight: 600;
	}
	.quota :global([data-slot='number-input-group']) {
		width: 130px;
	}
	.danger-zone {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		padding-top: 12px;
		border-top: 1px solid var(--line);
	}
	.warnings {
		margin: 0;
		padding-inline-start: 18px;
		font-size: 0.875rem;
		overflow-wrap: anywhere;
	}
	.ids {
		overflow-wrap: anywhere;
		font-size: 0.875rem;
	}
	.timeline,
	.report-list {
		margin: 0;
		padding: 8px 16px 12px;
		list-style: none;
	}
	.timeline li {
		display: grid;
		grid-template-columns: 9ch 1fr;
		gap: 10px;
		padding: 6px 0;
		border-bottom: 1px solid var(--line);
		font-size: 0.875rem;
	}
	.timeline li[data-sanction] .what {
		font-weight: 600;
	}
	.timeline li[data-kind='report_received'] .what {
		color: var(--warn);
	}
	.when {
		color: var(--muted);
	}
	.what {
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.pair {
		margin-inline-start: 6px;
		font-weight: 400;
	}
	.report-list li {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 8px 0;
		border-bottom: 1px solid var(--line);
	}
	.report-list p {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.sub-title {
		margin: 12px 16px 0;
		font-size: 0.875rem;
		color: var(--muted);
	}
	.count {
		margin-inline-start: 4px;
		padding: 0 6px;
		border-radius: 999px;
		background: var(--surface-2);
		color: var(--muted);
		font-size: 0.75rem;
		font-variant-numeric: tabular-nums;
	}
	.card :global([data-slot='tabs-list']) {
		padding: 0 8px;
		border-bottom: 1px solid var(--line);
		overflow-x: auto;
	}
</style>
