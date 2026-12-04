<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { ApiError, messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import type { Tone } from '#lib/ui/index.ts';
	import {
		draftBase,
		networkApi,
		shortDay,
		type ConfigPage,
		type NetworkOverview,
		type SeasonPhase
	} from '#lib/api/official.ts';
	import { Panel, Pill } from '#lib/ui/index.ts';

	let {
		overview,
		config,
		reload
	}: { overview: NetworkOverview; config: ConfigPage; reload: () => unknown } = $props();

	const season = $derived(overview.season);
	const whim = $derived(overview.whim);

	const phaseLabel: Record<SeasonPhase, string> = {
		upcoming: 'to come',
		running: 'running',
		over: 'over'
	};
	const phaseTone: Record<SeasonPhase, Tone> = { upcoming: 'info', running: 'ok', over: 'off' };

	const headline = $derived.by(() => {
		if (season.number === null || season.phase === null) return 'No season planned.';
		switch (season.phase) {
			case 'running':
				return `Season ${season.number} · week ${season.week} of ${season.weeks} · ${season.days} days left`;
			case 'upcoming':
				return `Season ${season.number} begins in ${season.days} days`;
			case 'over':
				return `Season ${season.number} is over; none is planned after it.`;
		}
	});

	// The whim of the week

	/** `turn` for the whim of the week's turn, `none`, or a whim's id. */
	let wanted = $state('turn');
	$effect(() => {
		wanted = !whim.forced ? 'turn' : (whim.current?.id ?? 'none');
	});

	function whimLabel(choice: string): string {
		if (choice === 'turn') return `Its turn's: ${whim.turn.name}`;
		if (choice === 'none') return 'No whim';
		return whim.options.find((option) => option.id === choice)?.name ?? choice;
	}

	async function forceWhim() {
		const choice = wanted;
		const ok = await ask({
			title: choice === 'turn' ? 'Give the week its whim back?' : `Force “${whimLabel(choice)}” this week?`,
			description:
				'This publishes a new version of the configuration at once. Servers of the network that start from now on read it; those running keep the whim they started with.',
			confirmLabel: 'Publish',
			run: () => networkApi.setWhim(choice === 'turn' ? null : choice)
		});
		if (ok) {
			toast.success('The whim of the week is set.');
			await reload();
		}
	}

	// Planning a season, in the draft

	let planNumber = $state(1);
	let planStart = $state('');
	let planError = $state<string | null>(null);
	$effect(() => {
		const last = config.draft?.config.seasons.at(-1) ?? config.current.config.seasons.at(-1);
		planNumber = (last?.number ?? 0) + 1;
		planStart = season.next_start;
	});

	async function plan(event: SubmitEvent) {
		event.preventDefault();
		planError = null;
		const next = draftBase(config);
		next.seasons.push({ number: planNumber, start: planStart });
		try {
			await networkApi.saveDraft(next);
			toast.success(`Season ${planNumber} is in the draft.`, {
				description: 'Publish the draft to plan it.'
			});
			await reload();
		} catch (failure) {
			planError =
				failure instanceof ApiError && failure.problems.length
					? failure.problems.map((problem) => problem.message).join(' · ')
					: messageOf(failure);
		}
	}
</script>

<div class="season-grid">
<Panel title="Season">
	{#snippet aside()}
		{#if season.phase}<Pill tone={phaseTone[season.phase]}>{phaseLabel[season.phase]}</Pill>{/if}
	{/snippet}
	<p class="muted headline">{headline}</p>

	{#if season.schedule.length}
		<ol class="weeks" aria-label="The weeks of the season">
			{#each season.schedule as week (week.week)}
				<li class:current={week.current}>
					<span class="faint">Week {week.week} · {shortDay(week.monday)}</span>
					<span>{week.featured?.name ?? '—'}</span>
				</li>
			{/each}
		</ol>
	{/if}

	<div class="seasons">
		<h3>Seasons</h3>
		{#if season.seasons.length === 0}
			<p class="faint">None in the configuration.</p>
		{:else}
			<ul>
				{#each season.seasons as planned (planned.number)}
					<li>
						Season {planned.number}: {shortDay(planned.start)} → {shortDay(planned.end)}
						<Pill tone={phaseTone[planned.phase]}>{phaseLabel[planned.phase]}</Pill>
					</li>
				{/each}
			</ul>
		{/if}
		<form class="row plan" onsubmit={plan}>
			<label>
				<span>Season</span>
				<input type="number" min="1" step="1" required bind:value={planNumber} />
			</label>
			<label>
				<span>First Monday</span>
				<input type="date" required bind:value={planStart} />
			</label>
			<Button type="submit">Plan in the draft</Button>
		</form>
		{#if planError}<p class="form-error" role="alert">{planError}</p>{/if}
		<p class="faint">A season lasts six weeks and begins on a Monday (UTC), once the one before is over.</p>
	</div>
</Panel>
<Panel title="Whim of the week">
	<div class="whim">
		<p class="faint">The week from {shortDay(whim.week)}. A whim applies to the worlds that start after the change.</p>
		<p>
			{#if whim.current}
				<b>{whim.current.name}</b> · {whim.current.text}
				<span class="faint">({whim.current.games.length} games)</span>
			{:else}
				<b>No whim</b> this week.
			{/if}
			{#if whim.forced}<Pill tone="warn">forced</Pill>{/if}
		</p>
		<div class="row">
			<label class="visually-hidden" for="whim-choice">Whim of this week</label>
			<select id="whim-choice" bind:value={wanted}>
				<option value="turn">{whimLabel('turn')}</option>
				{#each whim.options as option (option.id)}
					<option value={option.id}>{option.name} · {option.text}</option>
				{/each}
				<option value="none">No whim</option>
			</select>
			<Button onclick={forceWhim} disabled={wanted === (!whim.forced ? 'turn' : (whim.current?.id ?? 'none'))}
				>Set for this week</Button
			>
		</div>
	</div>

</Panel>
</div>

<style>
	.season-grid {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.season-grid > :global(*) {
		flex: 1 1 360px;
		min-width: 0;
	}
	h3 {
		margin: 0;
	}
	h3 {
		font-size: 0.9375rem;
		margin-bottom: 4px;
	}
	.headline,
	.whim p {
		margin: 0;
	}
	.weeks {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 120px), 1fr));
		gap: 6px;
	}
	.weeks li {
		display: flex;
		flex-direction: column;
		padding: 6px 8px;
		border: 1px solid var(--line);
		border-radius: 0;
		font-size: 0.875rem;
	}
	.weeks li.current {
		border-color: var(--mode-official);
		background: var(--mode-official-bg);
	}
	.whim,
	.seasons {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.seasons ul {
		margin: 0;
		padding-left: 1.2em;
	}
	.plan label {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	.plan label span {
		color: var(--muted);
	}
	select,
	input {
		height: 32px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		max-width: 100%;
	}
	input[type='number'] {
		width: 5em;
	}
</style>
