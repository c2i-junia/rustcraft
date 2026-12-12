<!--
	A panorama of the game's main menu, its four sides in a row that drifts slowly sideways, as the
	menu turns its camera. The pictures are copied into static/game by scripts/pictures.ts.
-->
<script lang="ts">
	let {
		place = 'lobby',
		seconds = 160
	}: { place?: 'lobby' | 'abyss'; seconds?: number } = $props();

	const SIDES = ['north', 'east', 'south', 'west'];
</script>

<div class="panorama" aria-hidden="true">
	<div class="strip" style:--seconds="{seconds}s">
		{#each [0, 1] as round (round)}
			{#each SIDES as side (side)}
				<img src="/game/panorama/{place}/{side}.png" alt="" width="512" height="512" />
			{/each}
		{/each}
	</div>
</div>

<style>
	.panorama {
		position: absolute;
		inset: 0;
		overflow: hidden;
		background: #2a3f5a;
	}
	.strip {
		display: flex;
		height: 100%;
		width: max-content;
		animation: drift var(--seconds) linear infinite;
	}
	img {
		display: block;
		height: 100%;
		width: auto;
		max-width: none;
		aspect-ratio: 1;
		/* The sides meet edge to edge, without a hairline between them */
		margin-right: -1px;
	}
	@keyframes drift {
		to {
			transform: translateX(-50%);
		}
	}
</style>
