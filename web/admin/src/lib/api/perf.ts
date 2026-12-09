// What the other pages read of the performance telemetry, admins only (GET
// /v1/admin/telemetry/health, /ticks, /players/<account>): the health of the build for the Map
// and the sidebar, the tick of each world that runs for Official server and Realms, a player's
// game for their file. The Performance pages themselves read `#lib/telemetry.ts`.

import { request } from './client.ts';

/** A figure that got worse against the commit before. */
export interface PerfChange {
	metric: 'frame_p95' | 'under30_share' | 'hitches_per_min';
	before: number;
	after: number;
	/** How much worse, as a fraction: 0.26 is 26 % worse. */
	worse: number;
}

/** What the telemetry says of a commit. */
export interface Verdict {
	/** `no_data`: nobody played it; `too_early`: under half an hour; `worse`; `ok`. */
	state: 'no_data' | 'too_early' | 'worse' | 'ok';
	/** The commit as the telemetry writes it. */
	commit: string | null;
	hours: number;
	against: string | null;
	changes: PerfChange[];
}

export interface PerfHealth {
	days: number;
	/** None without play in the week. */
	week: { hours: number; fps: number; under30_share: number } | null;
	/** The build the hub runs when it was played enough, else the latest played enough. */
	build:
		| (Verdict & {
				running: boolean;
				/** Where most of its hitches come from, when it is worse. */
				cause: { culprit: string; name: string; gpus: number; of_gpus: number } | null;
		  })
		| null;
	/** The cap of the snapshots' volume, in bytes. */
	snapshot_budget: number;
}

/** The tick of a world that runs, over its server's last `minutes`. */
export interface WorldTick {
	realm_id: string;
	/** For `/performance/servers/<id>`. */
	server_id: string;
	tick_p95: number;
	slow_ticks: number;
}

export interface PlayerGame {
	/** Whether the account has sessions of telemetry; nothing else when not. */
	sends: boolean;
	since: number | null;
	/** The latest first. */
	machines: { gpu: string; os: string; ram_mib: number; sessions: number }[];
	days: number;
	fps: number | null;
	under30_share: number | null;
	sessions: number;
	sessions_total: number;
	username: string;
}

/** Above this a tick is slow: the server runs 20 ticks a second. */
export const TICK_BUDGET_MS = 50;

export const perfApi = {
	health: () => request<PerfHealth>('GET', '/telemetry/health'),
	ticks: () => request<{ minutes: number; realms: WorldTick[] }>('GET', '/telemetry/ticks'),
	player: (account: string) =>
		request<PlayerGame>('GET', `/telemetry/players/${encodeURIComponent(account)}`)
};

/** "frame p95", "time under 30 FPS", "hitches a minute". */
export const METRIC_LABEL: Record<PerfChange['metric'], string> = {
	frame_p95: 'frame p95',
	under30_share: 'time under 30 FPS',
	hitches_per_min: 'hitches a minute'
};

/** The gravest change of a verdict: "p95 +26 %". */
export function worstChange(changes: PerfChange[]): string | null {
	const worst = [...changes].sort((a, b) => b.worse - a.worse)[0];
	if (!worst) return null;
	const short = { frame_p95: 'p95', under30_share: 'under 30', hitches_per_min: 'hitches' }[worst.metric];
	return `${short} +${Math.round(worst.worse * 100)} %`;
}

/** The short form of a commit. */
export function shortCommit(sha: string): string {
	return /^[0-9a-f]{8,}$/i.test(sha) ? sha.slice(0, 7) : sha;
}
