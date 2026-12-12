<script lang="ts">
	import { onMount } from 'svelte';
	import PageHead from '$ui/PageHead.svelte';
	import { REPO } from '$ui/links.ts';
	import { STATUS_URL, parseStatus, type Status } from '$ui/status.ts';

	// The hub caches its status for 30 s; reading it again each minute is plenty.
	const REFRESH_MS = 60_000;
	const TIMEOUT_MS = 6000;

	interface Version {
		commit: string;
		protocol: number | null;
	}

	let status = $state<Status | null>(null);
	let version = $state<Version | null>(null);
	/** When the hub last answered, and when it was last asked. */
	let answered = $state<Date | null>(null);
	let asked = $state<Date | null>(null);
	let failed = $state(false);
	let busy = $state(false);

	/** The version the hub tells beside the status, which `parseStatus` leaves out. */
	function versionOf(value: unknown): Version | null {
		if (typeof value !== 'object' || value === null) return null;
		const v = (value as { version?: { commit?: unknown; protocol?: { id?: unknown } } }).version;
		if (!v || typeof v.commit !== 'string') return null;
		return { commit: v.commit, protocol: typeof v.protocol?.id === 'number' ? v.protocol.id : null };
	}

	async function refresh() {
		busy = true;
		const abort = new AbortController();
		const timer = setTimeout(() => abort.abort(), TIMEOUT_MS);
		try {
			const response = await fetch(STATUS_URL, { signal: abort.signal, credentials: 'omit' });
			const body: unknown = response.ok ? await response.json() : null;
			const parsed = parseStatus(body);
			if (!parsed) throw new Error('no status');
			status = parsed;
			version = versionOf(body);
			answered = new Date();
			failed = false;
		} catch {
			failed = true;
		} finally {
			clearTimeout(timer);
			asked = new Date();
			busy = false;
		}
	}

	onMount(() => {
		refresh();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') refresh();
		}, REFRESH_MS);
		return () => clearInterval(timer);
	});

	const time = (d: Date | null) =>
		d ? d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' }) : '';

	const phase = $derived(
		failed && !status
			? 'down'
			: failed
				? 'stale'
				: !status
					? 'loading'
					: status.network.lobby
	);
	const headline = $derived(
		{
			loading: 'Asking the hub…',
			down: 'The hub does not answer',
			stale: 'The hub stopped answering',
			open: 'The official server is open',
			starting: 'The official server is starting',
			asleep: 'The official server is asleep'
		}[phase]
	);
	const detail = $derived(
		{
			loading: '',
			down: 'The official server may be down, or your network may block it. This page tries again each minute.',
			stale: `What follows is what it said at ${time(answered)}. This page tries again each minute.`,
			open: 'Join it from the game or the browser.',
			starting: 'It will be open in a moment.',
			asleep: 'Nobody is playing: the first player to join wakes it up.'
		}[phase]
	);
</script>

<PageHead
	kicker="Status"
	title="Server status"
	description="The state of the official server, as its hub tells it. This page reads it again each minute."
/>

