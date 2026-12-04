<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import {
		Dialog,
		DialogBackdrop,
		DialogClose,
		DialogContent,
		DialogDescription,
		DialogTitle
	} from '@ui-sdk/svelte/dialog';
	import { toast } from '@ui-sdk/svelte/toast';
	import { ApiError, messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	import { Panel, Table, Tag } from '#lib/ui/index.ts';
	import { plural } from '#lib/format.ts';
	import {
		draftBase,
		networkApi,
		rewardText,
		REWARDS,
		type ConfigPage,
		type GameConfig,
		type GameItem,
		type NetworkOverview
	} from '#lib/api/official.ts';
	import { useCommands } from '#lib/palette.svelte.ts';

	let {
		overview,
		config,
		reload
	}: { overview: NetworkOverview; config: ConfigPage; reload: () => unknown } = $props();

	/** The game in the draft, when the draft changes it. */
	function drafted(id: string): GameConfig | undefined {
		return config.draft?.config.games.find((game) => game.id === id);
	}

	function changedInDraft(game: GameItem): boolean {
		const draft = drafted(game.id);
		if (!config.draft) return false;
		if (!draft) return true;
		const now = config.current.config.games.find((other) => other.id === game.id);
		return JSON.stringify(draft) !== JSON.stringify(now);
	}

	// The kill switch publishes at once: a game is turned off now, not at the next publication.
	async function toggle(game: GameItem) {
		const on = !game.enabled;
		const ok = await ask({
			title: on ? `Turn ${game.name} on?` : `Turn ${game.name} off?`,
			description: on
				? 'The queue takes players to it again, and Game Nights and the season poster may pick it. This publishes a new version of the configuration at once.'
				: `The queue stops taking players to it, and Game Nights and the season poster leave it out. ${game.instances > 0 ? `Its ${plural(game.instances, 'instance')} running finish their rounds as usual. ` : ''}This publishes a new version of the configuration at once${config.draft ? ', and turns it off in the draft too' : ''}.`,
			confirmLabel: on ? 'Turn on' : 'Turn off',
			destructive: !on,
			run: () => networkApi.setEnabled(game.id, on)
		});
		if (ok) {
			toast.success(`${game.name} is ${on ? 'on' : 'off'}.`);
			await reload();
		}
	}

	useCommands('network:games', () =>
		overview.games.map((game) => ({
			id: `network:toggle:${game.id}`,
			label: `${game.enabled ? 'Turn off' : 'Turn on'} ${game.name}`,
			group: 'Official server',
			hint: game.enabled ? 'on' : 'off',
			keywords: ['game', 'disable', 'enable', 'kill switch', game.id],
			run: () => toggle(game)
		}))
	);

	// Editing a game, in the draft

	let editing = $state<GameConfig | null>(null);
	let editIndex = $state(-1);
	let open = $state(false);
	let problems = $state<Record<string, string>>({});
	let formError = $state<string | null>(null);

	function edit(game: GameItem) {
		const base = draftBase(config);
		editIndex = base.games.findIndex((other) => other.id === game.id);
		if (editIndex < 0) return;
		editing = { ...base.games[editIndex], rewards: { ...base.games[editIndex].rewards } };
		problems = {};
		formError = null;
		open = true;
	}

	function problem(field: string): string | undefined {
		return problems[`games[${editIndex}].${field}`];
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!editing) return;
		const next = draftBase(config);
		const rewards = Object.fromEntries(
			Object.entries(editing.rewards).filter(([, coins]) => Number(coins) > 0)
		);
		next.games[editIndex] = { ...editing, rewards };
		try {
			await networkApi.saveDraft(next);
			open = false;
			toast.success(`${editing.name} is changed in the draft.`, { description: 'Publish the draft to use it.' });
			await reload();
		} catch (failure) {
			if (failure instanceof ApiError && failure.problems.length) {
				problems = Object.fromEntries(failure.problems.map((p) => [p.field, p.message]));
				const elsewhere = failure.problems.filter(
					(p) => !p.field.startsWith(`games[${editIndex}].`)
				);
				formError = elsewhere.length ? elsewhere.map((p) => p.message).join(' · ') : null;
			} else formError = messageOf(failure);
		}
	}
</script>

