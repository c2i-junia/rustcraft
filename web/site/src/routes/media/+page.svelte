<script lang="ts">
	import PageHead from '$ui/PageHead.svelte';
	import title from '$ui/assets/title.png';
	import mark from '$ui/assets/mark.svg';
	import { DISCORD, REPO, SITE, WIKI } from '$ui/links.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const SIDES = ['north', 'east', 'south', 'west', 'up', 'down'];
	const spaced = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1 $2');
	const named = (file: string) => file.replace(/\.\w+$/, '').replace(/^\w/, (c) => c.toUpperCase());

	// The colours of the look, from the game's own theme (assets/ui/theme.ron)
	const colours = [
		{ name: 'Gold', value: '#F0B54A', note: 'The Brasier: actions, highlights' },
		{ name: 'Teal', value: '#3FC4B4', note: 'Experience: labels, links of a second rank' },
		{ name: 'Panel', value: '#111318', note: 'The panels of the interface' },
		{ name: 'Raised', value: '#252A33', note: 'Buttons' },
		{ name: 'Slot', value: '#0C0E12', note: 'Inventory slots' },
		{ name: 'Text', value: '#EFE9DA', note: 'Text on the dark' },
		{ name: 'Green', value: '#78C75F', note: 'Open, online' },
		{ name: 'Red', value: '#E3593F', note: 'Danger, unreachable' }
	];
</script>

<PageHead
	kicker="Media kit"
	title="Pictures, logo and facts"
	description="For an article, a video or a post: the game's pictures, its title and mark, its colours and a short fact sheet."
	image="/game/shots/abyss.jpg"
/>

<section class="band">
	<div class="wrap facts-wrap">
		<div>
			<p class="kicker">Fact sheet</p>
			<h2>Rustcraft</h2>
			<p class="lead">
				An open-source sandbox of blocks, with survival in generated worlds, the Abyss to go down
				into, space above the clouds, and the mini-games of an official network.
			</p>
		</div>
		<dl class="sheet">
			<div><dt>Genre</dt><dd>Sandbox, survival, multiplayer mini-games</dd></div>
			<div><dt>Written in</dt><dd>Rust, with the Bevy engine</dd></div>
			<div><dt>Platforms</dt><dd>Windows, Linux, Android, web browsers with WebGPU</dd></div>
			<div><dt>Mods</dt><dd>Rust compiled to WebAssembly, loaded while the server runs</dd></div>
			<div>
				<dt>Licence</dt>
				<dd>
					MIT for the code and the original assets; textures derived from Pixel Perfection under CC
					BY-SA 4.0; fonts in the public domain (<a href="{REPO}/blob/main/LICENSE.txt">LICENSE.txt</a>)
				</dd>
			</div>
			<div>
				<dt>Links</dt>
				<dd>
					<a href={SITE}>rustcraft.dev</a> · <a href={WIKI}>Wiki</a> · <a href={REPO}>GitHub</a> ·
					<a href={DISCORD}>Discord</a>
				</dd>
			</div>
		</dl>
	</div>
</section>

<section class="band alt">
	<div class="wrap">
		<p class="kicker">Logo</p>
		<h2>Title and mark</h2>
		<div class="logos">
			<figure class="slot logo">
				<img class="pixel" src={title} alt="The Rustcraft title" width="570" height="93" />
				<figcaption>
					The title, as the game draws it. 190 × 31 pixels: scale it by whole numbers, without
					smoothing. <a href={title} download="rustcraft-title.png">PNG</a>
				</figcaption>
			</figure>
			<figure class="slot logo">
				<img src={mark} alt="The Rustcraft mark" width="120" height="120" />
				<figcaption>
					The mark: a block of gold, the site's icon. <a href={mark} download="rustcraft-mark.svg">SVG</a>
				</figcaption>
			</figure>
		</div>
	</div>
</section>

