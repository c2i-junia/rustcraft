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
	import { Field, FieldDescription, FieldError, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf, type AccountRef, type MuteHours } from '#lib/api/index.ts';
	import { plural } from '#lib/format.ts';
	import FilterSelect from './FilterSelect.svelte';

	/** A warning or a mute of `account`, with its reason (and, for a mute, how long). When the
	 * player has open reports, they can be dismissed with it. */
	interface Props {
		open: boolean;
		kind: 'warn' | 'mute';
		account: AccountRef;
		/** Its open reports, which the sanction may dismiss. */
		openReports?: number;
		/** The reason to start from, such as the report's. */
		reason?: string;
		ondone?: () => unknown;
	}

	let {
		open = $bindable(),
		kind,
		account,
		openReports = 0,
		reason: given = '',
		ondone
	}: Props = $props();

	const durations = [
		{ value: '1', label: '1 hour' },
		{ value: '24', label: '24 hours' },
		{ value: '168', label: '7 days' },
		{ value: 'permanent', label: 'Until unmuted' }
	];

	let reason = $state('');
	let duration = $state('24');
	let resolve = $state(true);
	let error = $state<string | null>(null);
	let busy = $state(false);

	// Each opening starts afresh.
	$effect(() => {
		if (!open) return;
		reason = given;
		duration = '24';
		resolve = true;
		error = null;
	});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		busy = true;
		const dismiss = resolve && openReports > 0;
		try {
			if (kind === 'warn') {
				await api.warn(account.id, reason.trim(), dismiss);
				toast.success(`${account.username} is warned.`, {
					description: 'The warning is in their file.'
				});
			} else {
				const hours = (duration === 'permanent' ? null : Number(duration)) as MuteHours;
				await api.mute(account.id, reason.trim(), hours, dismiss);
				toast.success(`${account.username} is muted.`, {
					description: 'The servers of the network refuse their chat within a minute.'
				});
			}
			open = false;
			await ondone?.();
		} catch (failure) {
			error = messageOf(failure);
		} finally {
			busy = false;
		}
	}
</script>

<Dialog bind:open>
	<DialogBackdrop />
	<DialogContent>
		<div class="stack-tight">
			<DialogTitle>{kind === 'warn' ? 'Warn' : 'Mute'} {account.username}</DialogTitle>
			<DialogDescription>
				{#if kind === 'warn'}
					The warning is kept in their file. The game will show it to them the next time they
					play on the official server.
				{:else}
					The servers of the official network refuse their chat within a minute, until the mute ends
					or someone unmutes them.
				{/if}
			</DialogDescription>
		</div>
		<form class="stack" onsubmit={submit}>
			{#if kind === 'mute'}
				<FilterSelect label="For" items={durations} value={duration} onchange={(next) => (duration = next)} />
			{/if}
			<Field invalid={error ? true : undefined}>
				<FieldLabel>Reason</FieldLabel>
				<Input
					bind:value={reason}
					required={kind === 'warn'}
					maxlength={200}
					autocomplete="off"
					onValueChange={() => (error = null)}
				/>
				<FieldDescription
					>{kind === 'warn' ? 'Up to' : 'Optional, up to'} 200 characters. {200 - reason.length} left.</FieldDescription
				>
				<FieldError match="valueMissing">Give a reason.</FieldError>
				{#if error}<FieldError match>{error}</FieldError>{/if}
			</Field>
			{#if openReports > 0}
				<label class="toggle">
					<input type="checkbox" bind:checked={resolve} />
					Dismiss their {plural(openReports, 'open report')}
				</label>
			{/if}
			<div class="dialog-actions">
				<DialogClose>Cancel</DialogClose>
				<Button type="submit" data-variant="destructive" disabled={busy}
					>{kind === 'warn' ? 'Warn' : 'Mute'}</Button
				>
			</div>
		</form>
	</DialogContent>
</Dialog>

<style>
	.toggle {
		display: inline-flex;
		gap: 0.4em;
		align-items: center;
		font-size: 0.875rem;
		color: var(--muted);
	}
</style>
