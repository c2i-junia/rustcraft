// The Moderation page's calls: the reports, the inbox of open cases, mutes and warnings
// (GET /v1/admin/moderation/…, /v1/admin/network/reports and /mutes). A moderator may use them.

import { request } from './client.ts';
import type { AccountRef, Status } from './players.ts';

export interface ReportItem {
	id: number;
	reporter: AccountRef;
	reported: AccountRef;
	reported_muted: boolean;
	realm_id: string | null;
	/** `lobby` or the game's id, while the realm exists. */
	place: string | null;
	reason: string;
	created_at: number;
	resolved_at: number | null;
	resolved_by: string | null;
	/** Whether its server joined the last lines of its chat. */
	has_chat: boolean;
}

export interface MuteItem {
	account: AccountRef;
	reason: string | null;
	muted_by: string;
	created_at: number;
	/** None: until unmuted. */
	expires_at: number | null;
}

export interface ChatLine {
	author: string;
	text: string;
	/** Unix milliseconds. */
	at_ms: number;
}

/** The open reports about one player. */
export interface Case {
	reported: AccountRef;
	status: Status;
	severity: 'high' | 'medium' | 'low';
	/** The players who reported it, each once. */
	reporters: number;
	/** Its reports of the last 7 days, open or not. */
	week: number;
	latest_at: number;
	mute: MuteItem | null;
	/** Newest first. */
	reports: ReportItem[];
}

/** How long a mute lasts, in hours; null until unmuted. */
export type MuteHours = 1 | 24 | 168 | null;

export const moderationApi = {
	reports: (all = false) =>
		request<{ reports: ReportItem[] }>('GET', '/network/reports', undefined, {
			all: all ? 'true' : undefined
		}),
	resolveReport: (id: number) => request<void>('POST', `/network/reports/${id}/resolve`),
	mutes: () => request<{ mutes: MuteItem[] }>('GET', '/network/mutes'),
	/** `account` is an id or a username. With `resolve`, its open reports are dismissed too. */
	mute: (account: string, reason: string, hours: MuteHours = null, resolve = false) =>
		request<void>('PUT', `/network/mutes/${encodeURIComponent(account)}`, {
			reason: reason || undefined,
			hours: hours ?? undefined,
			resolve: resolve || undefined
		}),
	unmute: (account: string) => request<void>('DELETE', `/network/mutes/${encodeURIComponent(account)}`),
	inbox: () => request<{ cases: Case[]; mutes: MuteItem[] }>('GET', '/moderation/inbox'),
	reportChat: (id: number) =>
		request<{ chat: ChatLine[] }>('GET', `/moderation/reports/${id}/chat`),
	warn: (account: string, reason: string, resolve = false) =>
		request<{ id: number }>('POST', `/moderation/players/${encodeURIComponent(account)}/warn`, {
			reason,
			resolve: resolve || undefined
		}),
	/** Dismisses every open report about the account. */
	dismissReports: (account: string) =>
		request<{ resolved: number }>(
			'POST',
			`/moderation/players/${encodeURIComponent(account)}/resolve`
		)
};
