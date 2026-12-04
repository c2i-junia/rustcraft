// The Official server page's own calls: its instances (GET /v1/admin/network), the lobby, when
// the network sleeps, the season and the whim, the games and the versioned configuration of the network (GET /v1/admin/network/*).

import { request } from './client.ts';
import type { RealmState } from './realms.ts';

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

export type LobbyCardState = 'asleep' | 'starting' | 'open' | 'stopping' | 'failed';
export type SeasonPhase = 'upcoming' | 'running' | 'over';

export interface Rewards {
	participation?: number;
	win?: number;
	finish?: number;
	best_time?: number;
	score?: number;
	score_cap?: number;
}

export const REWARDS: { key: keyof Rewards; label: string; hint: string }[] = [
	{ key: 'participation', label: 'Taking part', hint: 'every player of a round' },
	{ key: 'win', label: 'Win', hint: 'each winner' },
	{ key: 'finish', label: 'Finish', hint: 'each player who finished' },
	{ key: 'best_time', label: 'Best time', hint: 'the shortest time of the round' },
	{ key: 'score', label: 'Per point', hint: 'each point of a positive score' },
	{ key: 'score_cap', label: 'Score cap', hint: 'the most coins of the score' }
];

/** A game as the configuration writes it. */
export interface GameConfig {
	id: string;
	name: string;
	enabled: boolean;
	min_players: number;
	max_players: number;
	rewards: Rewards;
}

export interface SeasonConfig {
	number: number;
	/** Its first Monday, YYYY-MM-DD. */
	start: string;
}

export interface WhimWeek {
	week: string;
	whim: string;
}

/** The configuration of the network, as `network.toml` writes it. */
export interface NetworkConfig {
	games: GameConfig[];
	seasons: SeasonConfig[];
	whims?: WhimWeek[];
}

export interface GameItem extends GameConfig {
	rewards: Rewards;
	rounds_week: number;
	players: number;
	instances: number;
	/** The average wait for a round over 7 days, in seconds; none without one. */
	avg_wait_secs: number | null;
	waits_week: number;
}

/** A game instance that waits for players. */
export interface WaitingInstance {
	instance: string;
	game: string;
	name: string;
	players: number;
	min_players: number;
	/** When its first player was placed. */
	since: number | null;
}

export interface QueueNow {
	waiting: WaitingInstance[];
	longest_today: { game: string; secs: number; at: number } | null;
}

export interface WhimItem {
	id: string;
	name: string;
	text: string;
	games: string[];
}

export interface SleepView {
	idle_seconds: number;
	ending_grace_seconds: number;
	default_idle_seconds: number;
	default_ending_grace_seconds: number;
	idle_bounds: [number, number];
	ending_grace_bounds: [number, number];
}

export interface NetworkOverview {
	lobby: {
		state: LobbyCardState;
		since: number | null;
		players: number;
		lobbies: number;
		failed_reason: string | null;
		idle_stopped_after: number | null;
		/** `admin:<name>` who woke the lobby open or starting; none when a player did. */
		woken_by: string | null;
		/** `admin:<name>` who put the lobby asleep to sleep; none when it slept by itself. */
		slept_by: string | null;
	};
	players: number;
	/** The most players on the network today (UTC). */
	peak_today: number;
	queue: QueueNow;
	slots_used: number;
	slots: number;
	sleep: SleepView;
	season: {
		number: number | null;
		phase: SeasonPhase | null;
		week: number;
		weeks: number;
		days: number;
		schedule: {
			week: number;
			monday: string;
			featured: { id: string; name: string } | null;
			current: boolean;
		}[];
		seasons: { number: number; start: string; end: string; phase: SeasonPhase }[];
		next_start: string;
	};
	whim: {
		week: string;
		current: WhimItem | null;
		turn: WhimItem;
		forced: boolean;
		options: WhimItem[];
	};
	games: GameItem[];
	config: { version: number; author: string; note: string; published_at: number; draft: boolean };
}

export interface DiffLine {
	op: ' ' | '+' | '-';
	text: string;
}

export interface Hunk {
	place: string | null;
	lines: DiffLine[];
}

export interface ConfigVersion {
	version: number;
	author: string;
	note: string;
	created_at: number;
	config: NetworkConfig;
	toml: string;
}

export interface ConfigDraft {
	base_version: number;
	author: string;
	updated_at: number;
	config: NetworkConfig;
	toml: string;
	diff: Hunk[];
	/** A version was published since the draft was made. */
	stale: boolean;
}

export interface ConfigPage {
	current: ConfigVersion;
	draft: ConfigDraft | null;
	history: { version: number; author: string; note: string; created_at: number }[];
	whims: string[];
}

export type AnnouncementState = 'scheduled' | 'running' | 'over';

export interface AnnouncementItem {
	id: number;
	text: string;
	starts_at: number;
	/** None: until an admin stops it. */
	ends_at: number | null;
	state: AnnouncementState;
	created_by: string;
	created_at: number;
	stopped_by: string | null;
}

export type RecordValue =
	| { kind: 'time'; value: number }
	| { kind: 'score'; value: number }
	| { kind: 'wins'; value: number };

export interface HallRecord {
	game: string;
	holder: { account: string; name: string; skin?: string };
	value: RecordValue;
}

export interface Economy {
	/** The last 14 days of UTC, today the last. */
	days: { day: string; coins: number }[];
	circulation: number;
	holders: number;
	bought: number;
	spent: number;
	top: { cosmetic: string; kind: string | null; bought: number; coins: number }[];
}

