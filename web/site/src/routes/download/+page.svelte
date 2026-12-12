<script lang="ts">
	import { onMount } from 'svelte';
	import PageHead from '$ui/PageHead.svelte';
	import { LAUNCHER, RELEASES, REPO, WIKI } from '$ui/links.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	type Os = 'windows' | 'linux' | 'android' | 'mac' | 'ios' | 'other';
	type Way = 'windows' | 'linux' | 'android' | 'browser';

	// Read in the browser: the page is prerendered, so it starts with every way in its order.
	let os = $state<Os>('other');

	onMount(() => {
		const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
		const ua = `${nav.userAgentData?.platform ?? ''} ${navigator.userAgent}`.toLowerCase();
		if (/android/.test(ua)) os = 'android';
		else if (/iphone|ipad|ipod/.test(ua)) os = 'ios';
		else if (/windows|win32|win64/.test(ua)) os = 'windows';
		else if (/mac ?os|macintosh/.test(ua)) os = navigator.maxTouchPoints > 1 ? 'ios' : 'mac';
		else if (/linux|x11|cros/.test(ua)) os = 'linux';
	});

	const OS_NAME: Record<Os, string> = {
		windows: 'Windows',
		linux: 'Linux',
		android: 'Android',
		mac: 'macOS',
		ios: 'iOS',
		other: ''
	};
	// What each system is offered first
	const FIRST: Record<Os, Way> = {
		windows: 'windows',
		linux: 'linux',
		android: 'android',
		mac: 'browser',
		ios: 'browser',
		other: 'windows'
	};
	const ORDER: Way[] = ['windows', 'linux', 'browser', 'android'];
	const ways = $derived([FIRST[os], ...ORDER.filter((w) => w !== FIRST[os])]);
</script>

<PageHead
	kicker="Download"
	title="Get Rustcraft"
	description="The launcher for Windows and Linux installs the game and keeps it up to date. The browser needs nothing installed."
	image="/game/shots/village.jpg"
