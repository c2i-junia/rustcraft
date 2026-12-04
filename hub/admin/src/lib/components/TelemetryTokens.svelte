<script lang="ts">
	import { Button } from '@ui-sdk/svelte/button';
	import { Field, FieldError, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/client.ts';
	import { ask } from '#lib/confirm.ts';
	import Time from '#lib/components/Time.svelte';
	import { telemetryApi, type TelemetryToken } from '#lib/telemetry.ts';

	/** The read-only tokens of the telemetry, for an agent: `just telemetry-digest`. */
	let tokens = $state<TelemetryToken[] | null>(null);
	let error = $state<string | null>(null);
	let name = $state('');
	let nameError = $state<string | null>(null);
	let busy = $state(false);
	/** The token just made, shown this once. */
	let made = $state<{ name: string; token: string } | null>(null);

	async function load() {
		try {
			tokens = (await telemetryApi.tokens()).tokens;
			error = null;
		} catch (failure) {
			error = messageOf(failure);
		}
	}

	$effect(() => {
		load();
	});

	async function create(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		nameError = null;
		try {
			const token = await telemetryApi.createToken(name.trim());
			made = { name: token.name, token: token.token };
			name = '';
			await load();
		} catch (failure) {
			nameError = messageOf(failure);
		} finally {
			busy = false;
		}
	}

	async function revoke(token: TelemetryToken) {
		const ok = await ask({
			title: `Revoke “${token.name}”?`,
			description: 'Whatever reads the telemetry with it is refused from now on.',
			confirmLabel: 'Revoke',
			destructive: true,
			run: () => telemetryApi.revokeToken(token.id)
		});
		if (ok) {
			toast.success('Token revoked.');
			await load();
		}
	}

	async function copy() {
		if (!made) return;
		try {
			await navigator.clipboard.writeText(made.token);
			toast.success('Copied.');
		} catch {
			toast.error('Copy failed', { description: 'Select the token and copy it by hand.' });
		}
	}
</script>

<section class="card flush">
	<header>
		<h2>Tokens for an agent</h2>
		<span class="muted">read the telemetry only: <code>just telemetry-digest</code></span>
	</header>
	<form class="make" onsubmit={create}>
		<Field class="name-field" invalid={nameError ? true : undefined}>
			<FieldLabel>Name</FieldLabel>
			<Input bind:value={name} placeholder="nightly agent" maxlength={64} required />
			<FieldError match>{nameError}</FieldError>
		</Field>
		<Button type="submit" disabled={busy || !name.trim()}>Make a token</Button>
	</form>
	{#if made}
		<div class="made" role="status">
			<p>
				The token of “{made.name}”, as <code>RUSTCRAFT_TELEMETRY_TOKEN</code>.
				<strong>It will not be shown again.</strong>
			</p>
			<code class="token">{made.token}</code>
			<div class="actions">
				<Button onclick={copy}>Copy</Button>
				<Button onclick={() => (made = null)}>Done</Button>
			</div>
		</div>
	{/if}
	{#if error}
		<p class="empty form-error" role="alert">{error}</p>
	{:else if tokens && tokens.length > 0}
		<div class="table-wrap">
			<table aria-label="Tokens">
				<thead>
					<tr>
						<th scope="col">Name</th>
						<th scope="col" class="hide-sm">Made</th>
						<th scope="col">Last used</th>
						<th scope="col"><span class="visually-hidden">Revoke</span></th>
					</tr>
				</thead>
				<tbody>
					{#each tokens as token (token.id)}
						<tr>
							<td>{token.name}</td>
							<td class="hide-sm nowrap"
								><Time at={token.created_at} />{#if token.created_by}<span class="faint"
										>{` by ${token.created_by}`}</span
									>{/if}</td
							>
							<td class="nowrap"
								>{#if token.last_used}<Time at={token.last_used} />{:else}<span class="faint"
										>never</span
									>{/if}</td
							>
							<td class="num"><Button data-variant="destructive" onclick={() => revoke(token)}>Revoke</Button></td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{:else if tokens}
		<p class="empty">No token yet.</p>
	{/if}
</section>

<style>
	.make {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 12px;
		padding: 16px;
		border-bottom: 1px solid var(--line);
	}
	.make :global(.name-field) {
		flex: 1 1 220px;
		max-width: 360px;
	}
	.made {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 16px;
		border-bottom: 1px solid var(--line);
		background: var(--surface-2);
	}
	.made p {
		margin: 0;
	}
	.token {
		font-family: var(--mono);
		font-size: 0.8125rem;
		overflow-wrap: anywhere;
		user-select: all;
	}
	.actions {
		display: flex;
		gap: 8px;
	}
</style>
