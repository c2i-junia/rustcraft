<script lang="ts">
	import { resolve } from '$app/paths';
	import { ComingSoon, LinkButton, PageHeader } from '#lib/ui/index.ts';
</script>

<svelte:head>
	<title>Releases · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Releases"
		mode="hub"
		subtitle="From the code on main to what players run: where each step stands."
	/>
	<ComingSoon>
		<p>
			The CI of main, deploying and rolling back, the history of the deployments and the versions
			players run will show here. Meanwhile, the hub is deployed and rolled back from the Machine
			page.
		</p>
		<div><LinkButton href={resolve('/machine')}>Deploy from Machine</LinkButton></div>
	</ComingSoon>
</div>
