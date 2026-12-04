<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import { toast } from '@ui-sdk/svelte/toast';
	import { ApiError, messageOf } from '#lib/api/index.ts';
	import { ask } from '#lib/confirm.ts';
	import ActionButton from '#lib/components/ActionButton.svelte';
	
	import Time from '#lib/components/Time.svelte';
	import { networkApi, type ConfigPage, type Hunk } from '#lib/api/official.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import Diff from './Diff.svelte';
	import { Panel, Pill } from '#lib/ui/index.ts';

	let { config, reload }: { config: ConfigPage; reload: () => unknown } = $props();

	const draft = $derived(config.draft);
	const current = $derived(config.current);

	// Publishing

	let note = $state('');

	async function publish() {
		if (!draft) return;
		const text = note.trim();
		const ok = await ask({
			title: `Publish version ${current.version + 1}?`,
			description: `It is used at once: by the queue, the rewards of the rounds reported, the seasons, and the servers of the network that start from now on.${draft.stale ? ` The draft was made from version ${draft.base_version}, and version ${current.version} was published since: check the changes.` : ''}`,
			confirmLabel: 'Publish',
			run: () => networkApi.publish(text)
		});
		if (ok) {
			note = '';
			toast.success(`Version ${current.version + 1} is in use.`);
			await reload();
		}
	}

	async function discard() {
		const ok = await ask({
			title: 'Throw the draft away?',
			description: 'Its changes are lost. The version in use stays as it is.',
			confirmLabel: 'Throw away',
			destructive: true,
			run: () => networkApi.discardDraft()
		});
		if (ok) {
			toast.success('The draft is thrown away.');
			await reload();
		}
	}

	useCommands('network:config', () =>
		draft
			? [
					{
						id: 'network:publish',
						label: 'Publish the draft of the network configuration',
						group: 'Official server',
						hint: `version ${current.version + 1}`,
						keywords: ['config', 'publish', 'draft'],
						run: publish
					}
				]
			: []
	);

	// History

	let shown = $state<number | null>(null);
	let shownDiff = $state<Hunk[]>([]);

	async function show(version: number) {
		if (shown === version) {
			shown = null;
			return;
		}
		try {
			shownDiff = (await networkApi.version(version)).diff;
			shown = version;
		} catch (failure) {
			toast.error('Not loaded', { description: messageOf(failure) });
		}
	}

	async function restore(version: number) {
		const ok = await ask({
			title: `Go back to version ${version}?`,
			description: `A copy of it is published as version ${current.version + 1}, and used at once.${draft ? ' The draft stays; it is then based on an older version.' : ''}`,
			confirmLabel: 'Publish the copy',
			run: () => networkApi.restore(version)
		});
		if (ok) {
			toast.success(`Back to version ${version}.`);
			await reload();
		}
	}

	// The TOML, for what the forms do not edit

	let advanced = $state(false);
	let toml = $state('');
	let tomlErrors = $state<string[]>([]);

	function openAdvanced() {
		toml = draft?.toml ?? current.toml;
		tomlErrors = [];
		advanced = true;
	}

	async function saveToml() {
		tomlErrors = [];
		try {
			await networkApi.saveDraftToml(toml);
			advanced = false;
			toast.success('The draft is saved.');
			await reload();
		} catch (failure) {
			tomlErrors =
				failure instanceof ApiError && failure.problems.length
					? failure.problems.map((p) => (p.field ? `${p.field}: ${p.message}` : p.message))
					: [messageOf(failure)];
		}
	}
</script>

<Panel title="Published: version {current.version}">
	{#snippet aside()}
		{#if draft}<Pill tone="info">draft</Pill>{/if}
	{/snippet}
	{#snippet footer()}
		Games, seasons and whims live here. A draft shows its diff before it is published; the lobby's
		sleep is set on its own, below.
	{/snippet}
	<p class="muted">
		Published <Time at={current.created_at} /> by {current.author}{#if current.note}: “{current.note}”{/if}
	</p>

	{#if draft}
		<div class="draft stack-tight">
			<h3>Draft</h3>
			<p class="faint">
				By {draft.author}, <Time at={draft.updated_at} />, from version {draft.base_version}.
				{#if draft.stale}<Pill tone="warn">version {current.version} was published since</Pill>{/if}
			</p>
			<Diff hunks={draft.diff} />
			<div class="row">
				<label class="visually-hidden" for="publish-note">Note</label>
				<input
					id="publish-note"
					class="note"
					placeholder="What changes, in a few words"
					maxlength="200"
					bind:value={note}
				/>
				<Button data-variant="solid" onclick={publish} disabled={draft.diff.length === 0}>Publish</Button>
				<Button data-variant="destructive" onclick={discard}>Throw away</Button>
			</div>
		</div>
	{:else}
		<p class="faint">No draft. Edit a game, plan a season or open the TOML to start one.</p>
	{/if}

	<div class="row">
		{#if advanced}
			<Button onclick={() => (advanced = false)}>Close the TOML</Button>
		{:else}
			<Button onclick={openAdvanced}>Edit the TOML</Button>
		{/if}
	</div>
	{#if advanced}
		<div class="stack-tight">
			<label class="visually-hidden" for="config-toml">The draft in TOML</label>
			<textarea id="config-toml" bind:value={toml} rows="18" spellcheck="false"></textarea>
			{#each tomlErrors as error, index (index)}<p class="form-error" role="alert">{error}</p>{/each}
			<div class="row"><Button data-variant="solid" onclick={saveToml}>Save to draft</Button></div>
		</div>
	{/if}

	<details>
		<summary>History ({config.history.length} versions)</summary>
		<ul class="history">
			{#each config.history as version (version.version)}
				<li>
					<div class="row">
						<b>v{version.version}</b>
						<span class="faint"><Time at={version.created_at} /> · {version.author}</span>
						<span class="grow">{version.note}</span>
						<ActionButton onclick={() => show(version.version)}>
							{shown === version.version ? 'Hide' : 'Changes'}
						</ActionButton>
						{#if version.version !== current.version}
							<ActionButton onclick={() => restore(version.version)}>Go back to it</ActionButton>
						{/if}
					</div>
					{#if shown === version.version}<Diff hunks={shownDiff} />{/if}
				</li>
			{/each}
		</ul>
	</details>
</Panel>

<style>
	h3 {
		margin: 0;
	}
	h3 {
		font-size: 0.9375rem;
	}
	p {
		margin: 0;
	}
	.draft {
		border-left: 3px solid var(--accent);
		padding-left: 12px;
	}
	.note {
		flex: 1 1 16rem;
		height: 32px;
		padding: 0 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		min-width: 0;
	}
	textarea {
		width: 100%;
		font-family: var(--mono);
		font-size: 0.8125rem;
		padding: 8px;
		border: 2px solid var(--line-strong);
		border-radius: 0;
		background: var(--inset);
		color: var(--fg);
		box-sizing: border-box;
	}
	.history {
		list-style: none;
		margin: 8px 0 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.grow {
		flex: 1;
		min-width: 8rem;
	}
	summary {
		cursor: pointer;
		color: var(--muted);
	}
</style>
