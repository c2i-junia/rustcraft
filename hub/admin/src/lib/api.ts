// The hub's admin API, under /v1/admin on the same origin. The session is an HttpOnly cookie
// the page never sees: every request goes with credentials 'same-origin' and the header the
// hub asks for, and nothing is ever stored by the page.

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { page } from '$app/state';
import { ask } from './confirm.ts';
import { temporary } from './temporary.svelte.ts';

export type Status = 'active' | 'suspended' | 'deleted';
export type Role = 'admin' | 'host' | 'moderator';
export type RealmState = 'stopped' | 'starting' | 'running' | 'stopping' | 'failed' | 'archived';
export type SessionKind = 'game' | 'admin_web';

export interface Me {
	id: string;
	username: string;
	/** A moderator reads the Pulse and the official server, and deals with the players. */
	role: 'admin' | 'moderator';
}

export interface Overview {
	accounts: Record<Status, number>;
	admins: number;
	hosts: number;
	sessions: Record<SessionKind, number>;
	signups: { last_24h: number; last_7d: number };
	failed_logins_24h: number;
	/** The hosted worlds, by state. */
	realms: Record<RealmState, number>;
	/** Hosted worlds holding a slot, of `max_running`. */
	running: number;
	max_running: number;
	/** Realms of the official network holding a slot, of `network_max_running`. */
	network_running: number;
	network_max_running: number;
}

export type LobbyState = 'asleep' | 'starting' | 'open';
export type Severity = 'critical' | 'warning' | 'notice';

export interface Commit {
	sha: string;
	title: string;
	url: string;
}

export interface CiRun {
	state: 'success' | 'failure' | 'running' | 'other';
	/** The workflows of the state, comma-separated. */
	name: string;
	sha: string;
	url: string;
}

export interface UpdateStatus {
	state: 'idle' | 'running' | 'done' | 'failed' | 'unknown';
	id?: string;
	step?: string;
	started_at?: number;
	finished_at?: number;
	from?: string;
	to?: string;
	error?: string;
	log: string[];
}

export interface Attention {
	severity: Severity;
	kind: string;
	title: string;
	detail: string | null;
	/** A path of this admin (`/worlds?state=failed`) or a page elsewhere (`https://…`). */
	href: string;
	action: string;
}

export interface FeedItem {
	id: number;
	at: number;
	kind: 'record' | 'night' | 'peak' | string;
	text: string;
	data: Record<string, unknown>;
}

export interface Pulse {
	hub: {
		/** The commit the hub was built from, or `unknown`. */
		commit: string;
		main: Commit | null;
		behind: number | null;
		compare_url: string | null;
		ci: CiRun | null;
		update: UpdateStatus | null;
	};
	network: {
		lobby: LobbyState;
		slots_used: number;
		slots: number;
		players: number;
		peak_today: number;
		games: number;
		failed: number;
	};
	worlds: {
		running: number;
		starting: number;
		failed: number;
		slots_used: number;
		max_running: number;
	};
	/** The gravest first. */
	attention: Attention[];
	/** Newest first. */
	feed: FeedItem[];
}

export type NetworkKind = 'lobby' | 'game';
export type NetworkPhase = 'waiting' | 'playing' | 'ending';

export interface InstanceItem {
	id: string;
	kind: NetworkKind;
	/** The game of a game instance: floor, course, arena… */
	game: string | null;
	state: RealmState;
	phase: NetworkPhase | null;
	slot: number | null;
	port: number | null;
	players: number;
	failed_reason: string | null;
	state_changed_at: number;
}

export interface AccountRef {
	id: string;
	username: string;
}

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

/** How long a mute lasts, in hours; null until unmuted. */
export type MuteHours = 1 | 24 | 168 | null;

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

export interface RealmItem {
	id: string;
	name: string;
	owner: { id: string; username: string };
	state: RealmState;
	slot: number | null;
	port: number | null;
	players: number;
	last_played_at: number | null;
	failed_reason: string | null;
	created_at: number;
	state_changed_at: number;
}

