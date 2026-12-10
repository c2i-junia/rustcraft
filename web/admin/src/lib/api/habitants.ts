// The Habitants page's calls: the settings and the habitants each server of the network runs
// now (GET /v1/admin/habitants, admins and moderators), and the settings changed
// (PUT /v1/admin/habitants/settings, admins only). See docs/reference/architecture/habitants.md.

import { request } from './client.ts';

export interface RunningHabitant {
	persona: number;
	name: string;
	/** `tryhard`, `chill`, `newcomer`, `competitor`, `joker`, `explorer`, `grump` or `quiet`. */
	archetype: string;
	level: number;
	realm: string;
	/** `lobby`, `game`, or `gone` for a realm stopped since its last report. */
	kind: string;
	game: string | null;
	/** Since when its server runs it, in Unix seconds. */
	since: number;
	/** The friend requests it got, which wait forever. */
	friend_requests: number;
}

export interface HabitantsPage {
	enabled: boolean;
	population_factor: number;
	population_factor_bounds: [number, number];
	population: number;
	/** The personas no server runs, since an account has their name. */
	held_by_accounts: string[];
	friend_requests: number;
	running: RunningHabitant[];
}

export interface HabitantsSettings {
	enabled: boolean;
	population_factor: number;
}

export const habitantsApi = {
	habitants: () => request<HabitantsPage>('GET', '/habitants'),
	setSettings: (settings: HabitantsSettings) => request<HabitantsPage>('PUT', '/habitants/settings', settings)
};
