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
	import { api, type AccountItem } from '#lib/api.ts';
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
			goto(resolve('/accounts/[id]', { id: value.slice('account:'.length) }));
			return;
		}
		// the file opens with its mute dialog, which asks the length and the reason
		if (value.startsWith('mute:')) {
			palette.open = false;
			goto(`${resolve('/accounts/[id]', { id: value.slice('mute:'.length) })}?act=mute`);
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
		<span>Search or jump to…</span>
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
	:global(.palette-trigger) {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		width: 100%;
		padding: 6px 8px 6px 10px;
		border: 1px solid var(--line);
		border-radius: var(--radius);
		background: var(--surface-2);
		color: var(--muted);
		font: inherit;
		cursor: pointer;
	}
	:global(.palette-trigger:hover) {
		border-color: var(--line-strong);
		color: var(--fg);
	}
	kbd {
		padding: 0 5px;
		border: 1px solid var(--line-strong);
		border-radius: 4px;
		font-family: var(--mono);
		font-size: 0.6875rem;
	}
	:global(.palette) {
		width: min(560px, calc(100vw - 32px));
		padding: 8px;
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
