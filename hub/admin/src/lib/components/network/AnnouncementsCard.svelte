<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import Badge, { type Tone } from '#lib/components/Badge.svelte';
	import { fullTime } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { networkApi, type AnnouncementItem, type AnnouncementState } from '#lib/api/official.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	const MAX_LENGTH = 200;

	const tone: Record<AnnouncementState, Tone> = {
		scheduled: 'info',
		running: 'ok',
		over: 'muted'
	};

	let announcements = $state<AnnouncementItem[]>([]);
	let error = $state<string | null>(null);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const page = await networkApi.announcements();
			if (ticket !== latest) return;
			announcements = page.announcements;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
	}

	onMount(load);
	onTopics(['network'], load);

	const live = $derived(announcements.filter((item) => item.state !== 'over'));
	const past = $derived(announcements.filter((item) => item.state === 'over'));

	// The form

	let text = $state('');
	let startsAt = $state('');
	let endsAt = $state('');
	let formError = $state<string | null>(null);
	let busy = $state(false);
	let textInput = $state<HTMLInputElement | null>(null);

	/** Unix seconds of a `datetime-local` value, in the admin's time; none when empty. */
	function seconds(value: string): number | undefined {
		if (!value) return undefined;
		const at = new Date(value).getTime();
		return Number.isFinite(at) ? Math.floor(at / 1000) : undefined;
	}

	async function announce(event: SubmitEvent) {
		event.preventDefault();
		formError = null;
		busy = true;
		try {
			const made = await networkApi.announce(text.trim(), seconds(startsAt), seconds(endsAt));
			toast.success(made.state === 'scheduled' ? 'Announcement scheduled.' : 'Announcement sent.', {
				description: 'The servers of the network tell it in their chat within a minute.'
			});
			text = '';
			startsAt = '';
			endsAt = '';
			await load();
		} catch (failure) {
			formError = messageOf(failure);
		} finally {
			busy = false;
		}
	}

	async function stop(item: AnnouncementItem) {
		const ok = await ask({
			title: item.state === 'scheduled' ? 'Cancel this announcement?' : 'Stop this announcement?',
			description: `“${item.text}” ends now: the servers stop telling it to the players who join, within a minute.`,
			confirmLabel: item.state === 'scheduled' ? 'Cancel it' : 'Stop it',
			destructive: true,
			run: () => networkApi.stopAnnouncement(item.id)
		});
		if (ok) {
			toast.success('Announcement stopped.');
			await load();
		}
	}

	function when(item: AnnouncementItem): string {
		const from = fullTime(item.starts_at);
		return item.ends_at === null ? `from ${from}, until stopped` : `${from} → ${fullTime(item.ends_at)}`;
	}

	useCommands('network:announcements', () => [
		{
			id: 'network:announce',
			label: 'New announcement',
			group: 'Official server',
			keywords: ['announce', 'message', 'maintenance', 'chat'],
			run: () => textInput?.focus()
		},
		...live.map((item) => ({
			id: `network:announcement:stop:${item.id}`,
			label: `Stop announcement “${item.text}”`,
			group: 'Official server',
			hint: item.state,
			keywords: ['announcement', 'cancel'],
			run: () => stop(item)
		}))
	]);
</script>

<section class="card" aria-labelledby="announcements-title">
	<header class="row">
		<h2 id="announcements-title">Announcements</h2>
		<span class="faint">Told in the chat of every server of the network, and to each player who joins while it runs.</span>
	</header>

	<form class="announce" onsubmit={announce}>
		<label class="field wide">
			<span>Text</span>
			<input
				bind:this={textInput}
				bind:value={text}
				maxlength={MAX_LENGTH}
				required
				autocomplete="off"
				placeholder="Maintenance at 21:00"
			/>
			<span class="faint">{MAX_LENGTH - text.length} characters left</span>
		</label>
		<label class="field">
			<span>Starts</span>
			<input type="datetime-local" bind:value={startsAt} />
			<span class="faint">Now when empty</span>
		</label>
		<label class="field">
			<span>Ends</span>
			<input type="datetime-local" bind:value={endsAt} />
			<span class="faint">Until stopped when empty</span>
		</label>
		<div class="submit">
			<Button type="submit" data-variant="solid" disabled={busy}>Announce</Button>
		</div>
		{#if formError}<p class="form-error wide" role="alert">{formError}</p>{/if}
	</form>

	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{/if}

	{#if live.length === 0}
		<p class="empty">No announcement running or to come.</p>
	{:else}
		<ul class="items" aria-label="Announcements running or to come">
			{#each live as item (item.id)}
				<li>
					<Badge tone={tone[item.state]}>{item.state}</Badge>
					<span class="text">{item.text}</span>
					<span class="faint">{when(item)} · {item.created_by}</span>
					<ActionButton variant="destructive" onclick={() => stop(item)}
						>{item.state === 'scheduled' ? 'Cancel' : 'Stop'}</ActionButton
					>
				</li>
			{/each}
		</ul>
	{/if}

	{#if past.length > 0}
		<details>
			<summary>Past announcements ({past.length})</summary>
			<ul class="items" aria-label="Past announcements">
				{#each past as item (item.id)}
					<li>
						<Badge tone={tone[item.state]}>over</Badge>
						<span class="text">{item.text}</span>
						<span class="faint"
							>{when(item)} · {item.created_by}{#if item.stopped_by} · stopped by {item.stopped_by}{/if}</span
						>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
</section>

<style>
	.row h2 {
		margin: 0;
	}
	.announce {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 0.875rem;
	}
	.field > span:first-child {
		color: var(--muted);
	}
	.wide {
		flex: 1 1 100%;
	}
	.field input {
		height: 32px;
		padding: 0 8px;
		border: 1px solid var(--line-strong);
		border-radius: 0;
		background: var(--surface);
		color: var(--fg);
	}
	.submit {
		padding-bottom: 22px;
	}
	.items {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.items li {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 10px;
		align-items: center;
	}
	.text {
		flex: 1 1 12rem;
		overflow-wrap: anywhere;
	}
	summary {
		cursor: pointer;
		color: var(--muted);
		margin-bottom: 8px;
	}
</style>
