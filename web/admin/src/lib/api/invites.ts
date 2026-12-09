// The Friend invites page's calls (admins only): the relay's invites open now, its totals, its
// limits and its refusals (GET /v1/admin/invites), its limits changed (PUT
// /v1/admin/invites/limits) and an invite ended (POST /v1/admin/invites/{host}/end). An invite is
// told by its host and when it opened: the hub never gives its code.

import { request } from './client.ts';

export interface InviteFriend {
	account_id: string;
	username: string;
	invited_at: number;
	/** None while the friend has not come. */
	arrived_at: number | null;
}

export interface InviteItem {
	host_id: string;
	host: string;
	opened_at: number;
	heard_at: number | null;
	/** Bytes per second, both ways, over the last 10 s. */
	rate: number;
	bytes: number;
	throttled: number;
	friends: InviteFriend[];
}

export interface RelayLimits {
	paused: boolean;
	max_sessions: number;
	max_guests: number;
	rate_kib: number;
	idle_secs: number;
}

export interface LimitsView {
	current: RelayLimits;
	defaults: RelayLimits;
	bounds: {
		max_sessions: [number, number];
		max_guests: [number, number];
		rate_kib: [number, number];
		idle_secs: [number, number];
	};
	updated_by: string | null;
	updated_at: number | null;
}

export interface InviteWeek {
	days: number;
	invites: number;
	friends: number;
	median_secs: number | null;
	bytes: number;
	/** `YYYY-MM-DD`, the oldest first. */
	by_day: { day: string; invites: number }[];
}

export interface InvitesPage {
	enabled: boolean;
	address: string | null;
	started_at: number;
	tiles: {
		open: number;
		max_sessions: number;
		rate_now: number;
		relayed_today: number;
		peak_today: { rate: number; at: number } | null;
		hosts: number;
		friends: number;
	};
	invites: InviteItem[];
	week: InviteWeek;
	limits: LimitsView;
	refused: {
		since: number;
		unknown_code: number;
		rate_limited: number;
		session_full: number;
		relay_full: number;
		paused: number;
	};
	relayed_since_start: number;
	opened_since_start: number;
}

export const invitesApi = {
	invites: () => request<InvitesPage>('GET', '/invites'),
	setLimits: (limits: RelayLimits) => request<LimitsView>('PUT', '/invites/limits', limits),
	end: (host: string) => request<{ ended: boolean }>('POST', `/invites/${encodeURIComponent(host)}/end`)
};

/** Bytes in binary units, as the relay's limits are: `1.3 GiB`, `512 KiB`. */
export function binary(count: number): string {
	const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
	let value = count;
	let unit = 0;
	while (value >= 1024 && unit < units.length - 1) {
		value /= 1024;
		unit++;
	}
	return `${value >= 10 || unit === 0 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`;
}

/** A rate in MiB/s with two decimals: `0.42`. */
export function mibPerSecond(bytesPerSecond: number): string {
	return (bytesPerSecond / (1024 * 1024)).toFixed(2);
}

/** A limit of KiB/s as people read it: `1 MiB/s`, `512 KiB/s`. */
export function rateLimit(kib: number): string {
	return kib % 1024 === 0 ? `${kib / 1024} MiB/s` : `${kib} KiB/s`;
}
