// The Log page's calls: the audit log (GET /v1/admin/audit). An admin reads it all; a moderator
// reads their own actions only, whatever actor they ask for.

import { request } from './client.ts';

/** Where the Log files an action, as the hub's `audit::ACTIONS` says. */
export type Area =
	| 'official'
	| 'realms'
	| 'invites'
	| 'players'
	| 'moderation'
	| 'staff'
	| 'machine'
	| 'performance';

export interface AuditItem {
	id: number;
	at: number;
	actor: string;
	action: string;
	account_id: string | null;
	username: string | null;
	details: Record<string, unknown>;
	/** Null for an action this hub does not know (written by another version). */
	area?: Area | null;
}

export interface AuditPage {
	entries: AuditItem[];
	next_before: number | null;
	/** The rows the filters match, on every page. */
	matching: number;
	/** Every row the session may read. */
	total: number;
}

export const logApi = {
	audit: (query: {
		account?: string;
		action?: string;
		actor?: string;
		area?: Area;
		before?: number;
		limit?: number;
	}) => request<AuditPage>('GET', '/audit', undefined, query),
	/** The actions of the log, and its actors, the latest to act first. */
	auditFacets: () => request<{ actions: string[]; actors: string[] }>('GET', '/audit/facets')
};
