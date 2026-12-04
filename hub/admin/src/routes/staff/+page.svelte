<script lang="ts">
	import { resolve } from '$app/paths';
	import { ComingSoon, PageHeader } from '#lib/ui/index.ts';
</script>

<svelte:head>
	<title>Staff and rights · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader title="Staff and rights" subtitle="Who can do what: in this admin, and in the game." />
	<ComingSoon>
		<p>
			The admins, moderators and hosts, what each role may do, and who is signed in to this admin
			will show here. Meanwhile, a role is granted or revoked in the player's file, from
			<a href={resolve('/players')}>Players</a>.
		</p>
	</ComingSoon>
</div>
