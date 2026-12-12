<!-- Where the players and the contributors meet: the Discord, GitHub, bugs, mods and servers. -->
<script lang="ts">
	import PageHead from '$ui/PageHead.svelte';
	import Icon from '$ui/Icon.svelte';
	import { DISCORD, ISSUES, RELEASES, REPO, WIKI } from '$ui/links.ts';

	const blob = (path: string) => `${REPO}/blob/main/${path}`;

	// The channels of the Discord, as they are named there (outils/discord of the owner).
	const CHANNELS = [
		{
			category: 'rustcraft',
			channels: [
				{ name: 'info', text: 'Links, and the rules of the Discord.' },
				{ name: 'announcements', text: 'Releases and the progress of the game.' },
				{ name: 'general', text: 'Talk about the game.' },
				{ name: 'play', text: 'Find people to play with.' }
			]
		},
		{
			category: 'dev',
			channels: [
				{ name: 'dev', text: 'Working on the game: code, design, mods.' },
				{ name: 'bugs', text: 'One post per bug, with your version and system.' },
				{ name: 'commits', text: 'The pushes and pull requests of the repository.' }
			]
		},
		{
			category: 'voice',
			voice: true,
			channels: [
				{ name: 'code', text: 'Voice while working on the game.' },
				{ name: 'code 2', text: 'A second room for the same.' },
				{ name: 'playing', text: 'Voice while playing together.' }
			]
		}
	];

	const GITHUB = [
		{ title: 'Source', text: 'The game, the server, the hub, the sites and the mods.', href: REPO },
		{ title: 'Issues', text: 'Bugs, feedback from a game, ideas.', href: ISSUES },
		{ title: 'Releases', text: 'Every version, with its notes and its downloads.', href: RELEASES },
		{ title: 'Pull requests', text: 'Changes under review.', href: `${REPO}/pulls` },
		{
			title: 'CONTRIBUTING.md',
			text: 'The checks, the tests, the commit messages and the branches.',
			href: blob('CONTRIBUTING.md')
		}
	];
</script>

<PageHead
	title="Community"
	kicker="Discord and GitHub"
	description="Rustcraft is made in the open. Talk with the players and the developers on Discord, follow the work and report bugs on GitHub."
>
	<a class="btn primary" href={DISCORD}><Icon name="discord" /> Join the Discord</a>
	<a class="btn" href={REPO}><Icon name="github" /> GitHub</a>
</PageHead>

