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
	import { toast } from '@ui-sdk/svelte/toast';
	import {
		api,
		ApiError,
		messageOf,
		type AccountDetail,
		type PlayerFile,
		type ReportItem
	} from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import Badge from '#lib/components/Badge.svelte';
	import ChatExtract from '#lib/components/ChatExtract.svelte';
	import SanctionDialog from '#lib/components/SanctionDialog.svelte';
	import RealmStateBadge from '#lib/components/RealmStateBadge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { day, detailPairs, fullTime, place, plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin, session } from '#lib/session.svelte.ts';
	import { temporary } from '#lib/temporary.svelte.ts';
	import { setQuery } from '#lib/url.ts';
	import { duration } from '#lib/api/machine.ts';
	import { perfApi, type PlayerGame } from '#lib/api/perf.ts';
	import type { Role } from '#lib/api/index.ts';
	import { LinkButton, ModeDot, Panel, Pill, Stat, type Mode } from '#lib/ui/index.ts';

	const id = $derived(page.params.id ?? '');

	let account = $state<AccountDetail | null>(null);
	let file = $state<PlayerFile | null>(null);
	/** What their game sent of its performance: admins only, and only a linked account. */
	let game = $state<PlayerGame | null>(null);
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
			if (isAdmin())
				perfApi.player(wanted).then(
					(sent) => {
						if (alive && wanted === id) game = sent.sends ? sent : null;
					},
					() => {}
				);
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
		game = null;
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
						? `${username} can no longer create or start realms. Existing realms stay.`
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

	// The head of the file and its panels

	const roleName: Record<Role, string> = {
		admin: 'Admin',
		moderator: 'Moderator',
		host: 'Realm creator'
	};

	/** "Admin · Realm creator", or "no rights". */
	const rightsLine = $derived.by(() => {
		const roles = (['admin', 'moderator', 'host'] as Role[]).filter((role) =>
			account?.roles.includes(role)
		);
		return roles.length ? roles.map((role) => roleName[role]).join(' · ') : 'no rights';
	});

	const nowSecs = $derived(Date.now() / 1000);

	/** "In the lobby of the official server, for 31 min", from the presence. */
	const whereNow = $derived.by((): { mode: Mode; text: string } | null => {
		const now = file?.now;
		if (!now) return null;
		const mode: Mode =
			now.mode === 'official' ? 'official' : now.mode === 'realm' ? 'realms' : 'invites';
		let text: string;
		if (now.mode === 'official')
			text =
				now.place === 'Lobby'
					? 'In the lobby of the official server'
					: `On the official server: ${now.place}`;
		else if (now.mode === 'realm') text = `In the ${now.place.replace(/^Realm /, 'realm ')}`;
		else text = now.place;
		if (now.since) text += `, for ${duration(Math.max(60, nowSecs - now.since))}`;
		return { mode, text };
	});


	/** The time by mode over the file's days: the parts of the bar and their lines. */
	const places = $derived.by(() => {
		if (!file) return [];
		const time = file.time;
		const parts: { mode: Mode; label: string; secs: number; note: string }[] = [
			{
				mode: 'official',
				label: 'Official server',
				secs: time.official,
				note: `${plural(file.profile.played, 'round')} played in all`
			},
			{
				mode: 'realms',
				label: 'Realms',
				secs: time.realm,
				note:
					(account?.realms.filter((realm) => realm.state !== 'archived').length ?? 0) +
						file.member_of.length >
					0
						? `owns ${account?.realms.filter((realm) => realm.state !== 'archived').length ?? 0}, member of ${file.member_of.length}`
						: 'member of no realm'
			}
		];
		// never with whom: only the time, inviting or invited
		if (time.invite_host !== null && time.invite_guest !== null)
			parts.push({
				mode: 'invites',
				label: 'Friend invites',
				secs: time.invite_host + time.invite_guest,
				note:
					time.invite_host + time.invite_guest === 0
						? 'none'
						: `${duration(time.invite_host)} inviting, ${duration(time.invite_guest)} invited`
			});
		return parts;
	});
	const placesTotal = $derived(places.reduce((sum, part) => sum + part.secs, 0));

	function spent(secs: number): string {
		return secs === 0 ? 'none' : secs < 60 ? 'under a minute' : duration(secs);
	}

	/** The lists of the Friends panel, with the counts they are the first of. */
	function friendLists(lists: NonNullable<AccountDetail['friends']['lists']>) {
		const counts = account?.friends;
		return [
			{ label: 'Friends', list: lists.friends, total: counts?.friends ?? 0, since: 'since' },
			{
				label: 'Requests sent',
				list: lists.requests_sent,
				total: counts?.requests_sent ?? 0,
				since: 'sent'
			},
			{
				label: 'Requests received',
				list: lists.requests_received,
				total: counts?.requests_received ?? 0,
				since: 'sent'
			},
			{ label: 'Blocked', list: lists.blocked, total: counts?.blocked ?? 0, since: 'since' }
		];
	}

	const gameSessions = $derived(account?.sessions.filter((item) => item.kind === 'game') ?? []);
	const lastDevice = $derived(gameSessions[0] ?? null);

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
	<a class="back" href={resolve('/players')}>Back to Players</a>

	{#if missing}
		<Panel title="No such account"><p class="muted">It may have been removed.</p></Panel>
	{:else if error && !account}
		<p class="card form-error" role="alert">{error}</p>
	{:else if !account}
		<p class="muted" aria-live="polite">Loading…</p>
	{:else}
		<header class="head">
			<div class="avatar" aria-hidden="true">{account.username.charAt(0).toUpperCase()}</div>
			<div class="who">
				<div class="title">
					<h1>{account.username}</h1>
					<Pill tone={account.status === 'active' ? 'ok' : account.status === 'suspended' ? 'warn' : 'off'}
						>{account.status === 'active' ? 'Active' : account.status === 'suspended' ? 'Suspended' : 'Deleted'}</Pill
					>
					{#if openReports > 0}<Pill tone="warn">{plural(openReports, 'open report')}</Pill>{/if}
					{#if file?.mute}<Pill tone="warn">Muted</Pill>{/if}
					{#if self}<span class="faint">(you)</span>{/if}
				</div>
				<p class="now">
					{#if whereNow}
						<ModeDot mode={whereNow.mode} />{whereNow.text}
					{:else}
						<ModeDot />Offline{#if account.game}, seen <Time at={account.game.seen_at} />{/if}
					{/if}
				</p>
				<p class="line">
					Account made {fullTime(account.created_at)} · {#if account.game?.protocol}game
						on protocol {account.game.protocol}{:else if account.game}game too old to tell its version{:else}never
						played{/if} · {rightsLine}
				</p>
			</div>
			<div class="head-actions">
				<ActionButton blocked={sanctionBlocked} onclick={() => sanction('warn')}>Warn</ActionButton>
				{#if file?.mute}
					<ActionButton blocked={sanctionBlocked} onclick={unmute}>Unmute</ActionButton>
				{:else}
					<ActionButton blocked={sanctionBlocked} onclick={() => sanction('mute')}>Mute…</ActionButton>
				{/if}
				{#if account.status === 'suspended'}
					<ActionButton variant="solid" blocked={sanctionBlocked} onclick={unsuspend}>Unsuspend</ActionButton>
				{:else}
					<ActionButton variant="destructive" blocked={sanctionBlocked} onclick={openSuspend}
						>Suspend…</ActionButton
					>
				{/if}
			</div>
		</header>

		{#if error}
			<div class="card refresh-error" role="alert">
				<p><strong>Could not refresh this account.</strong> {error} What is shown may be out of date.</p>
				<Button onclick={load}>Retry</Button>
			</div>
		{/if}

		{#if account.status === 'suspended'}
			<div class="banner" role="status">
				<strong>Suspended.</strong>
				{account.status_reason ?? 'No reason was given.'}
			</div>
		{:else if account.status === 'deleted'}
			<div class="banner muted-banner" role="status">
				<strong>Deleted</strong>
				{#if account.deleted_at}<Time at={account.deleted_at} />{/if}. The account is kept for the
				record; nothing can be changed.
			</div>
		{/if}

		<div class="columns">
			<div class="column wide">
				{#if file}
					<Panel title="Where they play" note="{spent(placesTotal)} over the last {file.time.days} days">
						{#if placesTotal > 0}
							<div
								class="bar"
								role="img"
								aria-label="Time by place over the last {file.time.days} days: {places
									.map((part) => `${part.label} ${spent(part.secs)}`)
									.join(', ')}"
							>
								{#each places as part (part.mode)}
									{#if part.secs > 0}
										<span style:flex-grow={part.secs} style:background="var(--mode-{part.mode})"></span>
									{/if}
								{/each}
							</div>
						{/if}
						<div class="places">
							{#each places as part (part.mode)}
								<div>
									<div class="place-label"><ModeDot mode={part.mode} />{part.label}</div>
									<div class="place-value">{spent(part.secs)}</div>
									<div class="place-note">{part.note}</div>
								</div>
							{/each}
						</div>
					</Panel>

					{#if game}
						<Panel title="Their game runs" note="over the last {game.days} days">
							<dl class="access">
								<div>
									<dt>Sends performance data</dt>
									<dd>yes{#if game.since}, since {day(game.since)}{/if}</dd>
								</div>
								{#each game.machines as machine, index (machine.gpu + machine.os)}
									<div>
										<dt>{index === 0 ? 'Machine' : 'Also'}</dt>
										<dd>
											{machine.gpu} · {machine.os}{#if machine.ram_mib > 0}&nbsp;·
												{Math.round(machine.ram_mib / 1000)} GB{/if}
										</dd>
									</div>
								{/each}
								<div>
									<dt>Median FPS</dt>
									<dd>
										{#if game.fps !== null}{Math.round(game.fps)}{#if game.under30_share !== null}&nbsp;·
												{(game.under30_share * 100).toFixed(1)} % under 30{/if}{:else}—{/if}
									</dd>
								</div>
								<div>
									<dt>Sessions</dt>
									<dd>{game.sessions} in {game.days} days, {game.sessions_total} in all</dd>
								</div>
							</dl>
							<div>
								<LinkButton
									size="sm"
									href="{resolve('/performance/sessions')}?player={encodeURIComponent(game.username)}"
									>Their sessions</LinkButton
								>
							</div>
						</Panel>
					{/if}

					{@const profile = file.profile}
					<Panel title="On the official server">
						<div class="stats">
							<Stat tile={false} size="sm" label="Level" value={profile.level} note="{profile.xp} xp" />
							<Stat tile={false} size="sm" label="Coins" value={profile.coins} note="the Workshop's shards" />
							<Stat tile={false} size="sm" label="Rounds" value={profile.played} />
							<Stat tile={false} size="sm" label="Wins" value={profile.wins} />
							<Stat
								tile={false}
								size="sm"
								label="Game Nights"
								value={profile.nights_played}
								note="{profile.nights_won} won"
							/>
						</div>
						<p class="muted">
							Wears {#if Object.keys(profile.looks).length === 0}nothing special{:else}<span class="ids"
									>{Object.entries(profile.looks)
										.map(([kind, id]) => `${kind}: ${id}`)
										.join(', ')}</span
								>{/if}. Owns {plural(profile.cosmetics.length, 'cosmetic')}{#if profile.cosmetics.length > 0}
								(<span class="ids">{profile.cosmetics.join(', ')}</span>){/if},
							{#if profile.trophies.length === 0}no trophy yet{:else}{plural(profile.trophies.length, 'trophy', 'trophies')}
								(<span class="ids">{profile.trophies.join(', ')}</span>){/if}.
							{#if profile.party.length === 0}Not in a group right now.{:else}In a group with
								{#each profile.party.filter((member) => member.id !== account?.id) as member, index (member.id)}{#if index > 0},
									{/if}<a href={resolve('/players/[id]', { id: member.id })}>{member.username}</a
									>{#if member.leader}<span class="faint"> (leader)</span>{/if}{/each}.{/if}
						</p>
					</Panel>

					<Panel title="History" flush>
						{#if file.timeline.length === 0}
							<p class="empty">Nothing yet.</p>
						{:else}
							<ol class="timeline" aria-label="History of the player">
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
						{/if}
						{#snippet footer()}
							The latest 100 events.
							{#if admin}<a href="{resolve('/log')}?account={encodeURIComponent(account?.username ?? '')}"
									>Everything about {account?.username} in the log</a
								>{/if}
						{/snippet}
					</Panel>
				{/if}
			</div>

			<div class="column">
				<Panel title="Reports and sanctions">
					{#if file}
						<p>
							{#if openReports > 0}{plural(openReports, 'report')} open.{:else}No report open.{/if}
							{file.reports_received.length > 0
								? `${plural(file.reports_received.length, 'report')} received in all`
								: 'Never reported'}, {file.reports_sent.length > 0
								? `${plural(file.reports_sent.length, 'report')} sent`
								: 'sent no report themselves'}.
						</p>
						<p>
							{#if file.mute}
								Muted {#if file.mute.expires_at}until <Time at={file.mute.expires_at} exact />{:else}until unmuted{/if}
								by {file.mute.muted_by}{#if file.mute.reason}: “{file.mute.reason}”{/if}.
							{:else}
								Not muted.
							{/if}
							{account.status === 'suspended' ? 'Suspended.' : 'Not suspended.'}
						</p>
						{#if file.warnings.length > 0}
							<ul class="warnings" aria-label="Warnings">
								{#each file.warnings as warning (warning.id)}
									<li>
										Warned by {warning.warned_by}, <Time at={warning.created_at} />: “{warning.reason}”.
										<span class="muted"
											>{#if warning.delivered_at}Seen <Time at={warning.delivered_at} />.{:else}Not seen yet.{/if}</span
										>
									</li>
								{/each}
							</ul>
						{:else}
							<p class="muted">Never warned.</p>
						{/if}
						{#each [{ received: true, list: file.reports_received }, { received: false, list: file.reports_sent }] as side (side.received)}
							{#if side.list.length > 0}
								<details class="reports">
									<summary>{side.received ? 'Reports about them' : 'Reports they sent'} ({side.list.length})</summary>
									<ol class="report-list">
										{#each side.list as report (report.id)}
											{@const other = reportOther(report, side.received)}
											<li>
												<p>
													{side.received ? 'By' : 'About'}
													<a href={resolve('/players/[id]', { id: other.id })}>{other.username}</a>: “{report.reason}”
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
								</details>
							{/if}
						{/each}
					{/if}
					<div class="row-actions">
						<LinkButton size="sm" href={resolve('/moderation')}>Open the case</LinkButton>
						{#if openReports > 0}
							<ActionButton blocked={sanctionBlocked} onclick={dismissReports}>Dismiss reports</ActionButton>
						{/if}
					</div>
				</Panel>

				<Panel title="Friends">
					{@const friends = account.friends}
					<dl class="access">
						<div>
							<dt>Friends</dt>
							<dd>{friends.friends === 0 ? 'none' : friends.friends}</dd>
						</div>
						<div>
							<dt>Requests waiting</dt>
							<dd>
								{#if friends.requests_sent + friends.requests_received === 0}none{:else}{friends.requests_sent}
									sent, {friends.requests_received} received{/if}
							</dd>
						</div>
						<div>
							<dt>Players they blocked</dt>
							<dd>{friends.blocked === 0 ? 'none' : friends.blocked}</dd>
						</div>
						<div>
							<dt>Blocked by</dt>
							<dd>
								{#if friends.blocked_by === 0}nobody{:else}<Badge tone={friends.blocked_by >= 3 ? 'warn' : undefined}
										>{plural(friends.blocked_by, 'account')}</Badge
									>{/if}
							</dd>
						</div>
						<div>
							<dt>Settings</dt>
							<dd>
								{friends.settings.accept_requests ? 'takes requests' : 'takes no request'}{#if friends.settings.appear_offline},
									appears offline{/if}
							</dd>
						</div>
					</dl>
					{#if friends.lists}
						{#each friendLists(friends.lists) as side (side.label)}
							{#if side.list.length > 0}
								<details class="reports">
									<summary>{side.label} ({side.total})</summary>
									<ul class="owned" aria-label={side.label}>
										{#each side.list as other (other.id)}
											<li>
												<a href={resolve('/players/[id]', { id: other.id })}>{other.username}</a>
												<span class="faint nowrap">{side.since} <Time at={other.since} /></span>
											</li>
										{/each}
									</ul>
									{#if side.list.length < side.total}
										<p class="capped">The first {side.list.length} of {side.total}.</p>
									{/if}
								</details>
							{/if}
						{/each}
					{:else}
						<p class="muted small">Who they are friends with, and whom they blocked, only an admin sees.</p>
					{/if}
				</Panel>

				<Panel title="Account and access">
					<dl class="access">
						<div>
							<dt>Sessions</dt>
							<dd>
								{#if account.sessions_total === 0}none{:else}{account.sessions_total}: {gameSessions.length} in the
									game, {account.sessions.length - gameSessions.length} in this admin{/if}
							</dd>
						</div>
						<div>
							<dt>Device</dt>
							<dd>
								{#if lastDevice}{lastDevice.device_name ?? 'unnamed'}, since <Time at={lastDevice.created_at} />{:else}—{/if}
							</dd>
						</div>
						<div>
							<dt>Certificate</dt>
							<dd>
								{#if file?.access.certificate_expires_at}valid until <Time
										at={file.access.certificate_expires_at}
										exact
									/>{:else}none valid{/if}
							</dd>
						</div>
						<div>
							<dt>Game version</dt>
							<dd>
								{#if account.game?.protocol}protocol {account.game.protocol}{:else if account.game}too old to tell{:else}—{/if}
							</dd>
						</div>
						<div>
							<dt>Failed logins, 24 h</dt>
							<dd>{file?.access.failed_logins_24h ?? '—'}</dd>
						</div>
					</dl>
					{#if account.sessions.length > 0}
						<details class="sessions">
							<summary>Live sessions</summary>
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
											<th scope="col">Last used</th>
											<th scope="col">Expires</th>
										</tr>
									</thead>
									<tbody>
										{#each account.sessions as item (item.id)}
											<tr>
												<td>{item.kind === 'admin_web' ? 'web admin' : 'game'}</td>
												<td>{item.device_name ?? '—'}</td>
												<td class="nowrap"><Time at={item.last_used_at} /></td>
												<td class="nowrap"><Time at={item.expires_at} /></td>
											</tr>
										{/each}
									</tbody>
								</table>
							</div>
						</details>
					{/if}
					{#if admin}
						<div class="row-actions">
							<ActionButton
								variant="destructive"
								blocked={blockedFor('You cannot reset your own password here.')}
								onclick={resetPassword}>Reset the password</ActionButton
							>
							<ActionButton
								variant="destructive"
								blocked={blockedFor('You cannot end your own sessions here.')}
								onclick={endSessions}>End every session</ActionButton
							>
						</div>
					{/if}
				</Panel>

				<Panel title="Rights and realms">
					<p>
						{account.roles.length === 0 ? 'No right.' : `${rightsLine}.`}
						{#if isHost}May own {plural(account.realm_quota, 'realm')}{:else}Cannot create a realm{/if}, owns
						{account.realms.filter((realm) => realm.state !== 'archived').length}{#if archivedWorlds > 0}
							(and {archivedWorlds} archived){/if}, member of {#if file && file.member_of.length > 0}{#each file.member_of as realm, index (realm.id)}{index > 0 ? ', ' : ''}{realm.name}
								<span class="faint">({realm.role} · {realm.owner})</span>{/each}{:else}none{/if}.
					</p>
					<p class="muted">Can invite friends to their own worlds, like any account.</p>
					{#if account.realms.length > 0}
						<ul class="owned" aria-label="Realms owned">
							{#each account.realms as realm (realm.id)}
								<li>
									<span>{realm.name}</span>
									<RealmStateBadge state={realm.state} />
								</li>
							{/each}
						</ul>
					{/if}
					{#if admin}
						<div class="role-rows" aria-label="Give a right">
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
									<ActionButton blocked={blockedFor(null)} onclick={grantAdmin}>Give</ActionButton>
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
									<ActionButton blocked={blockedFor(null)} onclick={grantModerator}>Give</ActionButton>
								{/if}
							</div>
							<div class="role-row">
								<div>
									<div class="role-name">Realm creator</div>
									<p class="muted small">Creates and runs realms, up to a quota.</p>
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
										}}>Give</ActionButton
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
									<FieldLabel>Realm quota</FieldLabel>
									<div class="row">
										<NumberInput bind:value={quota} min={0} max={100} step={1}>
											<NumberInputGroup>
												<NumberInputDecrement aria-label="Fewer realms" />
												<NumberInputControl />
												<NumberInputIncrement aria-label="More realms" />
											</NumberInputGroup>
										</NumberInput>
										<Button type="submit" disabled={!quotaChanged || deleted}>Save</Button>
									</div>
									<FieldDescription
										>How many realms {account.username} may own, 0 to 100.{isHost
											? ''
											: ' It counts once the account is a realm creator.'}</FieldDescription
									>
								</Field>
							</form>
						</div>
					{/if}
				</Panel>
			</div>
		</div>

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
	.back {
		align-self: flex-start;
		font-size: 0.8125rem;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		gap: 16px;
	}
	.avatar {
		flex: none;
		display: grid;
		place-items: center;
		width: 56px;
		height: 56px;
		background: var(--surface-2);
		border: 2px solid var(--line);
		font-family: var(--display);
		font-size: 1.75rem;
		font-weight: 700;
	}
	.who {
		flex: 1 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.title {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 10px;
	}
	.now {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--fg-2);
	}
	.line {
		font-size: 0.8125rem;
		color: var(--muted);
	}
	.head-actions,
	.row-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.refresh-error {
		flex-direction: row;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		border-color: var(--danger-line);
		color: var(--danger);
	}
	.banner {
		padding: 12px 16px;
		border: 2px solid var(--warn-line);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.muted-banner {
		border-color: var(--line);
		background: var(--surface-2);
		color: var(--fg-2);
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.column {
		flex: 2 1 320px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.column.wide {
		flex: 3 1 480px;
	}
	.bar {
		display: flex;
		gap: 2px;
		height: 14px;
		background: var(--chart-track);
	}
	.bar span {
		flex-basis: 0;
		min-width: 4px;
	}
	.places {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
		gap: 12px;
	}
	.place-label {
		display: flex;
		align-items: center;
		gap: 7px;
		font-size: 0.75rem;
		color: var(--muted);
	}
	.place-value {
		font-family: var(--display);
		font-size: 1.375rem;
		font-weight: 700;
	}
	.place-note {
		font-size: 0.75rem;
		color: var(--muted);
	}
	.stats {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(90px, 1fr));
		gap: 12px;
	}
	.ids {
		overflow-wrap: anywhere;
	}
	.timeline,
	.report-list {
		margin: 0;
		padding: 4px 16px 8px;
		list-style: none;
	}
	.report-list {
		padding: 0;
	}
	.timeline li {
		display: grid;
		grid-template-columns: 11ch 1fr;
		gap: 10px;
		padding: 8px 0;
		border-bottom: 1px solid var(--line-soft);
		font-size: 0.875rem;
	}
	.timeline li[data-sanction] .what {
		font-weight: 600;
	}
	.timeline li[data-kind='report_received'] .what {
		color: var(--warn);
	}
	.when {
		font-family: var(--mono);
		font-size: 0.75rem;
		color: var(--muted);
	}
	.what {
		min-width: 0;
		color: var(--fg-2);
		overflow-wrap: anywhere;
	}
	.pair {
		margin-inline-start: 6px;
		font-weight: 400;
	}
	.warnings {
		margin: 0;
		padding-inline-start: 18px;
		font-size: 0.875rem;
		overflow-wrap: anywhere;
	}
	.reports summary,
	.sessions summary {
		cursor: pointer;
		color: var(--fg-2);
	}
	.report-list li {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 8px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.report-list p {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.access {
		display: flex;
		flex-direction: column;
		margin: 0;
	}
	.access div {
		display: flex;
		justify-content: space-between;
		gap: 12px;
		padding: 7px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.access dt {
		color: var(--muted);
	}
	.access dd {
		margin: 0;
		text-align: right;
	}
	.capped {
		padding: 8px 0 0;
		color: var(--muted);
		font-size: 0.8125rem;
	}
	.owned {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.owned li {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		padding: 6px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.role-rows {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding-top: 12px;
		border-top: 1px solid var(--line-soft);
	}
	.role-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.role-name {
		font-weight: 600;
	}
	.small {
		font-size: 0.8125rem;
	}
	.quota :global([data-slot='number-input-group']) {
		width: 130px;
	}
</style>
