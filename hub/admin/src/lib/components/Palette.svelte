<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		Command,
		CommandEmpty,
		CommandGroup,
		CommandGroupLabel,
		CommandInput,
		CommandItem,
		CommandList
	} from '@ui-sdk/svelte/command';
	import {
		Dialog,
		DialogBackdrop,
		DialogContent,
		DialogShortcut,
		DialogTitle,
		DialogTrigger
	} from '@ui-sdk/svelte/dialog';
	import { api, type AccountItem } from '#lib/api/index.ts';
	import { palette, type PaletteCommand } from '#lib/palette.svelte.ts';

	/** How long typing pauses before the accounts are searched. */
	const SEARCH_DELAY_MS = 200;
	const ACCOUNTS = 8;

	let query = $state('');
	let accounts = $state<AccountItem[]>([]);
	let searching = $state(false);

	// The commands as the palette opens, grouped in the order they come.
	const groups = $derived.by(() => {
		if (!palette.open) return [];
		const byGroup = new Map<string, PaletteCommand[]>();
		for (const command of palette.commands()) {
			const list = byGroup.get(command.group) ?? [];
			list.push(command);
			byGroup.set(command.group, list);
		}
		return [...byGroup];
	});

	/** What is typed without a leading verb of the players' commands: `mute sam` searches `sam`. */
	function nameOf(typed: string): string {
		return typed.trim().replace(/^(mute|warn|open|file)\s+/i, '').trim();
	}

	// The accounts whose name holds what is typed, once typing pauses; a later search wins.
	let ticket = 0;
	$effect(() => {
		const text = nameOf(query);
		const mine = ++ticket;
		if (!palette.open || text.length < 2) {
			accounts = [];
			searching = false;
			return;
		}
		searching = true;
		const timer = setTimeout(async () => {
			try {
				const page = await api.accounts({ q: text, limit: ACCOUNTS });
				if (mine === ticket) accounts = page.accounts;
			} catch {
				if (mine === ticket) accounts = [];
			} finally {
				if (mine === ticket) searching = false;
			}
		}, SEARCH_DELAY_MS);
		return () => clearTimeout(timer);
	});

	function byId(id: string): PaletteCommand | undefined {
		for (const [, commands] of groups) {
			const found = commands.find((command) => command.id === id);
			if (found) return found;
		}
	}

	function onAction(value: string) {
		if (value.startsWith('account:')) {
			palette.open = false;
			goto(resolve('/players/[id]', { id: value.slice('account:'.length) }));
			return;
		}
		// the file opens with its mute dialog, which asks the length and the reason
		if (value.startsWith('mute:')) {
			palette.open = false;
			goto(`${resolve('/players/[id]', { id: value.slice('mute:'.length) })}?act=mute`);
			return;
		}
		const command = byId(value);
		if (command) palette.run(command);
	}
</script>

<Dialog
	bind:open={palette.open}
	onOpenChangeComplete={(open) => {
		if (!open) query = '';
	}}
>
	<DialogTrigger class="palette-trigger" shortcut="mod+k">
		<svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"
			><circle cx="11" cy="11" r="7"></circle><path d="M20 20l-3.5-3.5"></path></svg
		>
		<span class="trigger-label">Search or jump to…</span>
		<kbd><DialogShortcut /></kbd>
	</DialogTrigger>
	<DialogBackdrop />
	<DialogContent class="palette">
		<DialogTitle class="visually-hidden">Command palette</DialogTitle>
		<Command {onAction} onQueryChange={(next: string) => (query = next)} loop>
			<CommandInput
				aria-label="Search commands and accounts"
				placeholder="Type a command or a player's name…"
			/>
			<CommandEmpty>
				{searching ? 'Searching the accounts…' : 'Nothing matches.'}
			</CommandEmpty>
			<CommandList>
				{#each groups as [group, commands] (group)}
					<CommandGroup>
						<CommandGroupLabel>{group}</CommandGroupLabel>
						{#each commands as command (command.id)}
							<CommandItem value={command.id} label={command.label} keywords={command.keywords}>
								<span class="label">{command.label}</span>
								{#if command.hint}<span class="hint">{command.hint}</span>{/if}
							</CommandItem>
						{/each}
					</CommandGroup>
				{/each}
				{#if accounts.length > 0}
					<CommandGroup>
						<CommandGroupLabel>Players</CommandGroupLabel>
						{#each accounts as account (account.id)}
							<CommandItem
								value="account:{account.id}"
								label="Open {account.username}'s file"
								keywords={[query.trim(), account.username]}
							>
								<span class="label">Open {account.username}'s file</span>
								<span class="hint">{account.status}{account.roles.length ? ` · ${account.roles.join(', ')}` : ''}</span>
							</CommandItem>
							{#if account.status !== 'deleted'}
								<CommandItem
									value="mute:{account.id}"
									label="Mute {account.username}"
									keywords={[query.trim(), account.username]}
								>
									<span class="label">Mute {account.username}…</span>
								</CommandItem>
							{/if}
						{/each}
					</CommandGroup>
				{/if}
			</CommandList>
		</Command>
	</DialogContent>
</Dialog>

<style>
	/* The search field of the mockup's header: square, 2px border, the shortcut on the right. */
	:global([data-slot='dialog-trigger'].palette-trigger) {
		display: flex;
		align-items: center;
		justify-content: flex-start;
		gap: 10px;
		width: 100%;
		height: auto;
		min-height: 36px;
		padding: 0 10px;
		border: 2px solid var(--line);
		border-radius: 0;
		background: var(--surface);
		color: var(--muted);
		font: inherit;
		font-family: var(--display);
		font-size: 0.8125rem;
		font-weight: 400;
		cursor: pointer;
	}
	:global([data-slot='dialog-trigger'].palette-trigger:hover) {
		border-color: var(--line-strong);
		background: var(--surface);
		color: var(--fg);
	}
	.trigger-label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
	}
	kbd {
		flex: none;
		padding: 1px 6px;
		border: 2px solid var(--line);
		color: var(--fg-2);
		font-family: var(--mono);
		font-size: 0.6875rem;
	}
	:global(.palette) {
		width: min(560px, calc(100vw - 32px));
		padding: 8px;
		border: 2px solid var(--line);
		background: var(--surface);
		align-self: start;
		margin-top: 12vh;
	}
	:global(.palette [data-slot='command']) {
		width: 100%;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.hint {
		color: var(--muted);
		font-size: 0.75rem;
		white-space: nowrap;
	}
</style>
