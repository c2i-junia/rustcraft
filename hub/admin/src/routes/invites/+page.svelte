<script lang="ts">
	import { ComingSoon, PageHeader } from '#lib/ui/index.ts';
</script>

<svelte:head>
	<title>Friend invites · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Friend invites"
		mode="invites"
		subtitle="Players who opened their world to friends, through the hub's relay. The hub only forwards packets."
	/>
	<ComingSoon>
		<p>
			The invites open now (who invites, how many friends, for how long, how much the relay
			forwards) and the totals of the past days will show here.
		</p>
	</ComingSoon>
</div>
