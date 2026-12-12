<!-- The state of the official server, read from the hub each minute; nothing while unknown. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { fetchStatus, type Status } from './status.ts';

	let { href = '/status/', onstatus }: { href?: string; onstatus?: (s: Status) => void } =
		$props();

	// The hub caches its status for 30 s; reading it again each minute is plenty.
	const REFRESH_MS = 60_000;
	let status = $state<Status | null>(null);

	onMount(() => {
		let alive = true;
		const refresh = async () => {
			const fresh = await fetchStatus();
			// A later failure keeps what was shown rather than removing it under the reader.
			if (alive && fresh) {
				status = fresh;
				onstatus?.(fresh);
			}
		};
		refresh();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') refresh();
		}, REFRESH_MS);
		return () => {
			alive = false;
			clearInterval(timer);
		};
	});

	const label = $derived(
		!status
			? ''
			: status.network.lobby === 'open'
				? `${status.network.players} online`
				: status.network.lobby === 'asleep'
					? 'Asleep'
					: 'Starting'
	);
</script>

<span class="slot-pill" aria-live="polite">
	{#if status}
		<a class="pill" {href} title="The official server">
			<span class="dot {status.network.lobby}" aria-hidden="true"></span>
			<span>{label}</span>
		</a>
	{/if}
</span>

<style>
	.slot-pill {
		display: inline-flex;
		min-width: 0;
	}
	.pill {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 5px 12px;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: rgb(17 19 24 / 0.85);
		color: var(--text);
		font-size: 0.82rem;
		text-decoration: none;
		white-space: nowrap;
	}
	.pill:hover {
		border-color: var(--bevel-hi);
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--muted);
	}
	.dot.open {
		background: var(--green);
		box-shadow: 0 0 8px var(--green);
	}
	.dot.starting {
		background: var(--gold);
	}
</style>
