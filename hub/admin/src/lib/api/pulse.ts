// The Map's calls: the pulse of every brick (GET /v1/admin/pulse), and the overview of the
// accounts and worlds (GET /v1/admin/overview, admins only).

import { request } from './client.ts';
import type { SessionKind, Status } from './players.ts';
import type { RealmState } from './realms.ts';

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
	/** For an admin only (null for a moderator); `machine` null without the probe. */
	machine: {
		memory_used: number | null;
		memory_total: number | null;
		/** 0 to 1. */
		disk_used: number | null;
		last_backup: number | null;
		backups_kept: number;
	} | null;
	accounts: { accounts: number; sessions: number } | null;
	relay: {
		enabled: boolean;
		address: string | null;
		open: number;
		max_sessions: number;
		friends: number;
		/** Bytes a second. */
		rate: number;
	} | null;
}

export const pulseApi = {
	overview: () => request<Overview>('GET', '/overview'),
	pulse: () => request<Pulse>('GET', '/pulse')
};
