<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import { api, messageOf, type ChatLine } from '#lib/api/index.ts';
	import { clockSeconds } from '#lib/format.ts';

	/** The chat a server joined to a report, hidden until asked for: the lines of the reported
	 * player stand out. */
	let {
		reportId,
		reported,
		open = false
	}: { reportId: number; reported: string; /** Shown at once, without its button. */ open?: boolean } =
		$props();

	let shown = $state(false);

	$effect(() => {
		if (open && !shown) toggle();
	});
	let lines = $state<ChatLine[] | null>(null);
	let error = $state<string | null>(null);


	async function toggle() {
		shown = !shown;
		if (!shown || lines !== null) return;
		try {
			lines = (await api.reportChat(reportId)).chat;
			error = null;
		} catch (failure) {
			error = messageOf(failure);
		}
	}

	/** The author without the crown a Game Night's winner wears before its name. */
	function isReported(author: string): boolean {
		const name = author.split(' ').at(-1) ?? author;
		return name.toLowerCase() === reported.toLowerCase();
	}
</script>

<div class="chat">
	{#if !open}
		<Button onclick={toggle} aria-expanded={shown}>{shown ? 'Hide the chat' : 'Show the chat'}</Button>
	{/if}
	{#if shown}
		{#if error}
			<p class="form-error" role="alert">{error}</p>
		{:else if lines === null}
			<p class="muted" aria-live="polite">Loading…</p>
		{:else if lines.length === 0}
			<p class="muted">The server sent no chat with this report.</p>
		{:else}
			<ol class="lines" aria-label="The last lines of the chat before the report">
				{#each lines as line, index (index)}
					<li data-reported={isReported(line.author) ? '' : undefined}>
						<time class="at" datetime={new Date(line.at_ms).toISOString()}
							>{clockSeconds(line.at_ms)}</time
						>
						<span class="author">{line.author}</span>
						<span class="text">{line.text}</span>
					</li>
				{/each}
			</ol>
		{/if}
	{/if}
</div>

<style>
	.chat {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 8px;
	}
	.lines {
		width: 100%;
		margin: 0;
		padding: 8px 10px;
		list-style: none;
		border: 1px solid var(--line);
		border-radius: var(--radius);
		background: var(--surface-2);
		font-size: 0.8125rem;
	}
	.lines li {
		display: grid;
		grid-template-columns: auto auto 1fr;
		gap: 8px;
		padding: 2px 4px;
		border-radius: 0;
	}
	.lines li[data-reported] {
		background: color-mix(in oklab, var(--warn) 16%, transparent);
	}
	.at {
		color: var(--muted);
		font-family: var(--mono);
		font-size: 0.75rem;
	}
	.author {
		font-weight: 600;
		white-space: nowrap;
	}
	.text {
		min-width: 0;
		overflow-wrap: anywhere;
	}
</style>