export const networkApi = {
	/** The lobby and game instances, running ones only unless `all`. */
	instances: (all = false) =>
		request<{
			instances: InstanceItem[];
			running: number;
			max_running: number;
			/** Bytes of each instance's container, by id: an admin's, with the probe. */
			memory: Record<string, number>;
		}>(
			'GET',
			'/network',
			undefined,
			{ all: all ? 'true' : undefined }
		),
	overview: () => request<NetworkOverview>('GET', '/network/overview'),
	wake: () => request<{ started: boolean; realm_id: string | null }>('POST', '/network/lobby/wake'),
	/** Stops the lobby now; with players in it only when `force`. */
	sleepLobby: (force: boolean) =>
		request<{ stopped: number; players: number }>('POST', '/network/lobby/sleep', { force }),
	setSleep: (idle_seconds: number, ending_grace_seconds: number) =>
		request<SleepView>('PUT', '/network/settings', { idle_seconds, ending_grace_seconds }),
	setEnabled: (game: string, enabled: boolean) =>
		request<ConfigVersion>('PUT', `/network/games/${encodeURIComponent(game)}/enabled`, { enabled }),
	/** A whim's id, `none`, or null for the whim of the week's turn. */
	setWhim: (whim: string | null) => request<ConfigVersion>('PUT', '/network/whim', { whim }),
	config: () => request<ConfigPage>('GET', '/network/config'),
	saveDraft: (config: NetworkConfig) => request<ConfigDraft>('PUT', '/network/config/draft', { config }),
	saveDraftToml: (toml: string) => request<ConfigDraft>('PUT', '/network/config/draft', { toml }),
	discardDraft: () => request<void>('DELETE', '/network/config/draft'),
	publish: (note: string) => request<ConfigVersion>('POST', '/network/config/publish', { note }),
	version: (version: number) =>
		request<ConfigVersion & { diff: Hunk[] }>('GET', `/network/config/versions/${version}`),
	restore: (version: number, note = '') =>
		request<ConfigVersion>('POST', `/network/config/versions/${version}/restore`, { note }),
	announcements: () => request<{ announcements: AnnouncementItem[] }>('GET', '/network/announcements'),
	/** Unix seconds; now and until stopped when left out. */
	announce: (text: string, starts_at?: number, ends_at?: number) =>
		request<AnnouncementItem>('POST', '/network/announcements', { text, starts_at, ends_at }),
	stopAnnouncement: (id: number) => request<void>('POST', `/network/announcements/${id}/stop`),
	hall: () => request<{ records: HallRecord[] }>('GET', '/network/hall'),
	removeRecord: (game: string, account: string, kind: 'time' | 'score') =>
		request<{ value: number; ghosts: number }>('POST', '/network/hall/remove', { game, account, kind }),
	economy: () => request<Economy>('GET', '/network/economy')
};

/** "10 min", "1 h 30 min", "45 s". */
export function duration(seconds: number): string {
	if (seconds < 60) return `${seconds} s`;
	const minutes = Math.round(seconds / 60);
	if (minutes < 60) return `${minutes} min`;
	const hours = Math.floor(minutes / 60);
	return minutes % 60 === 0 ? `${hours} h` : `${hours} h ${minutes % 60} min`;
}

/** "1:55", "0:40", a wait in minutes and seconds. */
export function minutesSeconds(seconds: number): string {
	const whole = Math.round(seconds);
	return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
}

/** "3 min 10", "45 s", "1 h 05". */
export function waitText(seconds: number): string {
	const whole = Math.round(seconds);
	if (whole < 60) return `${whole} s`;
	const minutes = Math.floor(whole / 60);
	if (minutes < 60) return `${minutes} min ${String(whole % 60).padStart(2, '0')}`;
	return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

/** "13:33", in the admin's time. */
export function clock(seconds: number): string {
	return new Date(seconds * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
}

/** "Mon 7 Dec", for a day written YYYY-MM-DD. */
export function shortDay(day: string): string {
	return new Date(`${day}T00:00:00Z`).toLocaleDateString(undefined, {
		weekday: 'short',
		day: 'numeric',
		month: 'short',
		timeZone: 'UTC'
	});
}

/** The coins of a game's rewards, short: "2 + 10 win". */
export function rewardText(rewards: Rewards): string {
	const parts: string[] = [];
	if (rewards.participation) parts.push(`${rewards.participation}`);
	if (rewards.win) parts.push(`${rewards.win} win`);
	if (rewards.finish) parts.push(`${rewards.finish} finish`);
	if (rewards.best_time) parts.push(`${rewards.best_time} best`);
	if (rewards.score) parts.push(`${rewards.score}/pt ≤ ${rewards.score_cap ?? 0}`);
	return parts.length ? parts.join(' + ') : '—';
}

/** The configuration the next draft starts from: the draft's, else the one in use, as a copy. */
export function draftBase(page: ConfigPage): NetworkConfig {
	return JSON.parse(JSON.stringify(page.draft?.config ?? page.current.config)) as NetworkConfig;
}

/** The hunks of a unified diff as the hub writes it in the log (`details.diff` of
 * `network_config_published`): `@@ place`, then each line after its sign. */
export function hunksOf(text: string): Hunk[] {
	const hunks: Hunk[] = [];
	for (const line of text.split('\n')) {
		if (line.startsWith('@@')) {
			const place = line.slice(2).trim();
			hunks.push({ place: place || null, lines: [] });
		} else if (line.length > 0) {
			const op = line.charAt(0) as DiffLine['op'];
			if (op !== '+' && op !== '-' && op !== ' ') continue;
			let hunk = hunks.at(-1);
			if (!hunk) {
				hunk = { place: null, lines: [] };
				hunks.push(hunk);
			}
			hunk.lines.push({ op, text: line.slice(1) });
		}
	}
	return hunks;
}