<section class="band">
	<div class="wrap">
		<div class="banner {phase}" role="status" aria-live="polite">
			<span class="light" aria-hidden="true"></span>
			<div>
				<h2>{headline}</h2>
				{#if detail}<p>{detail}</p>{/if}
			</div>
			<button class="btn" type="button" onclick={refresh} disabled={busy}>
				{busy ? 'Checking…' : 'Check now'}
			</button>
		</div>

		<dl class="grid" class:dim={phase === 'stale'}>
			<div class="slotted">
				<dt>Lobby</dt>
				<dd>
					{#if status}
						{{ open: 'Open', starting: 'Starting', asleep: 'Asleep' }[status.network.lobby]}
					{:else}–{/if}
				</dd>
			</div>
			<div class="slotted">
				<dt>Players online</dt>
				<dd>{status ? status.network.players : '–'}</dd>
			</div>
			<div class="slotted">
				<dt>Games under way</dt>
				<dd>{status ? status.network.games : '–'}</dd>
			</div>
			<div class="slotted">
				<dt>Season</dt>
				<dd>
					{#if status?.season}
						Season {status.season.number}
						<small>Week {status.season.week} of {status.season.weeks}</small>
					{:else if status}
						None now
					{:else}–{/if}
				</dd>
			</div>
			<div class="slotted wide">
				<dt>Game of the week</dt>
				<dd>
					{#if status?.season}
						<a href="/network/{status.season.featured.id}/">{status.season.featured.name}</a>
						<small>Double experience this week</small>
					{:else}–{/if}
				</dd>
			</div>
			<div class="slotted wide">
				<dt>Version</dt>
				<dd>
					{#if version}
						{#if version.protocol !== null}Protocol {version.protocol}{/if}
						{#if /^[0-9a-f]{7,40}$/.test(version.commit)}
							<small
								>Commit <a href="{REPO}/commit/{version.commit}">{version.commit.slice(0, 9)}</a></small
							>
						{/if}
					{:else}–{/if}
				</dd>
			</div>
		</dl>

		<p class="checked">
			{#if asked}
				Last asked at {time(asked)}{#if answered && failed}, last answer at {time(answered)}{/if}.
			{/if}
			Players online counts people only, never the AI players of the lobby and the games.
		</p>
	</div>
</section>

<style>
	.banner {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		align-items: center;
		gap: 20px;
		padding: clamp(20px, 3vw, 32px);
		background: var(--panel);
		border: 1px solid var(--line);
		box-shadow: inset 4px 0 0 var(--muted);
	}
	.banner h2 {
		margin: 0;
		font-size: clamp(1.5rem, 3.4vw, 2.3rem);
	}
	.banner p {
		margin: 6px 0 0;
		color: #cfc9bb;
	}
	.light {
		width: 22px;
		height: 22px;
		background: var(--muted);
	}
	.open {
		box-shadow: inset 4px 0 0 var(--green);
	}
	.open .light {
		background: var(--green);
		box-shadow: 0 0 16px var(--green);
	}
	.starting,
	.asleep {
		box-shadow: inset 4px 0 0 var(--gold);
	}
	.starting .light {
		background: var(--gold);
	}
	.asleep .light {
		background: var(--gold-lo);
	}
	.down,
	.stale {
		box-shadow: inset 4px 0 0 var(--red);
	}
	.down .light,
	.stale .light {
		background: var(--red);
	}
	.loading .light {
		animation: blink 1s steps(2) infinite;
	}
	@keyframes blink {
		50% {
			opacity: 0.3;
		}
	}
	.btn:disabled {
		opacity: 0.6;
		cursor: default;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 12px;
		margin: 20px 0 0;
	}
	.grid.dim {
		opacity: 0.6;
	}
	.slotted {
		padding: 18px 20px;
		background: var(--slot);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.wide {
		grid-column: span 2;
	}
	dt {
		color: var(--muted);
		font-size: 0.85rem;
	}
	dd {
		display: grid;
		gap: 2px;
		margin: 6px 0 0;
		font: 700 clamp(1.5rem, 3vw, 2.1rem) / 1.1 var(--display);
	}
	dd small {
		color: var(--muted);
		font: 500 0.9rem/1.4 var(--body);
	}
	dd a {
		color: var(--gold);
		text-decoration: none;
	}
	dd a:hover {
		text-decoration: underline;
	}
	.checked {
		margin-top: 18px;
		color: var(--muted);
		font-size: 0.9rem;
	}
	@media (max-width: 860px) {
		.grid {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
	@media (max-width: 560px) {
		.banner {
			grid-template-columns: auto minmax(0, 1fr);
		}
		.banner .btn {
			grid-column: 1 / -1;
		}
		.wide {
			grid-column: 1 / -1;
		}
	}
</style>