<section class="band">
	<div class="wrap">
		<p class="kicker">Pictures</p>
		<h2>Screenshots</h2>
		<ul class="shots">
			<li>
				<a href="/og.jpg"><img src="/og.jpg" alt="A forest and a desert" width="1200" height="630" loading="lazy" /></a>
				<span>Link preview · 1200 × 630 · JPEG</span>
			</li>
			<li>
				<a href="/images/world.webp"
					><img src="/images/world.webp" alt="A forest and a desert, with a wooden house" width="1600" height="621" loading="lazy" /></a
				>
				<span>The world · 1600 × 621 · WebP</span>
			</li>
			{#each data.shots as shot (shot)}
				<li>
					<a href="/game/shots/{shot}"><img src="/game/shots/{shot}" alt={named(shot)} loading="lazy" /></a>
					<span>{named(shot)} · JPEG</span>
				</li>
			{/each}
		</ul>

		<h2 class="sub">Panoramas of the main menu</h2>
		<p class="note">
			The six sides of a cube, 512 × 512 each, as the menu turns around them: north, east, south and
			west side by side make a strip.
		</p>
		{#each ['lobby', 'abyss'] as place (place)}
			<div class="panorama">
				<h3>{place === 'lobby' ? 'Le Brasier, the lobby of the network' : 'The Abyss'}</h3>
				<ul>
					{#each SIDES as side (side)}
						<li>
							<a href="/game/panorama/{place}/{side}.png"
								><img src="/game/panorama/{place}/{side}.png" alt="" width="512" height="512" loading="lazy" /></a
							>
							<span>{side}</span>
						</li>
					{/each}
				</ul>
			</div>
		{/each}
	</div>
</section>

<section class="band alt">
	<div class="wrap">
		<p class="kicker">Creatures</p>
		<h2>Portraits</h2>
		<p class="note">Rendered from the game's models, 256 × 256, transparent PNG.</p>
		<ul class="portraits">
			{#each data.portraits as id (id)}
				<li>
					<a class="slot" href="/game/creatures/{id}.png" title={spaced(id)}
						><img src="/game/creatures/{id}.png" alt={spaced(id)} width="256" height="256" loading="lazy" /></a
					>
					<span>{spaced(id)}</span>
				</li>
			{/each}
		</ul>
	</div>
</section>

<section class="band">
	<div class="wrap">
		<p class="kicker">Colours</p>
		<h2>The look</h2>
		<p class="note">
			Taken from the game's interface. Titles in Pixelify Sans, text in Inter.
		</p>
		<ul class="colours">
			{#each colours as c (c.name)}
				<li>
					<span class="swatch" style:background={c.value}></span>
					<strong>{c.name}</strong>
					<code>{c.value}</code>
					<span class="what">{c.note}</span>
				</li>
			{/each}
		</ul>
	</div>
</section>

<style>
	h2 {
		margin: 0 0 16px;
		font-size: clamp(1.9rem, 4vw, 2.8rem);
	}
	h2.sub {
		margin-top: 48px;
		font-size: clamp(1.5rem, 3vw, 2rem);
	}
	.note {
		color: var(--muted);
	}
	.facts-wrap {
		display: grid;
		grid-template-columns: minmax(0, 0.8fr) minmax(0, 1.2fr);
		gap: clamp(24px, 5vw, 64px);
	}
	.sheet {
		margin: 0;
		border-top: 1px solid var(--line);
	}
	.sheet div {
		display: grid;
		grid-template-columns: 130px minmax(0, 1fr);
		gap: 16px;
		padding: 12px 0;
		border-bottom: 1px solid var(--line);
	}
	.sheet dt {
		color: var(--muted);
	}
	.sheet dd {
		margin: 0;
	}

	.logos {
		display: grid;
		grid-template-columns: minmax(0, 2fr) minmax(0, 1fr);
		gap: 14px;
	}
	.logo {
		display: grid;
		gap: 18px;
		justify-items: center;
		align-content: center;
		margin: 0;
		padding: 36px 24px 24px;
	}
	.logo img {
		max-width: 100%;
		height: auto;
	}
	figcaption {
		color: var(--muted);
		font-size: 0.9rem;
		text-align: center;
	}

	.shots {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
		gap: 16px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.shots li,
	.panorama li {
		display: grid;
		gap: 6px;
		color: var(--muted);
		font-size: 0.85rem;
	}
	.shots img {
		display: block;
		width: 100%;
		height: auto;
		aspect-ratio: 16 / 9;
		object-fit: cover;
		border: 1px solid var(--line);
	}
	.shots a:hover img,
	.panorama a:hover img {
		border-color: var(--gold);
	}
	.panorama h3 {
		margin: 24px 0 10px;
		font-size: 1.2rem;
	}
	.panorama ul {
		display: grid;
		grid-template-columns: repeat(6, minmax(0, 1fr));
		gap: 8px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.panorama img {
		display: block;
		width: 100%;
		height: auto;
		border: 1px solid var(--line);
	}

	.portraits {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
		gap: 10px;
		margin: 20px 0 0;
		padding: 0;
		list-style: none;
	}
	.portraits li {
		display: grid;
		gap: 4px;
		color: var(--muted);
		font-size: 0.78rem;
		text-align: center;
	}
	.portraits .slot {
		aspect-ratio: 1;
		padding: 10%;
	}
	.portraits img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}

	.colours {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
		gap: 12px;
		margin: 20px 0 0;
		padding: 0;
		list-style: none;
	}
	.colours li {
		display: grid;
		grid-template-columns: 48px 1fr;
		grid-template-rows: auto auto auto;
		column-gap: 14px;
		align-items: center;
		padding: 12px;
		background: var(--panel);
		border: 1px solid var(--line);
	}
	.swatch {
		grid-row: 1 / 4;
		width: 48px;
		height: 48px;
		box-shadow:
			inset 2px 2px 0 rgb(255 255 255 / 0.25),
			inset -2px -2px 0 rgb(0 0 0 / 0.35);
	}
	.colours code {
		color: var(--muted);
		font-size: 0.85rem;
	}
	.what {
		color: var(--muted);
		font-size: 0.8rem;
	}
	@media (max-width: 860px) {
		.facts-wrap,
		.logos {
			grid-template-columns: 1fr;
		}
		.panorama ul {
			grid-template-columns: repeat(3, minmax(0, 1fr));
		}
	}
	@media (max-width: 520px) {
		.sheet div {
			grid-template-columns: 1fr;
			gap: 2px;
		}
	}
</style>
