// The Realms page's calls, admins only: the hosted worlds with their counts and the capacity
// (GET /v1/admin/realms), one world (GET /v1/admin/realms/<id>), and their actions, audited.

import { request } from './client.ts';

export type RealmState = 'stopped' | 'starting' | 'running' | 'stopping' | 'failed' | 'archived';

/** A hosted world, as an account's file lists it. */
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

/** A hosted world on the Realms page. */
export interface AdminRealm extends RealmItem {
	/** The owner and the members. */
	member_count: number;
	/** The size of its world on the disk; none without the probe, or before its first start. */
	disk: number | null;
}

/** The worlds by state; `all` is all but the archived ones. */
export type RealmCounts = Record<RealmState | 'all', number>;

export interface RealmCapacity {
	/** The worlds that hold a slot, of `--max-running`. */
	slots: { used: number; max: number };
	/** From the machine's probe; none without it. */
	memory: {
		running: { id: string; name: string; bytes: number }[];
		/** The mean of `running` times the slots; none when no world runs. */
		if_all_ran: number | null;
		available: number | null;
		total: number | null;
	} | null;
	files: {
		/** The volumes of the worlds not archived, and their size. */
		worlds: number;
		bytes: number;
		/** The archives left on the disk, which the agent's daily purge removes after its
		 * `archive_days` (30 by default). */
		archives: number;
		archive_bytes: number;
		oldest_archive_at: number | null;
	} | null;
}

export interface RealmPage {
	realms: AdminRealm[];
	counts: RealmCounts;
	capacity: RealmCapacity;
}

export interface RealmMember {
	id: string;
	username: string;
	role: 'owner' | 'operator' | 'member';
}

export interface RealmDay {
	/** `YYYY-MM-DD`, UTC. */
	day: string;
	/** The time played in the runs started that day. */
	played_secs: number;
	starts: number;
	failures: number;
}

export interface RealmRun {
	at: number;
	/** Who started it; none for the hub, or an account since deleted. */
	by: string | null;
	running_at: number | null;
	ended_at: number | null;
	/** How it ended: none while it runs. */
	outcome: 'stopped' | 'idle' | 'failed' | 'archived' | null;
	reason: string | null;
	peak_players: number;
}

export interface RealmDetail extends AdminRealm {
	settings: { seed?: number; world_type?: string; game_mode?: string; difficulty?: string };
	/** The owner first, then the operators and the members. Read-only here. */
	members: RealmMember[];
	in_now: { id: string; username: string; since: number | null }[];
	/** When a running world without players saves and stops by itself (Unix seconds). */
	stops_at: number | null;
	idle_timeout_secs: number;
	memory: number | null;
	protocol: number | null;
	archived_at: number | null;
	last_start: RealmRun | null;
	week: { days: RealmDay[]; played_secs: number; starts: number; failures: number };
}

export const realmsApi = {
	realms: (state?: string) => request<RealmPage>('GET', '/realms', undefined, { state }),
	realm: (id: string) => request<RealmDetail>('GET', `/realms/${encodeURIComponent(id)}`),
	startRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/start`),
	stopRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/stop`),
	archiveRealm: (id: string) => request<void>('DELETE', `/realms/${encodeURIComponent(id)}`)
};
