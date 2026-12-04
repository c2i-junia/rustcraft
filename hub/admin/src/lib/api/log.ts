// The Log page's calls: the audit log (GET /v1/admin/audit, admins only).

import { request } from './client.ts';

export interface AuditItem {
	id: number;
	at: number;
	actor: string;
	action: string;
	account_id: string | null;
	username: string | null;
	details: Record<string, unknown>;
}

export const logApi = {
	audit: (query: { account?: string; action?: string; actor?: string; before?: number; limit?: number }) =>
		request<{ entries: AuditItem[]; next_before: number | null }>('GET', '/audit', undefined, query),
	/** The actions of the log, and its actors, the latest to act first. */
	auditFacets: () => request<{ actions: string[]; actors: string[] }>('GET', '/audit/facets')
};
