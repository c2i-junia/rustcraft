// The Players pages' calls: the summary of the page, the accounts, who is where now, a player's
// file, roles, quotas, passwords, sessions and suspensions (GET /v1/admin/accounts…).

import { request } from './client.ts';
import type { AuditItem } from './log.ts';
import type { MuteItem, ReportItem } from './moderation.ts';
import type { RealmItem } from './realms.ts';

export type Status = 'active' | 'suspended' | 'deleted';
export type Role = 'admin' | 'host' | 'moderator';
export type SessionKind = 'game' | 'admin_web';

export interface AccountRef {
	id: string;
	username: string;
}

export interface WarningItem {
	id: number;
	reason: string;
	warned_by: string;
	created_at: number;
	/** When a server showed it to the player; none until then. */
	delivered_at: number | null;
}

export interface TimelineItem {
	at: number;
	kind: 'audit' | 'report_received' | 'report_sent';
	/** The actor of an audit row; the other player of a report. */
	actor: string;
	action: string | null;
	details: Record<string, unknown>;
}

/** Where players play. */
export type PresenceMode = 'official' | 'realm' | 'invite_host' | 'invite_guest';

/** A player online now (GET /v1/admin/presence): a moderator gets no `invite_*` one. */
export interface Present {
	account_id: string;
	username: string;
	mode: PresenceMode;
	/** "Lobby", "Arena, playing", "Realm Castle", "Inviting 2 friends", "Friend of tob". */
	place: string;
	/** Since when it is in this mode (Unix seconds). */
	since: number | null;
	realm_id: string | null;
}

/** The players by mode; the invites are none for a moderator. */
export interface ModeTotals {
	official: number;
	realm: number;
	invite_host: number | null;
	invite_guest: number | null;
	total: number;
}

export interface Presence {
	at: number;
	players: Present[];
	totals: ModeTotals;
}

/** GET /v1/admin/players/summary: the tiles and the right column of the Players page. */
export interface PlayersSummary {
	/** Every account, the deleted ones included. */
	accounts: { total: number; new_week: number; suspended: number; deleted: number };
	online: ModeTotals;
	reports: { open: number; players: number; latest_at: number | null };
	/** Among the games used in the last `seen_days`: older than `current`, and too old to tell
	 * (not counted as old). */
	versions: { current: number; old: number; unknown: number; seen_days: number };
	filters: { all: number; online: number; staff: number; muted: number; suspended: number };
	staff: {
		admins: string[];
		moderators: string[];
		hosts: number;
		realms_used: number;
		realms_quota: number;
	};
	/** The last 24 hours; `limited_now` is now: the hub keeps no history of refusals. */
	door: { signups: number; failed_logins: number; limited_now: number };
}

export interface PlayerFile {
	profile: {
		level: number;
		xp: number;
		/** The Workshop calls them shards. */
		coins: number;
		played: number;
		wins: number;
		nights_played: number;
		nights_won: number;
		trophies: string[];
		cosmetics: string[];
		/** What it wears, by kind. */
		looks: Partial<Record<'trail' | 'aura' | 'feather' | 'title', string>>;
		/** Its group now, the leader first. */
		party: { id: string; username: string; leader: boolean }[];
	};
	mute: MuteItem | null;
	warnings: WarningItem[];
	reports_received: ReportItem[];
	reports_sent: ReportItem[];
	/** Newest first. */
	timeline: TimelineItem[];
	/** Where they are now; none when offline. */
	now: Present | null;
	/** Seconds by mode over `days`, never with whom; the invites are none for a moderator. */
	time: {
		days: number;
		official: number;
		realm: number;
		invite_host: number | null;
		invite_guest: number | null;
	};
	/** The hosted worlds they are a member of (not the owner). */
	member_of: { id: string; name: string; owner: string; role: 'member' | 'operator'; state: string }[];
	access: { failed_logins_24h: number; certificate_expires_at: number | null };
}