export interface AuditItem {
	id: number;
	at: number;
	actor: string;
	action: string;
	account_id: string | null;
	username: string | null;
	details: Record<string, unknown>;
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

/** What is wrong with a field: `games[2].max_players`, or `` for the whole. */
export interface Problem {
	field: string;
	message: string;
}

/** An error the hub answered with, or a failed request. */
export class ApiError extends Error {
	constructor(
		readonly status: number,
		readonly code: string,
		message: string,
		/** Seconds to wait, from Retry-After on a 429. */
		readonly retryAfter: number | null = null,
		/** What is wrong with each field of a refused configuration. */
		readonly problems: Problem[] = []
	) {
		super(message);
	}
}

const REQUEST_TIMEOUT_MS = 30_000;

/** A request that got no answer: timed out, or the hub could not be reached. */
function failed(error: unknown): ApiError {
	if (error instanceof DOMException && (error.name === 'TimeoutError' || error.name === 'AbortError'))
		return new ApiError(0, 'timeout', 'The hub did not answer within 30 seconds. Try again.');
	return new ApiError(0, 'network', 'The hub cannot be reached. Check your connection.');
}

type Query = Record<string, string | number | null | undefined>;

export async function request<T>(
	method: string,
	path: string,
	body?: unknown,
	query?: Query
): Promise<T> {
	let url = `/v1/admin${path}`;
	if (query) {
		const params = new URLSearchParams();
		for (const [key, value] of Object.entries(query)) {
			if (value !== null && value !== undefined && value !== '') params.set(key, String(value));
		}
		const search = params.toString();
		if (search) url += `?${search}`;
	}
	const headers: Record<string, string> = { 'X-Rustcraft-Admin': '1', Accept: 'application/json' };
	if (body !== undefined) headers['Content-Type'] = 'application/json';

	// Every request ends, answered or not: a pending action (a reset holds navigation) must not
	// wait forever on a hub that hangs.
	const signal = AbortSignal.timeout(REQUEST_TIMEOUT_MS);
	let response: Response;
	try {
		response = await fetch(url, {
			method,
			credentials: 'same-origin',
			cache: 'no-store',
			headers,
			body: body === undefined ? undefined : JSON.stringify(body),
			signal
		});
	} catch (error) {
		throw failed(error);
	}

	if (response.ok) {
		if (response.status === 204 || response.status === 202) return undefined as T;
		let text: string;
		try {
			text = await response.text();
		} catch (error) {
			throw failed(error);
		}
		return (text ? JSON.parse(text) : undefined) as T;
	}

	let code = 'internal';
	let message = `The hub answered ${response.status}.`;
	let problems: Problem[] = [];
	try {
		const error = (await response.json()) as { error?: string; message?: string; problems?: Problem[] };
		if (error.error) code = error.error;
		if (error.message) message = error.message;
		if (Array.isArray(error.problems)) problems = error.problems;
	} catch {
		// Not the hub's JSON: keep the status.
	}
	const retry = Number(response.headers.get('Retry-After'));
	const failure = new ApiError(
		response.status,
		code,
		message,
		Number.isFinite(retry) && retry > 0 ? retry : null,
		problems
	);
	if (response.status === 401 && code === 'unauthorized') toLogin();
	throw failure;
}

/** Back to the login page, which comes back here after. The session is gone, so nothing of it
 * stays: no pending reset holds the way, no question stays open, no temporary password is left. */
export function toLogin() {
	temporary.resetting = false;
	temporary.value = null;
	ask.controller.close();
	const login = resolve('/login');
	if (page.url.pathname === login) return;
	const back = page.url.pathname + page.url.search;
	goto(`${login}?next=${encodeURIComponent(back)}`, { replace: true });
}

export const api = {
	login: (username: string, password: string) =>
		request<{ username: string }>('POST', '/session', { username, password }),
	logout: () => request<void>('DELETE', '/session'),
	me: () => request<Me>('GET', '/me'),
	overview: () => request<Overview>('GET', '/overview'),
	pulse: () => request<Pulse>('GET', '/pulse'),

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

	realms: (state?: string) => request<{ realms: RealmItem[] }>('GET', '/realms', undefined, { state }),
	startRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/start`),
	stopRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/stop`),
	archiveRealm: (id: string) => request<void>('DELETE', `/realms/${encodeURIComponent(id)}`),

	network: (all = false) =>
		request<{ instances: InstanceItem[]; running: number; max_running: number }>(
			'GET',
			'/network',
			undefined,
			{ all: all ? 'true' : undefined }
		),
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
		),
	file: (id: string) => request<PlayerFile>('GET', `/accounts/${encodeURIComponent(id)}/file`),

	audit: (query: { account?: string; action?: string; actor?: string; before?: number; limit?: number }) =>
		request<{ entries: AuditItem[]; next_before: number | null }>('GET', '/audit', undefined, query),
	/** The actions of the log, and its actors, the latest to act first. */
	auditFacets: () => request<{ actions: string[]; actors: string[] }>('GET', '/audit/facets')
};

/** The message to show for a failed call. */
export function messageOf(error: unknown): string {
	if (error instanceof ApiError) return error.message;
	if (error instanceof Error) return error.message;
	return 'Something went wrong.';
}
