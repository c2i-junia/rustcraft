<!-- Staff and rights (admins only): the three roles with who holds them and Take back, Give a
     right, the realm creators with their quota, the sessions signed in to this admin with End,
     and what each role opens here, read from the sidebar's pages so that it stays true. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf, type AccountRef, type Role } from '#lib/api/index.ts';
	import { MAX_QUOTA, staffApi, type AdminWebSession, type Holder, type StaffPage } from '#lib/api/staff.ts';
	import { ask } from '#lib/confirm.ts';
	import { plural, sinceNow } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { NAV } from '#lib/nav.ts';
	import { session } from '#lib/session.svelte.ts';
	import { Button, ModeDot, PageHeader, Panel, Table } from '#lib/ui/index.ts';

	let data = $state<StaffPage | null>(null);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const page = await staffApi.staff();
			if (ticket !== latest) return;
			data = page;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
	}

	onMount(load);
	onTopics(['accounts', 'realms'], load);

	const me = $derived(session.me?.id ?? null);
	const day = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
	const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });

	function by(actor: string | null): string {
		return actor ? actor.replace(/^(admin|moderator):/, '') : '';
	}

	// The roles

	interface RoleCard {
		role: Role;
		name: string;
		can: string;
		rule: string;
		holders: Holder[];
	}

	const roles = $derived<RoleCard[]>(
		data
			? [
					{
						role: 'admin',
						name: 'Admin',
						can: 'Everything: the machine, deployments, rights, and all a moderator does.',
						rule: 'Also updates the hub from the game.',
						holders: data.roles.admin
					},
					{
						role: 'moderator',
						name: 'Moderator',
						can: 'Reads the map and the official server. Deals with players: warns, mutes, suspends.',
						rule: 'No machine, no rights, no configuration.',
						holders: data.roles.moderator
					},
					{
						role: 'host',
						name: 'Realm creator',
						can: 'A right in the game, not in this admin: may create realms, up to a quota.',
						rule: 'Called "host" in the database and the command line.',
						holders: data.roles.host
					}
				]
			: []
	);

	function holderNote(card: RoleCard, holder: Holder): string {
		if (card.role === 'host') {
			const creator = data?.creators.find((c) => c.account.id === holder.account.id);
			if (creator) return `${creator.used} of ${creator.quota}`;
		}
		const since = `since ${day.format(new Date(holder.granted_at * 1000))}`;
		return holder.granted_by ? `given by ${by(holder.granted_by)}, ${sinceNow(holder.granted_at)}` : since;
	}

	async function takeBack(card: RoleCard, account: AccountRef) {
		const effect =
			card.role === 'host'
				? 'Their realms stay: their members still start and play them, but they cannot make a new one.'
				: card.role === 'admin'
					? 'They lose every right of an admin at once, here and in the game.'
					: 'They can no longer log in to this admin.';
		const ok = await ask({
			title: `Take ${card.name} back from ${account.username}?`,
			description: `${effect} The log keeps it under your name.`,
			confirmLabel: 'Take back',
			destructive: true,
			run: () => api.revoke(account.id, card.role)
		});
		if (ok) {
			toast.success(`${account.username} is no longer ${card.name.toLowerCase()}.`);
			await load();
		}
	}

	// Give a right

	let giving = $state(false);
	let username = $state('');
	let role = $state<Role>('moderator');
	let quota = $state(1);
	let giveError = $state<string | null>(null);
	let nameInput = $state<HTMLInputElement | null>(null);

	const roleNames: Record<Role, string> = { admin: 'Admin', moderator: 'Moderator', host: 'Realm creator' };

	async function startGiving() {
		giving = true;
		giveError = null;
		await Promise.resolve();
		nameInput?.focus();
	}

	async function give(event: SubmitEvent) {
		event.preventDefault();
		giveError = null;
		const wanted = username.trim();
		let found: AccountRef | undefined;
		try {
			const { accounts } = await api.accounts({ q: wanted, limit: 20 });
			found = accounts.find((account) => account.username.toLowerCase() === wanted.toLowerCase());
		} catch (failure) {
			giveError = messageOf(failure);
			return;
		}
		if (!found) {
			giveError = `No player is named “${wanted}”.`;
			return;
		}
		const account = found;
		const ok = await ask({
			title: `Make ${account.username} ${roleNames[role].toLowerCase()}?`,
			description:
				role === 'admin'
					? 'An admin can do everything here, give and take rights, and update the hub from the game.'
					: role === 'moderator'
						? 'They can log in to this admin, read the map and the official server, and warn, mute and suspend players.'
						: `They can create ${plural(quota, 'realm')} in the game.`,
			confirmLabel: 'Give the right',
			run: () => api.grant(account.id, role, role === 'host' ? quota : undefined)
		});
		if (ok) {
			toast.success(`${account.username} is ${roleNames[role].toLowerCase()}.`);
			giving = false;
			username = '';
			await load();
		}
	}

	// Quotas

	async function changeQuota(account: AccountRef, to: number) {
		try {
			await api.setQuota(account.id, to);
			await load();
		} catch (failure) {
			toast.error('The quota did not change', { description: messageOf(failure) });
		}
	}

	// Sessions of this admin

	function sessionLine(item: AdminWebSession): string {
		if (item.current) return `This session · opened ${clock.format(new Date(item.created_at * 1000))}`;
		return `Last active ${sinceNow(item.last_used_at)} · ends ${sinceNow(item.expires_at)}`;
	}

	async function endSession(item: AdminWebSession) {
		const ok = await ask({
			title: `End the admin session of ${item.account.username}?`,
			description: 'They are logged out of this admin at once, and must log in again. Their game is not touched.',
			confirmLabel: 'End it',
			destructive: true,
			run: () => staffApi.endSession(item.id)
		});
		if (ok) {
			toast.success(`${item.account.username} is logged out of this admin.`);
			await load();
		}
	}

	// What each role opens

	/** What a moderator does on each page beyond reading it, or that they do not see it. */
	const moderatorAccess: Record<string, string> = {
		players: 'Acts',
		moderation: 'Acts',
		log: 'Own actions'
	};
	const matrix = NAV.flatMap((group) => group.pages).map((page) => ({
		id: page.id,
		label: page.label,
		mode: page.mode,
		moderator: moderatorAccess[page.id] ?? (page.adminOnly ? 'No access' : 'Reads')
	}));
