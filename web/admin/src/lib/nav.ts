// The pages of the admin, as the sidebar and the palette list them, in their four groups.
// A page of a later lot is added here: one entry, in its group. A moderator sees only the pages
// without `adminOnly` (the hub refuses them the rest with 403; see the table of Staff and rights).

import { resolve } from '$app/paths';
import type { Mode } from './ui/modes.ts';

/** The numbers the sidebar can show next to a page (see `NavCounts` in Sidebar.svelte). */
export type NavBadge = 'official' | 'realms' | 'invites' | 'moderation' | 'releases' | 'performance';

export interface NavPage {
	id: string;
	label: string;
	href: string;
	/** The color of its dot. */
	mode: Mode;
	/** Whether the route shown (`page.route.id`) is this page. */
	match: (routeId: string) => boolean;
	/** More words the palette matches. */
	keywords: string[];
	/** Hidden from a moderator. */
	adminOnly?: boolean;
	badge?: NavBadge;
}

export interface NavGroup {
	label: string;
	pages: NavPage[];
}

const exactly = (id: string) => (routeId: string) => routeId === id;

export const NAV: NavGroup[] = [
	{
		label: 'Overview',
		pages: [
			{
				id: 'map',
				label: 'Map',
				href: resolve('/'),
				mode: 'plain',
				match: exactly('/'),
				keywords: ['home', 'pulse', 'overview', 'attention', 'today']
			}
		]
	},
	{
		label: 'Where players are',
		pages: [
			{
				id: 'official',
				label: 'Official server',
				href: resolve('/official'),
				mode: 'official',
				match: exactly('/official'),
				keywords: ['network', 'lobby', 'games', 'season', 'config'],
				badge: 'official'
			},
			{
				id: 'habitants',
				label: 'Habitants',
				href: resolve('/habitants'),
				mode: 'official',
				match: exactly('/habitants'),
				keywords: ['bots', 'ai', 'personas', 'population']
			},
			{
				id: 'realms',
				label: 'Realms',
				href: resolve('/realms'),
				mode: 'realms',
				match: exactly('/realms'),
				keywords: ['worlds', 'hosted'],
				adminOnly: true,
				badge: 'realms'
			},
			{
				id: 'invites',
				label: 'Friend invites',
				href: resolve('/invites'),
				mode: 'invites',
				match: exactly('/invites'),
				keywords: ['relay', 'hosting', 'friends'],
				adminOnly: true,
				badge: 'invites'
			}
		]
	},
	{
		label: 'People',
		pages: [
			{
				id: 'players',
				label: 'Players',
				href: resolve('/players'),
				mode: 'plain',
				match: (routeId) => routeId.startsWith('/players'),
				keywords: ['accounts', 'users', 'roles', 'file']
			},
			{
				id: 'moderation',
				label: 'Moderation',
				href: resolve('/moderation'),
				mode: 'plain',
				match: exactly('/moderation'),
				keywords: ['reports', 'mutes', 'warnings', 'sanctions', 'inbox'],
				badge: 'moderation'
			},
			{
				id: 'staff',
				label: 'Staff and rights',
				href: resolve('/staff'),
				mode: 'plain',
				match: exactly('/staff'),
				keywords: ['admins', 'moderators', 'hosts', 'roles', 'rights'],
				adminOnly: true
			}
		]
	},
	{
		label: 'The hub',
		pages: [
			{
				id: 'machine',
				label: 'Machine',
				href: resolve('/machine'),
				mode: 'hub',
				match: exactly('/machine'),
				keywords: ['vps', 'memory', 'disk', 'containers', 'logs', 'backups'],
				adminOnly: true
			},
			{
				id: 'releases',
				label: 'Releases',
				href: resolve('/releases'),
				mode: 'hub',
				match: exactly('/releases'),
				keywords: ['deploy', 'update', 'roll back', 'ci', 'versions'],
				adminOnly: true,
				badge: 'releases'
			},
			{
				id: 'performance',
				label: 'Performance',
				href: resolve('/performance'),
				mode: 'perf',
				match: (routeId) => routeId.startsWith('/performance'),
				keywords: ['telemetry', 'fps', 'hitches', 'lag', 'gpu', 'ticks', 'frames'],
				adminOnly: true,
				badge: 'performance'
			},
			{
				id: 'log',
				label: 'Log',
				href: resolve('/log'),
				mode: 'hub',
				match: exactly('/log'),
				// a moderator reads their own actions (the hub gives them only those)
				keywords: ['audit', 'history']
			}
		]
	}
];

/** The groups as `admin` sees them: a moderator's have fewer pages. */
export function navFor(admin: boolean): NavGroup[] {
	return NAV.map((group) => ({
		...group,
		pages: group.pages.filter((page) => admin || !page.adminOnly)
	})).filter((group) => group.pages.length > 0);
}
