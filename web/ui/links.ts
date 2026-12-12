// The addresses every site of rustcraft.dev links to, in one place.

export const SITE = 'https://rustcraft.dev';
export const WIKI = 'https://wiki.rustcraft.dev';
export const REPO = 'https://github.com/rustcraft-dev/rustcraft';
export const ISSUES = `${REPO}/issues`;
export const RELEASES = `${REPO}/releases`;
export const DISCORD = 'https://discord.gg/JNK8TDWS8j';
// The launcher's binaries, written by each nightly (tools/dev/nightly_release.py)
export const LAUNCHER = `${REPO}/releases/download/nightly-builds/rustcraft-launcher`;

/** A page of the site: `origin` is '' on the site itself, `SITE` from the wiki. */
export const sitePath = (origin: string, path: string) => `${origin}${path}`;

/** The pages of the site's header, in order. `key` marks the current one. */
export const NAV = [
	{ key: 'world', title: 'World', path: '/world/' },
	{ key: 'network', title: 'Network', path: '/network/' },
	{ key: 'wiki', title: 'Wiki', href: WIKI },
	{ key: 'changelog', title: 'Changelog', path: '/changelog/' },
	{ key: 'community', title: 'Community', path: '/community/' }
] as const;

export type NavKey = (typeof NAV)[number]['key'] | 'download' | 'status' | 'account' | 'code' | '';

/** The columns of the footer. */
export const FOOTER = [
	{
		title: 'Game',
		links: [
			{ title: 'Download', path: '/download/' },
			{ title: 'Play in the browser', path: '/play/', external: true },
			{ title: 'The world', path: '/world/' },
			{ title: 'The official network', path: '/network/' },
			{ title: 'Changelog', path: '/changelog/' },
			{ title: 'Devlog', path: '/devlog/' }
		]
	},
	{
		title: 'Help',
		links: [
			{ title: 'Wiki', href: WIKI },
			{ title: 'Server status', path: '/status/' },
			{ title: 'Your account', path: '/account/' },
			{ title: 'Report a bug', href: ISSUES }
		]
	},
	{
		title: 'Project',
		links: [
			{ title: 'Discord', href: DISCORD },
			{ title: 'GitHub', href: REPO },
			{ title: 'The code', path: '/code/' },
			{ title: 'Media kit', path: '/media/' }
		]
	}
] as const;