</script>

<svelte:head>
	<title>Staff and rights · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader eyebrow="People" title="Staff and rights" subtitle="Who can do what: in this admin, and in the game.">
		{#snippet actions()}
			<Button variant="primary" onclick={startGiving}>Give a right</Button>
		{/snippet}
	</PageHeader>

	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{/if}

	{#if giving}
		<Panel title="Give a right">
			<form class="give" onsubmit={give}>
				<label>
					<span>Player</span>
					<input bind:this={nameInput} bind:value={username} required maxlength="32" autocomplete="off" placeholder="username" />
				</label>
				<label>
					<span>Role</span>
					<select bind:value={role}>
						<option value="moderator">Moderator</option>
						<option value="host">Realm creator</option>
						<option value="admin">Admin</option>
					</select>
				</label>
				{#if role === 'host'}
					<label>
						<span>Realms</span>
						<input type="number" min="1" max={MAX_QUOTA} step="1" required bind:value={quota} />
					</label>
				{/if}
				<Button type="submit" variant="primary">Give</Button>
				<Button onclick={() => (giving = false)}>Cancel</Button>
			</form>
			{#if giveError}<p class="form-error" role="alert">{giveError}</p>{/if}
		</Panel>
	{/if}

	{#if data}
		<section class="roles" aria-label="Roles">
			{#each roles as card (card.role)}
				<Panel title={card.name} count={card.holders.length}>
					{#snippet footer()}{card.rule}{/snippet}
					<p class="can">{card.can}</p>
					{#if card.holders.length === 0}
						<p class="muted">Nobody.</p>
					{:else}
						<ul class="people">
							{#each card.holders as holder (holder.account.id)}
								<li>
									<span class="person">
										<a href={resolve('/players/[id]', { id: holder.account.id })}>{holder.account.username}</a>
										<span class="muted">{holderNote(card, holder)}</span>
									</span>
									{#if !(card.role === 'admin' && holder.account.id === me)}
										<Button
											size="sm"
											aria-label="Take {card.name} from {holder.account.username}"
											onclick={() => takeBack(card, holder.account)}>Take back</Button
										>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
				</Panel>
			{/each}
		</section>

		<div class="columns">
			<div class="main">
				<Panel
					title="Realm creators"
					note="{plural(data.totals.realms, 'realm')} made of {data.totals.allowed} allowed · {data.totals.max_running} can run at once"
					flush
				>
					{#snippet footer()}
						Taking the right back keeps the realms: their members still start and play them, but no new one
						can be made. Inviting friends needs no right.
					{/snippet}
					{#if data.creators.length === 0}
						<p class="empty">No realm creator.</p>
					{:else}
						<Table label="Realm creators" minWidth={560}>
							<thead>
								<tr>
									<th scope="col">Player</th>
									<th scope="col">Realms</th>
									<th scope="col">Used</th>
									<th scope="col">Quota</th>
									<th scope="col">Since</th>
								</tr>
							</thead>
							<tbody>
								{#each data.creators as creator (creator.account.id)}
									<tr>
										<th scope="row">
											<a href={resolve('/players/[id]', { id: creator.account.id })}>{creator.account.username}</a>
										</th>
										<td>
											{#if creator.realms.length === 0}
												<span class="faint">none yet</span>
											{:else}
												{#each creator.realms as realm, index (realm.id)}{index > 0 ? ', ' : ''}<a
														href={resolve('/realms')}>{realm.name}</a
													>{/each}
											{/if}
										</td>
										<td>
											<span class="pips" role="img" aria-label="{creator.used} of {creator.quota} used">
												{#each Array.from({ length: Math.max(creator.quota, creator.used) }) as _, index (index)}
													<span class="pip" class:filled={index < creator.used}></span>
												{/each}
											</span>
										</td>
										<td>
											<span class="quota">
												<Button
													size="sm"
													aria-label="Lower the quota of {creator.account.username}"
													disabled={creator.quota <= 0}
													onclick={() => changeQuota(creator.account, creator.quota - 1)}>−</Button
												>
												<span class="quota-value">{creator.quota}</span>
												<Button
													size="sm"
													aria-label="Raise the quota of {creator.account.username}"
													disabled={creator.quota >= MAX_QUOTA}
													onclick={() => changeQuota(creator.account, creator.quota + 1)}>+</Button
												>
											</span>
										</td>
										<td>{creator.since ? day.format(new Date(creator.since * 1000)) : '—'}</td>
									</tr>
								{/each}
							</tbody>
						</Table>
					{/if}
				</Panel>

				<Panel title="Signed in to this admin" count={data.sessions.length}>
					{#snippet footer()}
						A session lasts 12 hours without use, 24 at most. Ending one logs that person out of this admin
						only.
					{/snippet}
					<ul class="sessions">
						{#each data.sessions as item (item.id)}
							<li>
								<span class="dot" data-current={item.current} aria-hidden="true"></span>
								<span class="session-who">
									<a href={resolve('/players/[id]', { id: item.account.id })}>{item.account.username}</a>
									<span class="faint">{item.role}</span>
								</span>
								<span class="muted session-what">{sessionLine(item)}</span>
								{#if !item.current}
									<Button
										size="sm"
										aria-label="End the admin session of {item.account.username}"
										onclick={() => endSession(item)}>End</Button
									>
								{/if}
							</li>
						{/each}
					</ul>
				</Panel>
			</div>

			<div class="side">
				<Panel title="What each role opens here" flush>
					{#snippet footer()}
						An admin cannot take their own admin right, suspend themselves or end their own session here: a
						second admin must.
					{/snippet}
					<Table label="What each role opens" minWidth={320}>
						<thead>
							<tr>
								<th scope="col">Page</th>
								<th scope="col">Admin</th>
								<th scope="col">Moderator</th>
							</tr>
						</thead>
						<tbody>
							{#each matrix as row (row.id)}
								<tr>
									<th scope="row"><span class="page-name"><ModeDot mode={row.mode} />{row.label}</span></th>
									<td class="acts">Acts</td>
									<td
										class:acts={row.moderator === 'Acts'}
										class:none={row.moderator === 'No access'}>{row.moderator}</td
									>
								</tr>
							{/each}
						</tbody>
					</Table>
				</Panel>
			</div>
		</div>
	{:else if !error}
		<p class="muted">Loading…</p>
	{/if}
</div>

<style>
	.roles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
		gap: 12px;
		align-items: start;
	}
	.can {
		margin: 0 0 10px;
		color: var(--fg-2);
		font-size: 13px;
	}
	.people,
	.sessions {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.people li,
	.sessions li {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 36px;
		border-bottom: 1px solid var(--line-soft);
	}
	.person {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 8px;
		align-items: baseline;
	}
	.person .muted,
	.session-what {
		font-size: 12px;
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
		gap: 16px;
	}
	.side {
		flex: 2 1 300px;
		min-width: 0;
	}
	.pips {
		display: inline-flex;
		gap: 3px;
		vertical-align: middle;
	}
	.pip {
		width: 9px;
		height: 14px;
		background: var(--line);
	}
	.pip.filled {
		background: var(--mode-realms);
	}
	.quota {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.quota-value {
		min-width: 2ch;
		text-align: center;
		font-family: var(--mono);
	}
	.dot {
		width: 9px;
		height: 9px;
		background: var(--off-dot);
	}
	.dot[data-current='true'] {
		background: var(--ok-dot);
	}
	.session-who {
		display: flex;
		gap: 6px;
		align-items: baseline;
	}
	.session-what {
		flex: 1;
	}
	.page-name {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	td.acts {
		color: var(--ok);
	}
	td.none {
		color: var(--faint);
	}
	.give {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 14px;
		align-items: flex-end;
	}
	.give label {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 13px;
		color: var(--fg-2);
	}
	.give input,
	.give select {
		height: 34px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
	}
	.give input[type='number'] {
		width: 6em;
	}
</style>
