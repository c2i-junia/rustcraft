<!-- The read-only tokens of the performance telemetry, for an agent (`just telemetry-digest`):
     accesses to the hub, so they live on Staff and rights beside the admin sessions. A token is
     shown once, as it is made; making and revoking one ask first, and both are audited by the
     hub (`telemetry_token_created`, `telemetry_token_revoked`). Admins only. -->
<script lang="ts">
	import { toast } from '@ui-sdk/svelte/toast';
	import { messageOf } from '#lib/api/client.ts';
	import { ask } from '#lib/confirm.ts';
	import { day, plural, when } from '#lib/format.ts';
	import { telemetryApi, type TelemetryToken } from '#lib/telemetry.ts';
	import { Button, Panel } from '#lib/ui/index.ts';

	let tokens = $state<TelemetryToken[] | null>(null);
	let error = $state<string | null>(null);
	let name = $state('');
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
		const wanted = name.trim();
		if (!wanted) return;
		const ok = await ask({
			title: `Make the token “${wanted}”?`,
			description:
				'It reads all the performance telemetry of the hub, and nothing else. It is shown once: keep it where the agent reads it.',
			confirmLabel: 'Make the token',
			run: async () => {
				const token = await telemetryApi.createToken(wanted);
				made = { name: token.name, token: token.token };
			}
		});
		if (ok) {
			name = '';
			await load();
		}
	}

	async function revoke(token: TelemetryToken) {
		const ok = await ask({
			title: `Revoke “${token.name}”?`,
			description: 'Whatever reads the telemetry with it is refused from now on. This cannot be undone.',
			confirmLabel: 'Revoke',
			destructive: true,
			run: () => telemetryApi.revokeToken(token.id)
		});
		if (ok) {
			toast.success(`“${token.name}” is revoked.`);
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

<Panel title="Tokens for an agent" count={tokens?.length}>
	{#snippet footer()}
		A token reads the performance telemetry only (<code>just telemetry-digest</code>), never the rest
		of the hub. Making and revoking one go to the log.
	{/snippet}
	{#if made}
		<div class="made" role="status">
			<p>
				The token of “{made.name}”, for <code>RUSTCRAFT_TELEMETRY_TOKEN</code>.
				<strong>It will not be shown again.</strong>
			</p>
			<code class="token">{made.token}</code>
			<div class="row-actions">
				<Button size="sm" variant="primary" onclick={copy}>Copy</Button>
				<Button size="sm" onclick={() => (made = null)}>Done</Button>
			</div>
		</div>
	{/if}
	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{:else if tokens && tokens.length > 0}
		<ul class="tokens">
			{#each tokens as token (token.id)}
				<li>
					<span class="who">
						<span class="name">{token.name}</span>
						<span class="faint">telemetry, read only</span>
					</span>
					<span class="muted what"
						>{token.last_used ? `used ${when(token.last_used)}` : 'never used'} · made {day(
							token.created_at
						)}{token.created_by ? ` by ${token.created_by}` : ''}</span
					>
					<Button size="sm" variant="danger" aria-label="Revoke the token {token.name}" onclick={() => revoke(token)}
						>Revoke</Button
					>
				</li>
			{/each}
		</ul>
	{:else if tokens}
		<p class="muted">No token yet.</p>
	{/if}
	<form class="make" onsubmit={create}>
		<label class="field">
			<span class="label">New token</span>
			<input bind:value={name} placeholder="nightly-digest" maxlength={64} required autocomplete="off" />
		</label>
		<Button type="submit" size="sm" disabled={!name.trim()}>Make a token</Button>
	</form>
	{#if tokens}<span class="visually-hidden" aria-live="polite">{plural(tokens.length, 'token')}</span>{/if}
</Panel>

<style>
	.tokens {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.tokens li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 12px;
		padding: 8px 0;
		border-bottom: 1px solid var(--line-soft);
	}
	.who {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.name {
		font-weight: 600;
		overflow-wrap: anywhere;
	}
	.what {
		flex: 1;
		min-width: 160px;
		font-size: 0.8125rem;
	}
	.made {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 12px;
		border: 2px solid var(--warn-line);
		background: var(--surface-2);
	}
	.token {
		font-family: var(--mono);
		font-size: 0.8125rem;
		overflow-wrap: anywhere;
		user-select: all;
	}
	.row-actions {
		display: flex;
		gap: 8px;
	}
	.make {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 8px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		flex: 1 1 180px;
	}
	.label {
		font-size: 0.8125rem;
		font-weight: 500;
	}
	input {
		height: 36px;
		padding: 0 10px;
		border: 2px solid var(--line-strong);
		background: var(--inset);
		color: var(--fg);
		font: inherit;
	}
</style>
