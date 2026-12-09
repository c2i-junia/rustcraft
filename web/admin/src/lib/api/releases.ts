// The Releases page's calls (GET /v1/admin/releases, admins only): from the code on main to
// what the players run, the deployments of the hub, and Deploy and Roll back.

import type { Verdict } from './perf.ts';
import { request } from './client.ts';
import type { UpdateStatus } from './pulse.ts';
import type { WorkflowRun } from './machine.ts';

export interface MainCommit {
	sha: string;
	title: string;
	url: string;
	/** RFC 3339, as GitHub writes it. */
	date: string | null;
}

export interface RequestedBy {
	/** `admin:<username>`, or `self` from the game. */
	actor: string;
	account_id: string | null;
	username: string | null;
}

export type StepName =
	| 'fetching'
	| 'saving_worlds'
	| 'building'
	| 'restarting'
	| 'rolling_back'
	| 'checking';

export interface DeploymentStep {
	step: StepName | string;
	started_at: number;
	finished_at: number | null;
	duration_s: number | null;
}

export type DeploymentResult =
	| 'in_progress'
	| 'stalled'
	| 'running'
	| 'replaced'
	| 'up_to_date'
	| 'went_back'
	| 'failed';

export interface Deployment {
	id: string;
	kind: 'update' | 'rollback';
	requested_by: RequestedBy | null;
	from: string | null;
	to: string | null;
	from_protocol: number | null;
	to_protocol: number | null;
	started_at: number | null;
	finished_at: number | null;
	duration_s: number | null;
	result: DeploymentResult;
	failed_step: string | null;
	error: string | null;
	steps: DeploymentStep[];
}

export interface GameProtocol {
	/** Null: a game that does not tell (older than the header, or a session not used since
	 * it was opened). */
	protocol: number | null;
	accounts: number;
	last_seen_at: number;
	current: boolean;
}

export interface ReleasesPage {
	chain: {
		main: MainCommit | null;
		ci: {
			state: 'failure' | 'running' | 'success' | 'other' | null;
			sha: string | null;
			total: number;
			failing: number;
			running: number;
			url: string | null;
		};
		hub: {
			commit: string;
			protocol: number;
			up_since: number | null;
			behind: number | null;
			compare_url: string | null;
			deployed_at: number | null;
			deployed_by: RequestedBy | null;
		};
		/** `older`: on a protocol below the hub's; `unknown`: a game that does not tell, neither
		 * current nor older. */
		games: {
			active: number;
			current: number;
			older: number;
			unknown: number;
			older_last_seen_at: number | null;
		};
	};
	actions: {
		/** Whether the hub has an update folder: else it can neither deploy nor roll back. */
		updates: boolean;
		busy: boolean;
		update: UpdateStatus | null;
		/** The commit of the running images. */
		built: string | null;
		/** The commit Roll back goes back to. */
		previous: string | null;
	};
	/** The 20 latest, the latest first. */
	deployments: Deployment[];
	workflows: WorkflowRun[];
	/** What the performance telemetry says of the commit each deployment brought, by the id of
	 * the deployment, against the commit played before it. */
	performance: Record<string, Verdict>;
	protocols: { hub: number; servers: number; games: GameProtocol[] };
}

/** The word typed to confirm a rollback, as the hub checks it. */
export const ROLLBACK_WORD = 'rollback';

export const releasesApi = {
	releases: () => request<ReleasesPage>('GET', '/releases'),
	deploy: () => request<{ id: string }>('POST', '/releases/deploy'),
	rollback: (confirm: string) => request<{ id: string }>('POST', '/releases/rollback', { confirm })
};

/** What each step of the updater does, as the game says it too. */
export const STEP_LABEL: Record<string, string> = {
	fetching: 'Getting the latest code',
	saving_worlds: 'Saving the worlds',
	building: 'Building the images',
	restarting: 'Restarting the hub',
	rolling_back: 'Going back to the previous version',
	checking: 'Checking that it answers'
};

export function stepLabel(step: string | null | undefined): string {
	if (!step) return '';
	return STEP_LABEL[step] ?? step.replaceAll('_', ' ');
}

/** The first 7 characters of a commit; anything else as it is. */
export function short(sha: string | null | undefined): string {
	if (!sha) return '—';
	return /^[0-9a-f]{7,}$/i.test(sha) ? sha.slice(0, 7) : sha;
}

/** Whether two commits, short or long, are the same. */
export function sameCommit(a: string | null | undefined, b: string | null | undefined): boolean {
	if (!a || !b) return false;
	const [x, y] = [a.toLowerCase(), b.toLowerCase()];
	return x.startsWith(y) || y.startsWith(x);
}

/** 8 s, 9 min 40, 1 h 05 min. */
export function took(seconds: number | null | undefined): string {
	if (seconds === null || seconds === undefined) return '—';
	if (seconds < 60) return `${seconds} s`;
	const minutes = Math.floor(seconds / 60);
	if (minutes < 60) return `${minutes} min ${String(seconds % 60).padStart(2, '0')}`;
	return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')} min`;
}

/** Who asked: the admin's name, or the game. */
export function byWhom(by: RequestedBy | null): string {
	if (!by) return 'by hand';
	if (by.username) return by.username;
	if (by.actor === 'self') return 'from the game';
	return by.actor.replace(/^(admin|moderator):/, '');
}
