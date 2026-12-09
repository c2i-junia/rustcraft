// The Staff and rights page's calls (admins only): who holds each role, the realm creators and
// the sessions of this admin (GET /v1/admin/staff), and ending one of those sessions (DELETE
// /v1/admin/sessions/{id}). Giving and taking back a role and the quota are the accounts' calls
// (`api.grant`, `api.revoke`, `api.setQuota`).

import { request } from './client.ts';
import type { AccountRef } from './players.ts';

export interface Holder {
	account: AccountRef;
	granted_at: number;
	/** `admin:<name>`, `admin-cli`; null when the log has nothing. */
	granted_by: string | null;
}

export interface Creator {
	account: AccountRef;
	realms: { id: string; name: string; state: string }[];
	used: number;
	quota: number;
	since: number;
}

export interface AdminWebSession {
	id: string;
	account: AccountRef;
	role: 'admin' | 'moderator';
	created_at: number;
	last_used_at: number;
	expires_at: number;
	/** The session of this page. */
	current: boolean;
}

export interface StaffPage {
	roles: { admin: Holder[]; moderator: Holder[]; host: Holder[] };
	creators: Creator[];
	totals: { realms: number; allowed: number; max_running: number };
	sessions: AdminWebSession[];
}

/** The most realms a quota allows (the hub's cap). */
export const MAX_QUOTA = 100;

export const staffApi = {
	staff: () => request<StaffPage>('GET', '/staff'),
	endSession: (id: string) => request<void>('DELETE', `/sessions/${encodeURIComponent(id)}`)
};
