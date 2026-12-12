<script lang="ts">
	import PageHead from '$ui/PageHead.svelte';
	import { WIKI } from '$ui/links.ts';
	import Panorama from '#lib/components/Panorama.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const guide = (slug: string) => `${WIKI}/guides/${slug}`;
	const groups = $derived([
		{ title: 'Animals', list: data.creatures.animals },
		{ title: 'Hostile', list: data.creatures.hostile },
		{ title: 'Bosses and guardians', list: data.creatures.guardians },
		{ title: 'Villagers', list: data.creatures.villagers }
	]);
</script>

<PageHead
	kicker="The world"
	title="From the surface to the sky"
	description="Every world is generated from its seed: land and seas, caves that get harder with depth, a shaft down to the Lagoon, and space above the clouds."
	image="/images/world.webp"
>
	<a class="btn primary" href="/download/">Play now</a>
	<a class="btn" href={WIKI}>Open the wiki</a>
</PageHead>

<nav class="strata" aria-label="Layers of the world">
	<div class="wrap">
		<a href="#surface">Surface</a>
		<a href="#structures">Structures</a>
		<a href="#underground">Underground</a>
		<a href="#abyss">The Abyss</a>
		<a href="#sky">The sky</a>
		<a href="#creatures">Creatures</a>
	</div>
</nav>

