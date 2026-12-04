<script lang="ts">
	import ReportInbox from '#lib/components/ReportInbox.svelte';
	import { PageHeader } from '#lib/ui/index.ts';
</script>

<svelte:head>
	<title>Moderation · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Moderation"
		subtitle="The reports players sent, one case per reported player, and the mutes running."
	/>
	<ReportInbox />
</div>