>
	{#if data.release}
		<span class="tag gold">Latest version {data.release.version}{data.release.when ? `, ${data.release.when}` : ''}</span>
	{/if}
</PageHead>

<section class="band">
	<div class="wrap">
		{#if OS_NAME[os]}
			<p class="detected">For {OS_NAME[os]}{os === 'mac' || os === 'ios' ? ': no native build yet, play in the browser' : ''}</p>
		{/if}
		<ol class="ways">
			{#each ways as way, i (way)}
				<li class="way panel" class:first={i === 0}>
					{#if way === 'windows'}
						<div class="text">
							<h2>Windows</h2>
							<p>
								The Rustcraft Launcher installs the stable releases and the nightlies, keeps several
								versions side by side, checks each download and updates itself.
							</p>
							<p class="small">64-bit Windows.</p>
						</div>
						<div class="act">
							<a class="btn big" class:primary={i === 0} href="{LAUNCHER}-windows-x86_64.exe"
								>Download the launcher</a
							>
						</div>
					{:else if way === 'linux'}
						<div class="text">
							<h2>Linux</h2>
							<p>
								The Rustcraft Launcher installs the game and keeps it up to date. Make it executable
								first:
								<code>chmod +x rustcraft-launcher-linux-x86_64</code>.
							</p>
							<p class="small">
								x86-64, glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 and later), and a GPU
								driver with Vulkan.
							</p>
						</div>
						<div class="act">
							<a class="btn big" class:primary={i === 0} href="{LAUNCHER}-linux-x86_64"
								>Download the launcher</a
							>
						</div>
					{:else if way === 'browser'}
						<div class="text">
							<h2>In the browser</h2>
							<p>
								Nothing to install: the official network, realms and friends' worlds, with your
								Rustcraft account. Singleplayer stays in the desktop game.
							</p>
							<p class="small">
								A browser with WebGPU: Chrome or Edge on a computer, Firefox on Windows, Safari 26 on
								a Mac.
							</p>
						</div>
						<div class="act">
							<a class="btn big" class:primary={i === 0} href="/play/" rel="external"
								>Play in the browser</a
							>
						</div>
					{:else}
						<div class="text">
							<h2>Android</h2>
							<p>
								The game runs on phones and tablets: solo worlds, the Abyss and the official network.
								No APK is published yet: build it from the sources with
								<code>just android-build --release</code>.
							</p>
							<p class="small">Android 10 or later, with Vulkan.</p>
						</div>
						<div class="act">
							<a class="btn big" href="{REPO}/blob/main/android/README.md">How to build it</a>
						</div>
					{/if}
				</li>
			{/each}
		</ol>
	</div>
</section>

<section class="band alt">
	<div class="wrap other">
		<div>
			<h2 class="h">Archives</h2>
			<p>
				Every release as an archive for Windows and Linux, with its checksums. Extract it and run
				<code>bin/rustcraft</code> (<code>bin\rustcraft.exe</code> on Windows); keep
				<code>data</code> beside <code>bin</code>.
			</p>
			<a class="btn" href={RELEASES}>All releases</a>
		</div>
		<div>
			<h2 class="h">The nightly</h2>
			<p>
				The game as it is being made, built again each night something changed and its tests
				passed. It has the next version's changes early, and its bugs.
			</p>
			<div class="row">
				<a class="btn" href="{REPO}/releases/download/nightly/rustcraft-nightly-windows-x86_64.zip"
					>Windows</a
				>
				<a class="btn" href="{REPO}/releases/download/nightly/rustcraft-nightly-linux-x86_64.tar.gz"
					>Linux</a
				>
			</div>
		</div>
		<div>
			<h2 class="h">From source</h2>
			<p>
				Rust, <code>just</code> and a few system libraries. The guide lists them for Windows, Arch,
				Debian and Fedora.
			</p>
			<a class="btn" href="{REPO}/blob/main/docs/tutorials/first-build.md">Build the game</a>
		</div>
	</div>
</section>

<section class="band faq">
	<div class="wrap">
		<h2 class="h">Questions</h2>
		<details>
			<summary>Where are my worlds kept?</summary>
			<p>
				In the game folder, not beside the game: <code>~/.local/share/rustcraft</code> on Linux,
				<code>%APPDATA%\rustcraft</code> on Windows. Updating or reinstalling the game keeps them.
			</p>
		</details>
		<details>
			<summary>How do I update?</summary>
			<p>
				The launcher keeps the game and itself up to date. With an archive, extract the new one over
				the old folder or beside it: the worlds and settings stay in the game folder.
			</p>
		</details>
		<details>
			<summary>Can I play with a friend on another version?</summary>
			<p>
				No: the players and the server need the same version. The launcher can install the version
				the official server speaks, and the browser game always does.
			</p>
		</details>
		<details>
			<summary>Is the nightly safe for my worlds?</summary>
			<p>
				It uses the same game folder as the stable game, and an older version may not open a world
				played in a newer one. Copy the worlds you care for first; the launcher offers to back them
				up.
			</p>
		</details>
		<details>
			<summary>On Linux the game stops at once with an error about GLIBC.</summary>
			<p>
				Your system is older than the game needs: glibc 2.39 or newer. <code>ldd --version</code>
				prints yours. Play in the browser meanwhile.
			</p>
		</details>
		<p class="more">More in the wiki: <a href="{WIKI}/play/install">Install the game</a>.</p>
	</div>
</section>

<style>
	.detected {
		margin: 0 0 14px;
		color: var(--teal);
		font: 500 1.1rem/1.3 var(--display);
	}
	.ways {
		display: grid;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.way {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: center;
		gap: 24px;
	}
	.way.first {
		padding-block: clamp(24px, 3vw, 36px);
		border-color: var(--gold-lo);
		box-shadow: inset 4px 0 0 var(--gold);
		background: linear-gradient(90deg, rgb(240 181 74 / 0.08), transparent 50%), var(--panel);
	}
	.way h2 {
		margin: 0 0 8px;
		font-size: 1.6rem;
	}
	.way.first h2 {
		font-size: clamp(2rem, 4vw, 2.6rem);
	}
	.way p {
		margin: 0 0 6px;
		color: #cfc9bb;
		max-width: 70ch;
	}
	.small {
		color: var(--muted) !important;
		font-size: 0.9rem;
	}
	code {
		padding: 1px 5px;
		background: var(--slot);
		font-size: 0.88em;
		overflow-wrap: anywhere;
	}
	.h {
		margin: 0 0 12px;
		font-size: clamp(1.6rem, 3vw, 2.1rem);
	}
	.other {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: clamp(20px, 4vw, 48px);
	}
	.other p {
		color: #cfc9bb;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.faq .wrap > * {
		max-width: 860px;
	}
	details {
		border-bottom: 1px solid var(--line);
	}
	summary {
		padding: 16px 0;
		cursor: pointer;
		font-weight: 600;
	}
	summary::marker {
		color: var(--gold);
	}
	details p {
		margin: 0 0 18px;
		color: #cfc9bb;
	}
	.more {
		margin-top: 24px;
		color: var(--muted);
	}
	@media (max-width: 760px) {
		.way {
			grid-template-columns: 1fr;
			gap: 14px;
		}
		.act .btn {
			width: 100%;
		}
		.other {
			grid-template-columns: 1fr;
		}
	}
</style>
