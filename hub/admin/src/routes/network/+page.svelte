<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { Button } from '@ui-sdk/svelte/button';
	import { Field, FieldDescription, FieldError, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { toast } from '@ui-sdk/svelte/toast';
	import {
		api,
		messageOf,
		type AccountRef,
		type InstanceItem,
		type MuteItem,
		type ReportItem
	} from '#lib/api.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import Badge from '#lib/components/Badge.svelte';
	import RealmStateBadge from '#lib/components/RealmStateBadge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { plural } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { networkApi, type ConfigPage, type NetworkOverview } from '#lib/network.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import ConfigCard from '#lib/components/network/ConfigCard.svelte';
	import GamesTable from '#lib/components/network/GamesTable.svelte';
	import LobbyCard from '#lib/components/network/LobbyCard.svelte';
	import SeasonCard from '#lib/components/network/SeasonCard.svelte';

	let overview = $state<NetworkOverview | null>(null);
	let config = $state<ConfigPage | null>(null);
	let instances = $state<InstanceItem[]>([]);
	let running = $state(0);
	let maxRunning = $state(0);
	let reports = $state<ReportItem[]>([]);
	let mutes = $state<MuteItem[]>([]);
	let allInstances = $state(false);
	let allReports = $state(false);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		loading = true;
		try {
			const [nextOverview, nextConfig, network, reported, muted] = await Promise.all([
				networkApi.overview(),
				networkApi.config(),
				api.network(allInstances),
				api.reports(allReports),
				api.mutes()
			]);
			if (ticket !== latest) return;
			overview = nextOverview;
			config = nextConfig;
			instances = network.instances;
			running = network.running;
			maxRunning = network.max_running;
			reports = reported.reports;
			mutes = muted.mutes;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	onMount(load);
	onTopics(['network', 'config', 'realms', 'reports'], load);

	const live = new Set(['starting', 'running', 'stopping']);

	function instanceName(instance: InstanceItem): string {
		return instance.kind === 'lobby' ? 'Lobby' : `Game “${instance.game}”`;
	}

	async function stop(instance: InstanceItem) {
		const name = instanceName(instance);
		const ok = await ask({
			title: `Stop ${name}?`,
			description: `It shuts down${instance.players > 0 ? `, and its ${plural(instance.players, 'player')} are disconnected` : ''}. Nothing of it is saved. The hub starts another one when players need it.`,
			confirmLabel: 'Stop instance',
			destructive: true,
			run: () => api.stopRealm(instance.id)
		});
		if (ok) {
			toast.success(`${name} is stopping.`, { description: 'It stops in the background.' });
			await load();
		}
	}

	// Stopping asks first, as the button does.
	useCommands('network', () => [
		...instances
			.filter((instance) => live.has(instance.state))
			.map((instance) => ({
				id: `network:stop:${instance.id}`,
				label: `Stop ${instanceName(instance)}`,
				group: 'Official server',
				hint: plural(instance.players, 'player'),
				keywords: ['instance', 'shut down'],
				run: () => stop(instance)
			})),
		...reports
			.filter((report) => report.resolved_at === null)
			.map((report) => ({
				id: `network:resolve:${report.id}`,
				label: `Resolve the report about ${report.reported.username}`,
				group: 'Official server',
				hint: report.reason,
				run: () => resolveReport(report)
			}))
	]);

	async function resolveReport(report: ReportItem) {
		try {
			await api.resolveReport(report.id);
			toast.success(`The report about ${report.reported.username} is resolved.`);
			await load();
		} catch (failure) {
			toast.error('Not resolved', { description: messageOf(failure) });
		}
	}

	// Mutes

	let muteName = $state('');
	let muteReason = $state('');
	let muteError = $state<string | null>(null);

	async function muteAccount(account: string, reason: string, shown = account): Promise<boolean> {
		try {
			await api.mute(account, reason.trim());
			toast.success(`${shown} is muted.`, {
				description: 'The servers of the network refuse their chat within a minute.'
			});
			await load();
			return true;
		} catch (failure) {
			muteError = messageOf(failure);
			return false;
		}
	}

	async function submitMute(event: SubmitEvent) {
		event.preventDefault();
		muteError = null;
		if (await muteAccount(muteName.trim(), muteReason)) {
			muteName = '';
			muteReason = '';
		}
	}

	async function muteReported(report: ReportItem) {
		muteError = null;
		if (!(await muteAccount(report.reported.id, report.reason, report.reported.username)) && muteError)
			toast.error('Not muted', { description: muteError });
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
</script>

<svelte:head>
	<title>Official server · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<div class="page-head">
		<h1>Official server</h1>
		<Button onclick={load}>Refresh</Button>
	</div>

	{#if error}
		<p class="card form-error" role="alert">{error}</p>
	{/if}

	{#if overview && config}
		<div class="grid two">
			<LobbyCard {overview} reload={load} />
			<SeasonCard {overview} {config} reload={load} />
		</div>
		<GamesTable {overview} {config} reload={load} />
		<ConfigCard {config} reload={load} />
	{/if}

	<section class="card flush">
		<header>
			<h2>Slots</h2>
			<label class="toggle">
				<input type="checkbox" bind:checked={allInstances} onchange={load} />
				Stopped ones too
			</label>
		</header>
		{#if !loading && instances.length === 0}
			<p class="empty">No lobby or game holds a slot.</p>
		{:else}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Instances">
					<thead>
						<tr>
							<th scope="col">Instance</th>
							<th scope="col">State</th>
							<th scope="col" class="hide-sm">Phase</th>
							<th scope="col" class="num hide-sm">Slot / port</th>
							<th scope="col" class="num">Players</th>
							<th scope="col" class="hide-sm">Since</th>
							<th scope="col"><span class="visually-hidden">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each instances as instance (instance.id)}
							<tr>
								<td>{instanceName(instance)}</td>
								<td>
									<RealmStateBadge state={instance.state} />
									{#if instance.failed_reason}
										<span class="reason" title={instance.failed_reason}>{instance.failed_reason}</span>
									{/if}
								</td>
								<td class="hide-sm">
									{#if instance.phase}<Badge tone="info">{instance.phase}</Badge>{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="num hide-sm">
									{#if instance.slot !== null}{instance.slot}{#if instance.port !== null}<span class="faint"> / {instance.port}</span>{/if}{:else}<span class="faint">—</span>{/if}
								</td>
								<td class="num">{instance.players}</td>
								<td class="hide-sm nowrap"><Time at={instance.state_changed_at} /></td>
								<td class="actions">
									{#if live.has(instance.state)}
										<ActionButton variant="destructive" onclick={() => stop(instance)}>Stop</ActionButton>
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		<footer class="table-foot">
			<span aria-live="polite">{loading ? 'Loading…' : `${running} of ${maxRunning} slots of the network in use`}</span>
		</footer>
	</section>

	<section class="card flush">
		<header>
			<h2>Reports</h2>
			<label class="toggle">
				<input type="checkbox" bind:checked={allReports} onchange={load} />
				Resolved ones too
			</label>
		</header>
		{#if !loading && reports.length === 0}
			<p class="empty">{allReports ? 'No report yet.' : 'No open report.'}</p>
		{:else}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Reports">
					<thead>
						<tr>
							<th scope="col">Reported</th>
							<th scope="col">Reason</th>
							<th scope="col" class="hide-sm">By</th>
							<th scope="col" class="hide-sm">Where</th>
							<th scope="col" class="hide-sm">When</th>
							<th scope="col"><span class="visually-hidden">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each reports as report (report.id)}
							<tr>
								<td>
									<a href={resolve('/accounts/[id]', { id: report.reported.id })}>{report.reported.username}</a>
									{#if report.reported_muted}<Badge tone="warn">muted</Badge>{/if}
								</td>
								<td class="reason-cell">{report.reason}</td>
								<td class="hide-sm">
									<a href={resolve('/accounts/[id]', { id: report.reporter.id })}>{report.reporter.username}</a>
								</td>
								<td class="hide-sm">{report.place ?? '—'}</td>
								<td class="hide-sm nowrap"><Time at={report.created_at} /></td>
								<td class="actions">
									{#if report.resolved_at === null}
										{#if !report.reported_muted}
											<ActionButton variant="destructive" onclick={() => muteReported(report)}>Mute</ActionButton>
										{/if}
										<ActionButton onclick={() => resolveReport(report)}>Resolve</ActionButton>
									{:else}
										<span class="faint">resolved by {report.resolved_by}</span>
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	<section class="card flush">
		<header><h2>Muted accounts</h2></header>
		<form class="mute-form" onsubmit={submitMute}>
			<Field invalid={muteError ? true : undefined}>
				<FieldLabel>Username</FieldLabel>
				<Input bind:value={muteName} required autocomplete="off" onValueChange={() => (muteError = null)} />
				<FieldError match="valueMissing">Name an account.</FieldError>
				{#if muteError}<FieldError match>{muteError}</FieldError>{/if}
			</Field>
			<Field>
				<FieldLabel>Reason</FieldLabel>
				<Input bind:value={muteReason} maxlength={200} autocomplete="off" />
				<FieldDescription>Optional, up to 200 characters.</FieldDescription>
			</Field>
			<Button type="submit" data-variant="destructive">Mute</Button>
		</form>
		{#if !loading && mutes.length === 0}
			<p class="empty">Nobody is muted.</p>
		{:else}
			<div class="table-wrap" aria-busy={loading}>
				<table aria-label="Muted accounts">
					<thead>
						<tr>
							<th scope="col">Account</th>
							<th scope="col">Reason</th>
							<th scope="col" class="hide-sm">By</th>
							<th scope="col" class="hide-sm">Since</th>
							<th scope="col"><span class="visually-hidden">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each mutes as mute (mute.account.id)}
							<tr>
								<td><a href={resolve('/accounts/[id]', { id: mute.account.id })}>{mute.account.username}</a></td>
								<td class="reason-cell">{mute.reason ?? '—'}</td>
								<td class="hide-sm">{mute.muted_by}</td>
								<td class="hide-sm nowrap"><Time at={mute.created_at} /></td>
								<td class="actions">
									<ActionButton onclick={() => unmute(mute.account)}>Unmute</ActionButton>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>

<style>
	.toggle {
		display: inline-flex;
		gap: 0.4em;
		align-items: center;
		font-size: 0.875rem;
		color: var(--muted);
	}
	.reason-cell {
		max-width: 32ch;
		overflow-wrap: anywhere;
	}
	.mute-form {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		align-items: flex-start;
		padding: 12px 16px;
	}
	.mute-form :global(> *) {
		flex: 1 1 14rem;
	}
	.mute-form > :global(button) {
		flex: 0 0 auto;
		margin-top: 1.6rem;
	}
</style>
