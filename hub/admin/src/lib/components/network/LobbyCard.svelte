<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import Badge, { type Tone } from '#lib/components/Badge.svelte';
	import Time from '#lib/components/Time.svelte';
	import { plural } from '#lib/format.ts';
	import { clock, duration, networkApi, type LobbyCardState, type NetworkOverview } from '#lib/api/official.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	let { overview, reload }: { overview: NetworkOverview; reload: () => unknown } = $props();

	const label: Record<LobbyCardState, string> = {
		asleep: 'Asleep',
		starting: 'Starting',
		open: 'Open',
		stopping: 'Stopping',
		failed: 'Failed'
	};
	const tone: Record<LobbyCardState, Tone> = {
		asleep: 'muted',
		starting: 'info',
		open: 'ok',
		stopping: 'warn',
		failed: 'danger'
	};

	const lobby = $derived(overview.lobby);
	const sleep = $derived(overview.sleep);
	const awake = $derived(lobby.state === 'open' || lobby.state === 'starting');

	/** Why it sleeps, or how it fared. */
	const why = $derived.by(() => {
		switch (lobby.state) {
			case 'asleep':
				if (lobby.since === null) return 'No lobby has run yet · wakes when a player joins';
				if (lobby.idle_stopped_after !== null)
					return `Stopped at ${clock(lobby.since)} after ${duration(lobby.idle_stopped_after)} without a player · wakes when a player joins`;
				return `Stopped at ${clock(lobby.since)} · wakes when a player joins`;
			case 'failed':
				return `Failed at ${lobby.since === null ? '?' : clock(lobby.since)}${lobby.failed_reason ? `: ${lobby.failed_reason}` : ''} · the next player starts another`;
			case 'starting':
				return 'Its server is starting; players wait for it.';
			case 'stopping':
				return 'Its server is stopping.';
			case 'open':
				return `${plural(lobby.lobbies, 'lobby', 'lobbies')} open · sleeps after ${duration(sleep.idle_seconds)} without a player`;
		}
	});

	async function wake() {
		try {
			const woke = await networkApi.wake();
			if (woke.started) toast.success('The lobby is starting.', { description: 'It opens in a few seconds.' });
			else toast.info('The lobby is already up.');
			await reload();
		} catch (failure) {
			toast.error('Not woken', { description: messageOf(failure) });
		}
	}

	// Sleep settings

	let editing = $state(false);
	let idleMinutes = $state(10);
	let graceSeconds = $state(30);

	function edit() {
		idleMinutes = Math.round(sleep.idle_seconds / 60);
		graceSeconds = sleep.ending_grace_seconds;
		editing = true;
	}

	async function saveSleep(event: SubmitEvent) {
		event.preventDefault();
		const idle = Math.round(idleMinutes * 60);
		const ok = await ask({
			title: 'Change when the network sleeps?',
			description: `Lobbies and games stop after ${duration(idle)} without a player, and a game whose round ended after ${graceSeconds} s. The monitor uses it at its next check.`,
			confirmLabel: 'Save',
			run: () => networkApi.setSleep(idle, graceSeconds)
		});
		if (ok) {
			editing = false;
			toast.success('Saved.');
			await reload();
		}
	}

	useCommands('network:lobby', () =>
		awake
			? []
			: [
					{
						id: 'network:wake',
						label: 'Wake the lobby',
						group: 'Official server',
						hint: label[lobby.state],
						keywords: ['start', 'lobby', 'official'],
						run: wake
					}
				]
	);
</script>

<section class="card lobby" aria-labelledby="lobby-title">
	<header class="row head">
		<h2 id="lobby-title">Lobby</h2>
		<Badge tone={tone[lobby.state]}>{label[lobby.state]}</Badge>
		{#if lobby.since !== null}<span class="faint">since <Time at={lobby.since} /></span>{/if}
		<span class="grow"></span>
		{#if !awake}
			<Button data-variant="solid" onclick={wake}>Wake it now</Button>
		{/if}
	</header>
	<p class="muted why">{why}</p>
	<dl class="facts">
		<dt>Players</dt>
		<dd>{lobby.players} in lobbies · {overview.players} on the network</dd>
		<dt>Slots</dt>
		<dd>{overview.slots_used} of {overview.slots} in use</dd>
		<dt>Sleeps after</dt>
		<dd>
			{#if editing}
				<form class="sleep-form" onsubmit={saveSleep}>
					<label>
						<span>Without a player</span>
						<input
							type="number"
							min={sleep.idle_bounds[0] / 60}
							max={sleep.idle_bounds[1] / 60}
							step="1"
							required
							bind:value={idleMinutes}
						/> min
					</label>
					<label>
						<span>Round over</span>
						<input
							type="number"
							min={sleep.ending_grace_bounds[0]}
							max={sleep.ending_grace_bounds[1]}
							step="1"
							required
							bind:value={graceSeconds}
						/> s
					</label>
					<Button type="submit" data-variant="solid">Save</Button>
					<Button type="button" onclick={() => (editing = false)}>Cancel</Button>
				</form>
				<span class="faint"
					>Defaults: {duration(sleep.default_idle_seconds)}, {sleep.default_ending_grace_seconds} s. Realms
					keep theirs.</span
				>
			{:else}
				{duration(sleep.idle_seconds)} without a player · {sleep.ending_grace_seconds} s once a round is over
				<Button onclick={edit}>Change</Button>
			{/if}
		</dd>
	</dl>
</section>

<style>
	.head h2 {
		margin: 0;
	}
	.grow {
		flex: 1;
	}
	.why {
		margin: 0;
	}
	.sleep-form {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: center;
	}
	.sleep-form label {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	.sleep-form label span {
		color: var(--muted);
	}
	input[type='number'] {
		width: 6em;
		height: 32px;
		padding: 0 8px;
		border: 1px solid var(--line-strong);
		border-radius: 0;
		background: var(--surface);
		color: var(--fg);
	}
</style>
