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
		kind: 'warn' | 'mute' | 'suspend';
		account: AccountRef;
		/** Its open reports, which the sanction may dismiss. */
		openReports?: number;
		/** The reason to start from, such as the report's. */
		reason?: string;
		/** A mute's length to start from, in hours: `1`, `24`, `168` or `permanent`. */
		hours?: string;
		/** The open reports are always dismissed with it: no box to tick. */
		alwaysResolve?: boolean;
		ondone?: () => unknown;
	}

	let {
		open = $bindable(),
		kind,
		account,
		openReports = 0,
		reason: given = '',
		hours = '24',
		alwaysResolve = false,
		ondone
	}: Props = $props();

	const label = { warn: 'Warn', mute: 'Mute', suspend: 'Suspend' } as const;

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
		duration = hours;
		resolve = true;
		error = null;
	});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		busy = true;
		const dismiss = (alwaysResolve || resolve) && openReports > 0;
		try {
			if (kind === 'suspend') {
				await api.suspend(account.id, reason.trim(), dismiss);
				toast.success(`${account.username} is suspended.`, {
					description: 'Their sessions end and they cannot log in until unsuspended.'
				});
			} else if (kind === 'warn') {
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
			<DialogTitle>{label[kind]} {account.username}</DialogTitle>
			<DialogDescription>
				{#if kind === 'suspend'}
					Their account closes everywhere: the game, realms and invites. Their sessions end at once.
					It can be unsuspended.
				{:else if kind === 'warn'}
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
					required={kind !== 'mute'}
					maxlength={200}
					autocomplete="off"
					onValueChange={() => (error = null)}
				/>
				<FieldDescription
					>{kind !== 'mute' ? 'Up to' : 'Optional, up to'} 200 characters. {200 - reason.length} left.</FieldDescription
				>
				<FieldError match="valueMissing">Give a reason.</FieldError>
				{#if error}<FieldError match>{error}</FieldError>{/if}
			</Field>
			{#if openReports > 0 && alwaysResolve}
				<p class="toggle">Their {plural(openReports, 'open report')} close with it.</p>
			{:else if openReports > 0}
				<label class="toggle">
					<input type="checkbox" bind:checked={resolve} />
					Dismiss their {plural(openReports, 'open report')}
				</label>
			{/if}
			<div class="dialog-actions">
				<DialogClose>Cancel</DialogClose>
				<Button type="submit" data-variant="destructive" disabled={busy}
					>{label[kind]}</Button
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
