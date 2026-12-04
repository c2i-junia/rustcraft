<script lang="ts">
	import { untrack } from 'svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { messageOf } from '#lib/api/index.ts';
	import { machineApi, type LogLevel, type Logs } from '#lib/api/machine.ts';
	import FilterSelect from './FilterSelect.svelte';

	interface Props {
		/** The containers to choose from; with one, there is no choice. */
		containers: string[];
		/** The container shown. */
		container?: string;
		/** Shorter, for a row of a table. */
		compact?: boolean;
	}

	let { containers, container = $bindable(containers[0] ?? ''), compact = false }: Props = $props();

	const levels: { value: LogLevel | 'all'; label: string }[] = [
		{ value: 'all', label: 'All lines' },
		{ value: 'error', label: 'Errors' },
		{ value: 'warn', label: 'Warnings and errors' },
		{ value: 'info', label: 'Info and graver' },
		{ value: 'debug', label: 'Debug and graver' }
	];
	const tails = [100, 200, 500, 1000, 2000].map((n) => ({ value: String(n), label: `Last ${n}` }));

	let level = $state<LogLevel | 'all'>('all');
	let tail = $state(untrack(() => compact) ? '100' : '200');
	let text = $state('');
	/** The text filter as applied: it is applied on Enter, not on each key. */
	let applied = $state('');
	let logs = $state<Logs | null>(null);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let box = $state<HTMLElement | null>(null);

	let latest = 0;
	async function load() {
		if (!container) return;
		const ticket = ++latest;
		loading = true;
		try {
			const next = await machineApi.logs(container, {
				tail: Number(tail),
				level: level === 'all' ? undefined : level,
				q: applied || undefined
			});
			if (ticket !== latest) return;
			logs = next;
			error = null;
			// the newest lines are at the bottom
			queueMicrotask(() => box?.scrollTo({ top: box.scrollHeight }));
		} catch (failure) {
			if (ticket !== latest) return;
			logs = null;
			error = messageOf(failure);
		} finally {
			if (ticket === latest) loading = false;
		}
	}

	$effect(() => {
		void [container, level, tail, applied];
		load();
	});

	/** The level a line says, for its colour. */
	function tone(line: string): string {
		if (/\b(ERROR|FATAL|PANIC|CRITICAL)\b/.test(line)) return 'danger';
		if (/\b(WARN|WARNING)\b/.test(line)) return 'warn';
		if (/\b(DEBUG|TRACE)\b/.test(line)) return 'faint';
		return '';
	}

	/** `2026-12-03T14:34:07.792729982Z` as `12-03 14:34:07`. */
	function time(at: string): string {
		return at.length >= 19 ? `${at.slice(5, 10)} ${at.slice(11, 19)}` : at;
	}
</script>

<div class="viewer" data-compact={compact}>
	<form
		class="filters"
		onsubmit={(event) => {
			event.preventDefault();
			applied = text.trim();
		}}
	>
		{#if containers.length > 1}
			<FilterSelect
				label="Container"
				items={containers.map((name) => ({ value: name, label: name }))}
				value={container}
				onchange={(next) => (container = next)}
			/>
		{/if}
		<FilterSelect
			label="Level"
			items={levels}
			value={level}
			onchange={(next) => (level = next as LogLevel | 'all')}
		/>
		<FilterSelect label="Lines" items={tails} value={tail} onchange={(next) => (tail = next)} />
		<Field class="grow">
			<FieldLabel>Text</FieldLabel>
			<Input
				type="search"
				placeholder="Filter, then Enter"
				maxlength={100}
				value={text}
				oninput={(event) => (text = (event.currentTarget as HTMLInputElement).value)}
			/>
		</Field>
		<div class="buttons">
			<Button type="submit" disabled={loading}>{loading ? 'Reading…' : 'Refresh'}</Button>
		</div>
	</form>

	{#if error}
		<p class="empty form-error" role="alert">{error}</p>
	{:else if logs && logs.lines.length === 0}
		<p class="empty">
			{logs.scanned === 0 ? 'The log is empty.' : `None of the last ${logs.scanned} lines matches.`}
		</p>
	{:else if logs}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex: a scrolled region takes the focus, for the keyboard -->
		<div class="log" bind:this={box} tabindex="0" role="log" aria-label="Log of {container}" aria-busy={loading}>
			{#each logs.lines as line, index (index)}
				<div class="line" data-tone={tone(line.text)} data-stream={line.stream}>
					<span class="at" title={line.at}>{time(line.at)}</span>
					<span class="text">{line.text}</span>
				</div>
			{/each}
		</div>
		<p class="foot faint">
			{logs.lines.length} line{logs.lines.length === 1 ? '' : 's'}{#if logs.scanned > logs.lines.length}
				of the last {logs.scanned}{/if} · {container}
		</p>
	{:else}
		<p class="empty muted" aria-live="polite">Reading the log…</p>
	{/if}
</div>

<style>
	.viewer {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.buttons {
		display: flex;
		align-items: flex-end;
	}
	.log {
		max-height: 480px;
		overflow: auto;
		padding: 8px 12px;
		border-top: 1px solid var(--line);
		background: var(--bg);
		font-family: var(--mono);
		font-size: 0.75rem;
		line-height: 1.45;
	}
	.viewer[data-compact='true'] .log {
		max-height: 280px;
	}
	.line {
		display: flex;
		gap: 10px;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.at {
		flex: none;
		color: var(--faint);
	}
	.text {
		min-width: 0;
	}
	.line[data-stream='err'] .text {
		color: var(--muted);
	}
	.line[data-tone='danger'] .text {
		color: var(--danger);
	}
	.line[data-tone='warn'] .text {
		color: var(--warn);
	}
	.line[data-tone='faint'] .text {
		color: var(--faint);
	}
	.foot {
		margin: 0;
		padding: 6px 12px;
		border-top: 1px solid var(--line);
		font-size: 0.75rem;
	}
	@media (max-width: 760px) {
		.at {
			display: none;
		}
	}
</style>
