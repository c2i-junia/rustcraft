<!-- The footer of every site of rustcraft.dev: the map of the site, the links, the credits. -->
<script lang="ts">
	import mark from './assets/mark.svg';
	import Icon from './Icon.svelte';
	import { DISCORD, FOOTER, REPO } from './links.ts';

	let { origin = '' }: { origin?: string } = $props();
</script>

<footer class="site-footer">
	<div class="inner">
		<div class="about">
			<a class="brand" href="{origin}/"><img src={mark} alt="" width="28" height="28" />Rustcraft</a>
			<p>An open-source sandbox of blocks, written in Rust with Bevy.</p>
			<div class="social">
				<a class="btn" href={DISCORD}><Icon name="discord" /> Discord</a>
				<a class="btn" href={REPO}><Icon name="github" /> GitHub</a>
			</div>
		</div>
		{#each FOOTER as column (column.title)}
			<div class="col">
				<h2>{column.title}</h2>
				<ul>
					{#each column.links as link (link.title)}
						<li>
							<a
								href={'href' in link ? link.href : origin + link.path}
								rel={'external' in link ? 'external' : undefined}>{link.title}</a
							>
						</li>
					{/each}
				</ul>
			</div>
		{/each}
	</div>
	<div class="legal">
		<p>
			Textures from the <a href="https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit"
				>Pixel Perfection</a
			> resource pack by XSSheep and Nova_Wostra. Not affiliated with Mojang or Microsoft.
		</p>
	</div>
</footer>

<style>
	.site-footer {
		background: var(--panel);
		border-top: 1px solid var(--line);
		color: var(--muted);
		font-size: 0.95rem;
	}
	.inner {
		display: grid;
		grid-template-columns: minmax(0, 1.6fr) repeat(3, minmax(0, 1fr));
		gap: 32px;
		max-width: calc(var(--width) + 2 * var(--gutter));
		margin-inline: auto;
		padding: 48px var(--gutter) 32px;
	}
	.brand {
		display: inline-flex;
		align-items: center;
		gap: 10px;
		color: var(--text);
		font: 700 1.5rem/1 var(--display);
		text-decoration: none;
	}
	.about p {
		max-width: 34ch;
	}
	.social {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	h2 {
		margin: 4px 0 12px;
		color: var(--text);
		font-size: 1.05rem;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		margin-bottom: 6px;
	}
	.col a {
		color: var(--muted);
		text-decoration: none;
	}
	.col a:hover {
		color: var(--gold);
	}
	.legal {
		max-width: calc(var(--width) + 2 * var(--gutter));
		margin-inline: auto;
		padding: 16px var(--gutter) 28px;
		border-top: 1px solid var(--line);
		font-size: 0.85rem;
	}
	.legal a {
		color: var(--muted);
	}
	@media (max-width: 860px) {
		.inner {
			grid-template-columns: repeat(3, minmax(0, 1fr));
		}
		.about {
			grid-column: 1 / -1;
		}
	}
	@media (max-width: 520px) {
		.inner {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
</style>