/** The game an account last played with, as it tells the hub. */
export interface GameItem {
	/** Its `PROTOCOL_ID`; none for a game too old to tell. */
	protocol: number | null;
	commit: string | null;
	/** Whether it speaks the hub's protocol. */
	current: boolean;
	seen_at: number;
}

export interface AccountItem {
	id: string;
	username: string;
	status: Status;
	status_reason: string | null;
	roles: Role[];
	realm_quota: number;
	/** The hosted worlds it owns, archived ones not counted. */
	realms_owned: number;
	/** Muted on the official network now. */
	muted: boolean;
	created_at: number;
	/** The game of its game session used last; none when it has none. */
	game: GameItem | null;
}

export interface SessionItem {
	id: string;
	kind: SessionKind;
	device_name: string | null;
	created_at: number;
	last_used_at: number;
	expires_at: number;
	/** The `PROTOCOL_ID` of the game that used it last. */
	game_protocol?: number | null;
}

/** A player of a friends list, and since when: friends, asked or blocked. */
export interface FriendItem {
	id: string;
	username: string;
	since: number;
}

/** The friends side of an account. */
export interface AccountFriends {
	/** Active accounts only, as its game shows them. */
	friends: number;
	requests_sent: number;
	requests_received: number;
	blocked: number;
	/** The accounts that blocked it, suspended ones included. */
	blocked_by: number;
	settings: { accept_requests: boolean; appear_offline: boolean };
	/** The players by name, the 200 first of each: none for a moderator. */
	lists: {
		/** By name. */
		friends: FriendItem[];
		/** Newest first. */
		requests_sent: FriendItem[];
		requests_received: FriendItem[];
		/** By name. */
		blocked: FriendItem[];
	} | null;
}

export interface AccountDetail extends AccountItem {
	deleted_at: number | null;
	/** The 100 most recently used live sessions at most; `sessions_total` counts them all. */
	sessions: SessionItem[];
	sessions_total: number;
	active_certificates: number;
	realms: RealmItem[];
	audit: AuditItem[];
	friends: AccountFriends;
}

export const playersApi = {
	summary: () => request<PlayersSummary>('GET', '/players/summary'),
	presence: () => request<Presence>('GET', '/presence'),
	/** The online first, then the newest; `show` is `online`, `staff` or `muted`. */
	accounts: (query: {
		q?: string;
		status?: string;
		role?: string;
		show?: string;
		offset?: number;
		limit?: number;
	}) =>
		request<{ total: number; accounts: AccountItem[] }>('GET', '/accounts', undefined, query),
	account: (id: string) => request<AccountDetail>('GET', `/accounts/${encodeURIComponent(id)}`),
	grant: (id: string, role: Role, realmQuota?: number) =>
		request<void>(
			'PUT',
			`/accounts/${encodeURIComponent(id)}/roles/${role}`,
			realmQuota === undefined ? {} : { realm_quota: realmQuota }
		),
	revoke: (id: string, role: Role) =>
		request<void>('DELETE', `/accounts/${encodeURIComponent(id)}/roles/${role}`),
	setQuota: (id: string, realmQuota: number) =>
		request<void>('PUT', `/accounts/${encodeURIComponent(id)}/quota`, { realm_quota: realmQuota }),
	/** With `resolve`, the open reports about the account are dismissed too. */
	suspend: (id: string, reason: string, resolve = false) =>
		request<void>('POST', `/accounts/${encodeURIComponent(id)}/suspend`, {
			reason,
			resolve: resolve || undefined
		}),
	unsuspend: (id: string) => request<void>('POST', `/accounts/${encodeURIComponent(id)}/unsuspend`),
	resetPassword: (id: string) =>
		request<{ password: string }>('POST', `/accounts/${encodeURIComponent(id)}/reset-password`),
	endSessions: (id: string) =>
		request<void>('DELETE', `/accounts/${encodeURIComponent(id)}/sessions`),
	file: (id: string) => request<PlayerFile>('GET', `/accounts/${encodeURIComponent(id)}/file`)
};
