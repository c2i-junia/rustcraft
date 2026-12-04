// The Players pages' calls: the accounts, a player's file, roles, quotas, passwords, sessions
// and suspensions (GET /v1/admin/accounts…).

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
}

export interface AccountItem {
	id: string;
	username: string;
	status: Status;
	status_reason: string | null;
	roles: Role[];
	realm_quota: number;
	created_at: number;
}

export interface SessionItem {
	id: string;
	kind: SessionKind;
	device_name: string | null;
	created_at: number;
	last_used_at: number;
	expires_at: number;
}

export interface AccountDetail extends AccountItem {
	deleted_at: number | null;
	/** The 100 most recently used live sessions at most; `sessions_total` counts them all. */
	sessions: SessionItem[];
	sessions_total: number;
	active_certificates: number;
	realms: RealmItem[];
	audit: AuditItem[];
}

export const playersApi = {
	accounts: (query: { q?: string; status?: string; role?: string; offset?: number; limit?: number }) =>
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
	suspend: (id: string, reason: string) =>
		request<void>('POST', `/accounts/${encodeURIComponent(id)}/suspend`, { reason }),
	unsuspend: (id: string) => request<void>('POST', `/accounts/${encodeURIComponent(id)}/unsuspend`),
	resetPassword: (id: string) =>
		request<{ password: string }>('POST', `/accounts/${encodeURIComponent(id)}/reset-password`),
	endSessions: (id: string) =>
		request<void>('DELETE', `/accounts/${encodeURIComponent(id)}/sessions`),
	file: (id: string) => request<PlayerFile>('GET', `/accounts/${encodeURIComponent(id)}/file`)
};
