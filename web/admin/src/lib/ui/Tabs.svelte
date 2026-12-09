<!-- Tabs: a tablist of buttons (arrows, Home and End move between them) and the panel of the
     chosen one, which `children` draws from the tab's id.

     <Tabs label="Official server" tabs={[{ id: 'live', label: 'Live' }, …]} bind:value={tab}>
       {#snippet children(id)}{#if id === 'live'}…{/if}{/snippet}
     </Tabs> -->
<script lang="ts" module>
	export interface TabItem {
		id: string;
		label: string;
		/** A number after the label, muted. */
		count?: number;
	}
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';

	let uid = $props.id();

	let {
		tabs,
		value = $bindable(),
		label,
		color = 'var(--mode-official)',
		onchange,
		children
	}: {
		tabs: TabItem[];
		/** The id of the chosen tab; the first when none. */
		value?: string;
		/** The accessible name of the tablist. */
		label: string;
		/** The line under the chosen tab: its page's mode color. */
		color?: string;
		onchange?: (id: string) => void;
		children?: Snippet<[string]>;
	} = $props();

	const active = $derived(tabs.some((tab) => tab.id === value) ? value! : (tabs[0]?.id ?? ''));
	const buttons: HTMLButtonElement[] = $state([]);

	function pick(id: string) {
		value = id;
		onchange?.(id);
	}

	function onkeydown(event: KeyboardEvent, index: number) {
		const last = tabs.length - 1;
		const next =
			event.key === 'ArrowRight'
				? index === last ? 0 : index + 1
				: event.key === 'ArrowLeft'
					? index === 0 ? last : index - 1
					: event.key === 'Home'
						? 0
						: event.key === 'End'
							? last
							: null;
		if (next === null) return;
		event.preventDefault();
		pick(tabs[next].id);
		buttons[next]?.focus();
	}
</script>

<div class="tablist" role="tablist" aria-label={label} style:--tab-line={color}>
	{#each tabs as tab, index (tab.id)}
		<button
			bind:this={buttons[index]}
			type="button"
			role="tab"
			id="{uid}-tab-{tab.id}"
			aria-selected={tab.id === active}
			aria-controls="{uid}-panel"
			tabindex={tab.id === active ? 0 : -1}
			onclick={() => pick(tab.id)}
			onkeydown={(event) => onkeydown(event, index)}
			>{tab.label}{#if tab.count !== undefined}<span class="count">{tab.count}</span>{/if}</button
		>
	{/each}
</div>
{#if children}
	<div role="tabpanel" id="{uid}-panel" aria-labelledby="{uid}-tab-{active}" class="tabpanel">
		{@render children(active)}
	</div>
{/if}

<style>
	.tablist {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		border-bottom: 1px solid var(--line);
	}
	button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-height: 40px;
		padding: 0 14px;
		border: 0;
		border-bottom: 2px solid transparent;
		margin-bottom: -1px;
		background: transparent;
		color: var(--muted);
		font: inherit;
		font-family: var(--display);
		font-weight: 500;
		cursor: pointer;
	}
	button:hover {
		color: var(--fg);
	}
	button[aria-selected='true'] {
		border-bottom-color: var(--tab-line);
		color: var(--fg-strong);
		font-weight: 600;
	}
	.count {
		color: var(--muted);
		font-weight: 500;
	}
	.tabpanel {
		display: flex;
		flex-direction: column;
		gap: 20px;
		outline: none;
	}
</style>