<Panel title="All games" count={overview.games.length} flush>
	{#snippet footer()}
		Turning a game off closes its portal in the lobby at once; rounds already running finish. Edit
		writes to the draft of the configuration: nothing changes for players until it is published.
	{/snippet}
	<Table label="All games" minWidth={720}>
			<thead>
				<tr>
					<th scope="col">Game</th>
					<th scope="col">On</th>
					<th scope="col" class="num hide-sm">Players</th>
					<th scope="col" class="hide-sm">Coins</th>
					<th scope="col" class="num">Rounds, 7 days</th>
					<th scope="col" class="num hide-sm">Now</th>
					<th scope="col"><span class="visually-hidden">Actions</span></th>
				</tr>
			</thead>
			<tbody>
				{#each overview.games as game (game.id)}
					<tr class:off={!game.enabled}>
						<td>
							{game.name} <span class="faint mono-small">{game.id}</span>
							{#if changedInDraft(game)}<Tag tone="info">draft</Tag>{/if}
						</td>
						<td>
							<label class="switch">
								<input
									type="checkbox"
									role="switch"
									checked={game.enabled}
									aria-label={`${game.name} on`}
									onclick={(event) => {
										event.preventDefault();
										toggle(game);
									}}
								/>
								<span>{game.enabled ? 'on' : 'off'}</span>
							</label>
						</td>
						<td class="num hide-sm">{game.min_players}–{game.max_players}</td>
						<td class="hide-sm">{rewardText(game.rewards)}</td>
						<td class="num">{game.rounds_week}</td>
						<td class="num hide-sm">
							{#if game.instances > 0}{plural(game.players, 'player')} · {game.instances}{:else}<span class="faint">—</span>{/if}
						</td>
						<td class="actions"><ActionButton onclick={() => edit(game)}>Edit</ActionButton></td>
					</tr>
				{/each}
			</tbody>
	</Table>
</Panel>

<Dialog bind:open>
	<DialogBackdrop />
	<DialogContent>
		{#if editing}
			<form class="stack-tight game-form" onsubmit={save}>
				<DialogTitle>{editing.name} <span class="faint mono-small">{editing.id}</span></DialogTitle>
				<DialogDescription>Saved to the draft of the configuration; publish it to use it.</DialogDescription>
				<label class="field">
					<span>Name</span>
					<input bind:value={editing.name} maxlength="40" required />
					{#if problem('name')}<span class="form-error">{problem('name')}</span>{/if}
				</label>
				<div class="pair">
					<label class="field">
						<span>Fewest players</span>
						<input type="number" min="1" max="64" step="1" required bind:value={editing.min_players} />
						{#if problem('min_players')}<span class="form-error">{problem('min_players')}</span>{/if}
					</label>
					<label class="field">
						<span>Most players</span>
						<input type="number" min="1" max="64" step="1" required bind:value={editing.max_players} />
						{#if problem('max_players')}<span class="form-error">{problem('max_players')}</span>{/if}
					</label>
				</div>
				<fieldset>
					<legend>Coins of a round</legend>
					<div class="rewards">
						{#each REWARDS as reward (reward.key)}
							<label class="field" title={reward.hint}>
								<span>{reward.label}</span>
								<input
									type="number"
									min="0"
									max="1000"
									step="1"
									value={editing.rewards[reward.key] ?? 0}
									oninput={(event) => {
										if (editing) editing.rewards[reward.key] = Number(event.currentTarget.value) || 0;
									}}
								/>
								{#if problem(`rewards.${reward.key}`)}<span class="form-error"
										>{problem(`rewards.${reward.key}`)}</span
									>{/if}
							</label>
						{/each}
					</div>
				</fieldset>
				{#if formError}<p class="form-error" role="alert">{formError}</p>{/if}
				<div class="dialog-actions">
					<DialogClose>Cancel</DialogClose>
					<Button type="submit" data-variant="solid">Save to draft</Button>
				</div>
			</form>
		{/if}
	</DialogContent>
</Dialog>

<style>
	tr.off td:first-child {
		color: var(--muted);
	}
	.switch {
		display: inline-flex;
		gap: 6px;
		align-items: center;
		cursor: pointer;
	}
	.game-form .field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 0.875rem;
	}
	.game-form .field > span:first-child {
		font-weight: 600;
	}
	.pair,
	.rewards {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 120px), 1fr));
		gap: 8px 12px;
	}
	fieldset {
		border: 1px solid var(--line);
		border-radius: var(--radius);
		padding: 8px 12px 12px;
		margin: 0;
	}
	legend {
		font-weight: 600;
		font-size: 0.875rem;
	}
	input {
		height: 32px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		min-width: 0;
	}
</style>
