// The Map's own calls besides the pulse: who is where now (GET /v1/admin/presence), the players
// over time (GET /v1/admin/metrics) and the lines of the day (GET /v1/admin/today). A moderator
// reads them all, without the friend invites (null or absent).

import { request } from './client.ts';

export type PresenceMode = 'official' | 'realm' | 'invite_host' | 'invite_guest';

export interface PresencePlayer {
	account_id: string;
	username: string;
	mode: PresenceMode;
	/** `Lobby`, `Arena, playing`, `Realm Castle`, `Inviting 2 friends`, `Friend of tob`. */
	place: string;
	/** Unix seconds; null in its first seconds. */
	since: number | null;
	realm_id: string | null;
	kind: 'lobby' | 'game' | null;
	game: string | null;
	phase: 'waiting' | 'playing' | 'ending' | null;
	host_id: string | null;
}

export interface PresenceRealm {
	realm_id: string;
	name: string;
	owner_id: string;
	owner: string;
	players: number;
	running_since: number;
}

export interface Presence {
	at: number;
	/** By mode, then by name. */
	players: PresencePlayer[];
	realms: PresenceRealm[];
	/** The invitations are null for a moderator, and `total` leaves them out. */
	totals: {
		official: number;
		realm: number;
		invite_host: number | null;
		invite_guest: number | null;
		total: number;
	};
}

export interface MetricsPoint {
	at: number;
	players: number;
}

export interface Metrics {
	range: '24h' | '7d' | '30d';
	step_secs: number;
	points: MetricsPoint[];
	peak: { players: number; at: number } | null;
}

export interface TodayLine {
	at: number;
	kind: string;
	text: string;
	/** A path of this admin (`/realms`), when one tells more. */
	href: string | null;
}

export const mapApi = {
	presence: () => request<Presence>('GET', '/presence'),
	metrics: (range: '24h' | '7d' | '30d' = '24h') =>
		request<Metrics>('GET', '/metrics', undefined, { range }),
	today: () => request<{ since: number; lines: TodayLine[] }>('GET', '/today')
};
