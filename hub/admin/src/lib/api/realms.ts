// The Realms page's calls: the hosted worlds (GET /v1/admin/realms, admins only).

import { request } from './client.ts';

export type RealmState = 'stopped' | 'starting' | 'running' | 'stopping' | 'failed' | 'archived';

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

export const realmsApi = {
	realms: (state?: string) => request<{ realms: RealmItem[] }>('GET', '/realms', undefined, { state }),
	startRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/start`),
	stopRealm: (id: string) => request<void>('POST', `/realms/${encodeURIComponent(id)}/stop`),
	archiveRealm: (id: string) => request<void>('DELETE', `/realms/${encodeURIComponent(id)}`)
};
