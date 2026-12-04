<script lang="ts">
	import {
		AlertDialog,
		AlertDialogBackdrop,
		AlertDialogClose,
		AlertDialogContent,
		AlertDialogDescription,
		AlertDialogTitle
	} from '@ui-sdk/svelte/alert-dialog';
	import type { DialogContentState } from '@ui-sdk/svelte/dialog';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { messageOf } from '#lib/api/index.ts';
	import { ask, type Question } from '#lib/confirm.ts';

	/** What the admin typed, and for which question: another question starts empty. */
	let typed = $state.raw<{ question: Question | null; text: string }>({ question: null, text: '' });
	function typedFor(question: Question | null | undefined): string {
		return question && typed.question === question ? typed.text : '';
	}
</script>

<AlertDialog controller={ask.controller} pendingAnnouncement="Working">
	<AlertDialogBackdrop />
	<AlertDialogContent>
		{#snippet children(state: DialogContentState<Question>)}
			{@const confirmWord = state.payload?.confirmWord}
			{@const text = typedFor(state.payload)}
			<div class="stack-tight">
				<AlertDialogTitle>{state.payload?.title}</AlertDialogTitle>
				<AlertDialogDescription>{state.payload?.description}</AlertDialogDescription>
			</div>
			{#if confirmWord}
				<Field>
					<FieldLabel>Type <code>{confirmWord}</code> to confirm</FieldLabel>
					<Input
						value={text}
						autocomplete="off"
						autocapitalize="none"
						spellcheck={false}
						oninput={(event) =>
							(typed = {
								question: state.payload ?? null,
								text: (event.currentTarget as HTMLInputElement).value
							})}
					/>
				</Field>
			{/if}
			<AlertDialogClose
				data-variant={state.payload?.destructive ? 'destructive' : 'solid'}
				value="confirm"
				action={() => state.payload?.run(typedFor(state.payload).trim())}
			>
				{#snippet render({ props, state: close })}
					<div class="stack-tight">
						{#if close.error}
							<p class="form-error" role="alert">{messageOf(close.error)}</p>
						{/if}
						<div class="dialog-actions">
							<AlertDialogClose>Cancel</AlertDialogClose>
							<button
								{...props}
								disabled={(confirmWord !== undefined && text.trim() !== confirmWord) || undefined}
							>
								{close.pending ? 'Working…' : close.error ? 'Try again' : state.payload?.confirmLabel}
							</button>
						</div>
					</div>
				{/snippet}
			</AlertDialogClose>
		{/snippet}
	</AlertDialogContent>
</AlertDialog>