<section id="surface" class="layer pictured" style:--picture="url(/game/shots/terrain.jpg)">
	<div class="wrap">
		<p class="depth">Surface</p>
		<h2>{data.biomes.length} biomes</h2>
		<p class="lead">
			Plains, forests, deserts, jungles, ice spikes and mountains, with rivers between them and
			oceans around them. Days and nights, rain and thunderstorms come for every player at once and
			are kept in the save. Four world types: default, large biomes, archipelago and single biome.
		</p>
		<ul class="chips">
			{#each data.biomes as biome (biome.slug)}
				<li><a href="{WIKI}/biomes/{biome.slug}" title={biome.note}>{biome.name}</a></li>
			{/each}
		</ul>
		<div class="links">
			<a href="{WIKI}/biomes">Biomes</a>
			<a href={guide('weather')}>Day, night and weather</a>
			<a href={guide('first-day')}>Your first day</a>
		</div>
	</div>
</section>

<section id="structures" class="layer pictured right" style:--picture="url(/game/shots/village.jpg)">
	<div class="wrap">
		<p class="depth">Surface and below</p>
		<h2>Villages, dungeons and ruins</h2>
		<p class="lead">
			Villages in four styles, plains, savanna, desert and snowy, whose villagers trade. Dungeons
			from the surface down to the lava, shipwrecks on the sea floor with treasure buried near
			them, and great structures each held by its guardian: ruins, crypts, sanctuaries, buried
			temples, fallen fortresses and sunken cities.
		</p>
		<div class="links">
			<a href={guide('structures')}>Structures</a>
			<a href={guide('trading')}>Villagers and trade</a>
		</div>
	</div>
</section>

<section id="underground" class="layer pictured" style:--picture="url(/game/shots/caves.jpg)">
	<div class="wrap">
		<p class="depth">Below y 50</p>
		<h2>Three tiers underground</h2>
		<p class="lead">
			The deeper you go, the stronger and more numerous the hostiles, and the better what they
			drop. Ores wait for a pickaxe of their level, lava fills the lowest caves, and bedrock closes
			the world at y -64.
		</p>
		<ol class="tiers">
			<li><span>The Caves</span><span>below y 50</span></li>
			<li><span>The Depths</span><span>below y 0</span></li>
			<li><span>The Furnace</span><span>below y -40</span></li>
		</ol>
		<p class="note">
			At the lava level sleeps the Ember Mother, on an island in a lake of lava. A depths compass
			points to her lair, and once beaten she never comes back.
		</p>
		<div class="links">
			<a href={guide('depths')}>The depths</a>
			<a href={guide('ores')}>Ores</a>
			<a href={guide('ember-mother')}>The Ember Mother</a>
		</div>
	</div>
</section>

<section id="abyss" class="layer abyss">
	<Panorama place="abyss" seconds={220} />
	<div class="shade" aria-hidden="true"></div>
	<div class="wrap">
		<p class="depth">Down to y -256</p>
		<h2>The Abyss</h2>
		<p class="lead">
			Somewhere in each world a shaft 400 blocks across opens in the ground. Down its walls: the
			Rim, tiers of turf and limestone with ramps and waterfalls, then the Hanging Woods under giant
			ledges, the Veil, a sea of clouds, and at the bottom the Lagoon, a forest at y -256. Under the
			Lagoon, the Drowned Caves lead to the Inverted Forest.
		</p>
		<p class="note">
			Wyverns nest on its pillars. Feed one three lantern fruits and it is yours to fly. Find the
			shaft with <code>/locate abyss</code>.
		</p>
		<div class="links">
			<a href={guide('wyverns')}>Wyverns</a>
			<a href={guide('ice-axes')}>Ice axes</a>
		</div>
	</div>
</section>

<section id="sky" class="layer sky">
	<div class="stars" aria-hidden="true"></div>
	<div class="wrap">
		<p class="depth">Above y 400</p>
		<h2>Up into space</h2>
		<p class="lead">
			Sky islets float over the clouds, each pulling you onto its six faces. Higher, the Voûte
			lightens your weight until the Void, where you drift. A moon, La Pâle, hangs over the spawn,
			and asteroids of stone and ice drift around it.
		</p>
		<ol class="tiers">
			<li><span>The Voûte</span><span>y 400 to 1 500</span></li>
			<li><span>The Void</span><span>above y 1 500</span></li>
			<li><span>The Éboulis</span><span>y 2 000 to 7 000</span></li>
			<li><span>La Pâle</span><span>4 200 above the spawn</span></li>
		</ol>
		<p class="note">
			In survival the air thins: a space suit carries five minutes of it, sealed rooms keep it,
			and a rocket burns ergol where wings and propellers stop working.
		</p>
		<div class="links">
			<a href={guide('space')}>The Voûte and the Void</a>
			<a href={guide('living-in-space')}>Living in space</a>
			<a href={guide('weightlessness')}>Weightlessness</a>
		</div>
	</div>
</section>

<section id="creatures" class="band alt">
	<div class="wrap">
		<p class="kicker">Creatures</p>
		<h2 class="title">Who lives there</h2>
		<p class="lead">
			Portraits drawn from the game's own models. Each one opens its page in the wiki: where it
			lives, what it does, what it drops.
		</p>
		{#each groups as group (group.title)}
			{#if group.list.length}
				<h3>{group.title}</h3>
				<ul class="slots">
					{#each group.list as c (c.id)}
						<li>
							<a href="{WIKI}/creatures/{c.slug}" title={c.summary}>
								<span class="slot"
									><img src="/game/creatures/{c.id}.png" alt="" width="256" height="256" loading="lazy" /></span
								>
								<span class="name">{c.name}</span>
							</a>
						</li>
					{/each}
				</ul>
			{/if}
		{/each}
	</div>
</section>

<section class="band more">
	<div class="wrap">
		<p class="kicker">And in the world</p>
		<h2 class="title">What you build, and what comes at you</h2>
		<ul class="cards">
			<li class="panel">
				<h3>Vehicles</h3>
				<p>Boats, cars, planes and airships built block by block, then moved by physics.</p>
				<a href={guide('vehicles')}>Vehicles</a>
			</li>
			<li class="panel">
				<h3>Electricity</h3>
				<p>Generators, solar panels, wind turbines and water wheels, cables, batteries and machines.</p>
				<a href={guide('electricity')}>Electricity</a>
			</li>
			<li class="panel">
				<h3>Giants</h3>
				<p>The Cairn Titan, the Ember Wyrm and the Stone Behemoth, from 8 to 128 blocks.</p>
				<a href={guide('giants')}>Giants</a>
			</li>
			<li class="panel">
				<h3>Disasters</h3>
				<p>A tornado, a volcanic eruption or a tsunami that really breaks the land.</p>
				<a href={guide('disasters')}>Natural disasters</a>
			</li>
		</ul>
	</div>
</section>

<style>
	.strata {
		position: sticky;
		top: var(--header-h);
		z-index: 10;
		background: rgb(11 12 16 / 0.94);
		border-bottom: 1px solid var(--line);
		padding-inline: var(--gutter);
		overflow-x: auto;
	}
	.strata .wrap {
		display: flex;
		gap: 4px;
	}
	.strata a {
		flex: none;
		padding: 12px 12px;
		color: #d9d3c5;
		text-decoration: none;
		font-size: 0.92rem;
		font-weight: 500;
	}
	.strata a:hover {
		color: var(--gold);
	}

	.layer {
		position: relative;
		display: grid;
		align-items: center;
		min-height: min(88vh, 820px);
		padding: clamp(72px, 10vw, 140px) var(--gutter);
		overflow: hidden;
		isolation: isolate;
	}
	.layer .wrap {
		position: relative;
		width: 100%;
	}
	.layer .wrap > :not(.chips) {
		max-width: 640px;
	}
	.pictured {
		background:
			linear-gradient(90deg, rgb(11 12 16 / 0.95), rgb(11 12 16 / 0.8) 45%, rgb(11 12 16 / 0.2)),
			var(--picture) center / cover;
	}
	.pictured.right {
		background:
			linear-gradient(270deg, rgb(11 12 16 / 0.95), rgb(11 12 16 / 0.8) 45%, rgb(11 12 16 / 0.2)),
			var(--picture) center / cover;
	}
	.pictured.right .wrap {
		display: grid;
		justify-items: end;
	}
	.depth {
		display: inline-block;
		margin: 0 0 14px;
		padding: 4px 10px;
		background: rgb(63 196 180 / 0.14);
		color: var(--teal);
		font: 500 1rem/1.3 var(--display);
	}
	h2 {
		margin: 0 0 16px;
		font-size: clamp(2.4rem, 6vw, 4.2rem);
		text-shadow: 0 3px 0 rgb(0 0 0 / 0.5);
	}
	.layer .lead {
		color: #e2dccd;
	}
	.note {
		color: #cfc9bb;
	}
	.links {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin-top: 22px;
	}
	.links a,
	.cards a {
		display: inline-flex;
		align-items: center;
		min-height: 40px;
		padding: 8px 14px;
		background: rgb(37 42 51 / 0.9);
		color: var(--text);
		font-size: 0.92rem;
		font-weight: 600;
		text-decoration: none;
		box-shadow:
			inset 2px 2px 0 var(--bevel-hi),
			inset -2px -2px 0 var(--bevel-lo);
	}
	.links a::after,
	.cards a::after {
		content: ' →';
		margin-left: 6px;
		color: var(--gold);
	}
	.links a:hover,
	.cards a:hover {
		background: var(--raise-hover);
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		max-width: 760px;
		margin: 22px 0 0;
		padding: 0;
		list-style: none;
	}
	.chips a {
		display: block;
		padding: 4px 10px;
		background: rgb(12 14 18 / 0.8);
		border: 1px solid var(--line);
		color: #e2dccd;
		font-size: 0.88rem;
		text-decoration: none;
	}
	.chips a:hover {
		border-color: var(--gold);
		color: var(--gold);
	}

	.tiers {
		display: grid;
		gap: 4px;
		margin: 22px 0;
		padding: 0;
		list-style: none;
	}
	.tiers li {
		display: flex;
		justify-content: space-between;
		gap: 16px;
		padding: 12px 16px;
		background: rgb(12 14 18 / 0.82);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
	}
	.tiers li span:first-child {
		font: 700 1.2rem/1.2 var(--display);
	}
	.tiers li span:last-child {
		color: var(--gold);
		font-family: var(--display);
		text-align: right;
	}
	#underground .tiers li:nth-child(2) span:first-child {
		color: #f0a86a;
	}
	#underground .tiers li:nth-child(3) span:first-child {
		color: var(--red);
	}

	.abyss .shade {
		position: absolute;
		inset: 0;
		background:
			linear-gradient(90deg, rgb(11 12 16 / 0.92), rgb(11 12 16 / 0.7) 50%, rgb(11 12 16 / 0.25)),
			linear-gradient(180deg, transparent 60%, rgb(11 12 16 / 0.6));
	}

	.sky {
		background:
			radial-gradient(ellipse at 80% 120%, rgb(63 120 196 / 0.45), transparent 60%),
			linear-gradient(180deg, #020306, #0a1226 70%, #14284a);
	}
	.stars {
		position: absolute;
		inset: 0;
		opacity: 0.8;
		background-image:
			radial-gradient(1.5px 1.5px at 12% 18%, #fff 50%, transparent 51%),
			radial-gradient(1px 1px at 28% 62%, #fff 50%, transparent 51%),
			radial-gradient(2px 2px at 44% 30%, #f6cf86 50%, transparent 51%),
			radial-gradient(1px 1px at 58% 12%, #fff 50%, transparent 51%),
			radial-gradient(1.5px 1.5px at 72% 44%, #9cf2e4 50%, transparent 51%),
			radial-gradient(1px 1px at 86% 22%, #fff 50%, transparent 51%),
			radial-gradient(1px 1px at 92% 70%, #fff 50%, transparent 51%),
			radial-gradient(1.5px 1.5px at 66% 80%, #fff 50%, transparent 51%),
			radial-gradient(1px 1px at 6% 84%, #fff 50%, transparent 51%),
			radial-gradient(1px 1px at 36% 90%, #fff 50%, transparent 51%);
		background-size: 420px 420px;
	}
	.stars::after {
		/* La Pâle: a grey moon of regolith, drawn in squares */
		content: '';
		position: absolute;
		top: 14%;
		right: 9%;
		width: clamp(90px, 16vw, 220px);
		aspect-ratio: 1;
		background:
			radial-gradient(circle at 30% 35%, #6f7178 0 12%, transparent 13%),
			radial-gradient(circle at 65% 60%, #74767d 0 9%, transparent 10%),
			radial-gradient(circle at 55% 25%, #7c7e85 0 6%, transparent 7%),
			linear-gradient(135deg, #c9c7c0, #8f8e8a);
		box-shadow:
			0 0 60px rgb(201 199 192 / 0.25),
			inset -16px -16px 0 rgb(0 0 0 / 0.22);
	}

	.title {
		font-size: clamp(2rem, 4.4vw, 3.2rem);
	}
	#creatures h3 {
		margin: 36px 0 12px;
		color: var(--muted);
		font-size: 1.2rem;
	}
	.slots {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
		gap: 10px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.slots a {
		display: grid;
		gap: 6px;
		color: var(--text);
		text-decoration: none;
		text-align: center;
	}
	.slots .slot {
		aspect-ratio: 1;
		padding: 10%;
	}
	.slots img {
		width: 100%;
		height: 100%;
		object-fit: contain;
		transition: transform 0.15s;
	}
	.slots a:hover img {
		transform: scale(1.08);
	}
	.slots a:hover .name {
		color: var(--gold);
	}
	.name {
		font-size: 0.85rem;
		line-height: 1.3;
	}

	.cards {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 14px;
		margin: 28px 0 0;
		padding: 0;
		list-style: none;
	}
	.cards li {
		display: flex;
		flex-direction: column;
		align-items: start;
		gap: 8px;
	}
	.cards h3 {
		margin: 0;
		color: var(--gold);
		font-size: 1.5rem;
	}
	.cards p {
		flex: 1;
		margin: 0;
		color: #cfc9bb;
		font-size: 0.97rem;
	}

	@media (max-width: 960px) {
		.cards {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
	@media (max-width: 760px) {
		.pictured,
		.pictured.right {
			background:
				linear-gradient(180deg, rgb(11 12 16 / 0.9), rgb(11 12 16 / 0.8)),
				var(--picture) center / cover;
		}
		.pictured.right .wrap {
			justify-items: start;
		}
		.layer {
			min-height: 0;
		}
		.stars::after {
			opacity: 0.35;
		}
	}
	@media (max-width: 520px) {
		.cards {
			grid-template-columns: 1fr;
		}
		.slots {
			grid-template-columns: repeat(3, minmax(0, 1fr));
		}
	}
</style>