<section class="band" id="discord">
	<div class="wrap discord">
		<div class="intro">
			<p class="kicker">Discord</p>
			<h2>Where the players and the developers talk</h2>
			<p class="lead">
				Announcements of each version, people to play with, and the development day to day. The
				rules are in the info channel.
			</p>
			<a class="btn primary big" href={DISCORD}><Icon name="discord" size={22} /> Join the Discord</a>
		</div>
		<div class="server panel" aria-label="Channels of the Discord">
			{#each CHANNELS as group (group.category)}
				<div class="category">
					<h3>{group.category}</h3>
					<ul>
						{#each group.channels as channel (channel.name)}
							<li>
								<span class="sigil" aria-hidden="true">
									{#if group.voice}
										<svg viewBox="0 0 16 16" width="15" height="15" fill="currentColor"
											><path d="M2 6h3l4-3v10l-4-3H2Zm9 0h1v4h-1Zm2-2h1v8h-1Z" /></svg
										>
									{:else}#{/if}
								</span>
								<span class="name">{channel.name}</span>
								<span class="what">{channel.text}</span>
							</li>
						{/each}
					</ul>
				</div>
			{/each}
		</div>
	</div>
</section>

<section class="band alt" id="github">
	<div class="wrap">
		<p class="kicker">GitHub</p>
		<h2>The code and the work, in the open</h2>
		<p class="lead">
			Everything is in one repository, under the MIT licence. Issues and pull requests are
			welcome.
		</p>
		<ul class="cards">
			{#each GITHUB as card (card.title)}
				<li>
					<a class="card" href={card.href}>
						<strong>{card.title}</strong>
						<span>{card.text}</span>
					</a>
				</li>
			{/each}
		</ul>
	</div>
</section>

<section class="band" id="bugs">
	<div class="wrap two">
		<div>
			<p class="kicker">Report a bug</p>
			<h2>Found something wrong</h2>
			<p>
				Open an issue with the <strong>Bug</strong> form on GitHub, one bug per issue. It asks for:
			</p>
			<ol class="steps">
				<li>What happens, and what you expected instead.</li>
				<li>The steps to reproduce it, from the main menu.</li>
				<li>The version, shown on the main menu.</li>
				<li>Your system, and for anything drawn wrong or slow, your GPU and its driver.</li>
				<li>What the game printed around the moment, run from a terminal.</li>
			</ol>
			<div class="actions">
				<a class="btn primary" href="{ISSUES}/new/choose">Open an issue</a>
				<a class="btn" href={DISCORD}>Or post in bugs on Discord</a>
			</div>
		</div>
		<div class="side">
			<div class="panel note">
				<h3>A player on the official server</h3>
				<p>
					Type <code>/report &lt;player&gt; &lt;reason&gt;</code> in the chat. It goes to the moderators
					of the official server, with the chat before it.
				</p>
			</div>
			<div class="panel note">
				<h3>A security vulnerability</h3>
				<p>
					Never in an issue: report it in private, as <a href={blob('SECURITY.md')}>SECURITY.md</a>
					says.
				</p>
			</div>
		</div>
	</div>
</section>

<section class="band alt" id="make">
	<div class="wrap">
		<p class="kicker">Make things</p>
		<h2>Mods, servers and the game itself</h2>
		<div class="grid3">
			<article class="panel">
				<h3>Write a mod</h3>
				<p>
					New content is data; its behaviour is a mod, a Rust crate compiled to WebAssembly that the
					server loads and replaces while it runs.
				</p>
				<p class="links">
					<a href={blob('docs/tutorials/first-mod.md')}>Your first mod</a>
					<a href={blob('docs/MODS.md')}>The mod reference</a>
				</p>
			</article>
			<article class="panel">
				<h3>Run a server</h3>
				<p>
					A dedicated server is in every release, and as a Docker image. A realm is a server the hub
					runs for you, with nothing to install.
				</p>
				<p class="links">
					<a href={blob('docs/play/run-a-server.md')}>Run a server</a>
					<a href={blob('docs/play/realms.md')}>Realms</a>
				</p>
			</article>
			<article class="panel">
				<h3>Work on the game</h3>
				<p>
					Build it, read how the crates fit together, then pick an issue. Everything in the
					repository is in English.
				</p>
				<p class="links">
					<a href={blob('docs/tutorials/first-build.md')}>First build</a>
					<a href={blob('ARCHITECTURE.md')}>Architecture</a>
					<a href={blob('CONTRIBUTING.md')}>Contributing</a>
					<a href="/code/">The code in numbers</a>
				</p>
			</article>
		</div>
		<p class="wiki">
			Looking for how the game works rather than how it is made? The <a href={WIKI}>wiki</a> has the
			items, the creatures and the guides.
		</p>
	</div>
</section>

<style>
	h2 {
		margin: 0 0 12px;
		font-size: clamp(1.6rem, 3.2vw, 2.2rem);
	}
	h3 {
		margin: 0 0 8px;
		font-size: 1.2rem;
	}

	/* Discord */
	.discord {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: clamp(24px, 5vw, 64px);
		align-items: center;
	}
	.intro .lead {
		margin: 0 0 24px;
	}
	.server {
		display: grid;
		gap: 18px;
		padding: 18px;
		background: var(--slot);
		box-shadow:
			inset 2px 2px 0 var(--bevel-lo),
			inset -2px -2px 0 var(--bevel-hi);
		border: 0;
	}
	.category h3 {
		margin: 0 0 6px;
		color: var(--muted);
		font-family: var(--body);
		font-size: 0.78rem;
		font-weight: 650;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.category ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.category li {
		display: grid;
		grid-template-columns: 22px auto minmax(0, 1fr);
		align-items: baseline;
		gap: 4px 10px;
		padding: 5px 8px;
	}
	.category li:hover {
		background: var(--raise);
	}
	.sigil {
		color: var(--muted);
		font: 600 1.1rem/1 var(--body);
		text-align: center;
	}
	.name {
		color: var(--text);
		font-weight: 600;
		white-space: nowrap;
	}
	.what {
		color: var(--muted);
		font-size: 0.9rem;
	}

	/* GitHub */
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 220px), 1fr));
		gap: 12px;
		margin: 28px 0 0;
		padding: 0;
		list-style: none;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 6px;
		height: 100%;
		padding: 18px;
		color: var(--text);
		text-decoration: none;
		background: var(--raise);
		box-shadow:
			inset 2px 2px 0 var(--bevel-hi),
			inset -2px -2px 0 var(--bevel-lo);
	}
	.card:hover {
		background: var(--raise-hover);
	}
	.card strong {
		color: var(--gold);
		font-family: var(--display);
		font-size: 1.1rem;
	}
	.card span {
		color: var(--muted);
		font-size: 0.92rem;
	}

	/* Bugs */
	.two {
		display: grid;
		grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr);
		gap: clamp(24px, 5vw, 64px);
	}
	.steps {
		margin: 0 0 24px;
		padding-left: 1.4em;
	}
	.steps li {
		margin: 4px 0;
	}
	.steps li::marker {
		color: var(--gold);
		font-family: var(--display);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
	}
	.side {
		display: grid;
		gap: 16px;
		align-content: start;
	}
	.note p {
		margin: 0;
		color: var(--muted);
	}
	code {
		padding: 0.05em 0.35em;
		font-family: var(--mono);
		font-size: 0.88em;
		color: var(--text);
		background: var(--slot);
		border: 1px solid var(--line);
	}

	/* Make things */
	.grid3 {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 16px;
		margin-top: 24px;
	}
	.grid3 .panel {
		display: flex;
		flex-direction: column;
		background: var(--bg);
	}
	.grid3 p {
		margin: 0 0 12px;
		color: var(--muted);
	}
	.links {
		display: flex;
		flex-wrap: wrap;
		gap: 6px 16px;
		margin-top: auto !important;
	}
	.links a {
		font-weight: 600;
	}
	.wiki {
		margin: 28px 0 0;
		color: var(--muted);
	}

	@media (max-width: 900px) {
		.discord,
		.two,
		.grid3 {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	@media (max-width: 520px) {
		.category li {
			grid-template-columns: 22px minmax(0, 1fr);
		}
		.what {
			grid-column: 2;
		}
	}
</style>
