// The Performance pages' calls (GET /v1/admin/telemetry/*): what the games with "Send
// performance data" on, and the servers of the hub, sent. Times are unix seconds, durations of a
// frame or a tick milliseconds, `t` seconds since a session began.

import { request } from './api/client.ts';

export interface Figures {
	hours: number;
	/** The typical frame, in ms: FPS = 1000 / it. */
	frame_p50: number;
	frame_p95: number;
	under30_share: number;
	hitches_per_min: number;
}

export interface DayFigures extends Figures {
	day: string;
	sessions: number;
	players: number;
}

export interface Change {
	metric: 'frame_p95' | 'under30_share' | 'hitches_per_min';
	before: number;
	after: number;
	/** 0.25 is 25 % worse. */
	worse: number;
}

export interface CommitFigures extends Figures {
	commit: string;
	first_day: string;
	last_day: string;
	regression: { against: string; changes: Change[] } | null;
}

export interface Overview {
	days: number;
	totals: Figures & { sessions: number; players: number };
	by_day: DayFigures[];
	by_commit: CommitFigures[];
}

export interface SessionItem {
	id: string;
	installation: string;
	player: string | null;
	kind: string;
	game: string | null;
	realm_id: string | null;
	gpu: string;
	os: string;
	build_commit: string;
	build_dirty: boolean;
	build_profile: string;
	started_at: number;
	last_at: number;
	ended: boolean;
	seconds: number;
	hitches: number;
	marks: number;
	snapshots: number;
	frame_p50: number | null;
	under30_share: number | null;
}

export interface SessionList {
	days: number;
	sessions: SessionItem[];
	limit: number;
	facets: { gpus: string[]; commits: string[]; kinds: string[]; players: string[] };
}

export interface TelemetryEvent {
	t: number;
	kind: string;
	ms: number | null;
	culprit: string | null;
	detail: Record<string, unknown>;
}

export interface SessionDetail extends Omit<SessionItem, 'snapshots'> {
	header: {
		kind: string;
		realm_id: string | null;
		realm_name: string | null;
		game: string | null;
		account_id: string | null;
		build_version: string;
		os: string;
		cpu: string;
		cores: number;
		ram_mib: number;
		driver: string;
		backend: string;
		display: { width: number; height: number; refresh_hz: number | null; scale: number } | null;
		settings: Record<string, string>;
	};
	series: {
		t: number[];
		frames: number[];
		frame_p50: number[];
		frame_p95: number[];
		frame_p99: number[];
		frame_max: number[];
		main_p95: number[];
		render: (number | null)[];
		gpu: (number | null)[];
		hitches: number[];
		chunks: number[];
		backlog: number[];
		rss_mib: number[];
		tick_p50: (number | null)[];
		tick_max: (number | null)[];
	};
	states: { state: string; from: number; to: number }[];
	events: TelemetryEvent[];
	minutes: number[];
	snapshots: { id: string; t: number; reason: string; bytes: number }[];
	servers: { id: string; t: number[]; tick_p50: number[]; tick_max: number[]; slow_ticks: number[] }[];
}

export interface Measure {
	name: string;
	place: string | null;
	total_ms: number;
	runs: number;
	max_ms: number;
}

export interface Minute {
	t: number;
	systems: Measure[];
	zones: Measure[];
	passes: Measure[];
	messages: [string, number][];
}

export interface Culprit {
	culprit: string;
	/** `system`, `zone`, `render` or `unknown`. */
	by: string;
	name: string | null;
	hitches: number;
	players: number;
	sessions: number;
	lost_ms: number;
	median_ms: number;
	max_ms: number;
	gpus: string[];
	first_commit: string;
	first_at: number;
	last_at: number;
	worst: { session: string; t: number; ms: number }[];
	snapshots: string[];
}

export interface MachineItem {
	gpu: string;
	os: string;
	backend: string;
	cpus: string[];
	drivers: string[];
	players: number;
	sessions: number;
	hours: number;
	frame_p50: number;
	frame_p95: number;
	under30_share: number;
	hitches_per_min: number;
	cores: number;
	ram_mib: number;
	behind: boolean;
}

export interface ServerItem {
	id: string;
	realm_id: string;
	realm_name: string | null;
	realm_kind: string | null;
	game: string | null;
	build_commit: string;
	cpu: string;
	started_at: number;
	last_at: number;
	ended: boolean;
	tick_p50: number | null;
	tick_p95: number | null;
	tick_max: number | null;
	slow_ticks: number;
	players: number;
	hours: number;
}

export interface WorkItem {
	name: string;
	ticks?: number;
	sessions?: number;
	runs?: number;
	total_ms: number;
	max_ms: number;
}

export interface ServerList {
	days: number;
	servers: ServerItem[];
	slow_work: WorkItem[];
	mods: WorkItem[];
}

export interface ServerDetail extends ServerItem {
	series: {
		t: number[];
		tick_p50: number[];
		tick_p95: number[];
		tick_max: number[];
		busy: number[];
		slow_ticks: number[];
		players: number[];
		mobs: number[];
		generation_queue: number[];
		read_s: number[];
	};
	slow_ticks_list: { t: number; ms: number; work: [string, number][] }[];
	slow_work: WorkItem[];
	mods: WorkItem[];
	work: WorkItem[];
}

export interface TelemetryToken {
	id: string;
	name: string;
	created_by: string | null;
	created_at: number;
	last_used: number | null;
}

export const telemetryApi = {
	overview: (days: number) => request<Overview>('GET', '/telemetry/overview', undefined, { days }),
	sessions: (query: { days: number; player?: string; gpu?: string; commit?: string; kind?: string }) =>
		request<SessionList>('GET', '/telemetry/sessions', undefined, query),
	session: (id: string) => request<SessionDetail>('GET', `/telemetry/sessions/${encodeURIComponent(id)}`),
	minute: (id: string, at: number) =>
		request<Minute>('GET', `/telemetry/sessions/${encodeURIComponent(id)}/minute`, undefined, { at }),
	culprits: (days: number) =>
		request<{ days: number; budget_ms: number; culprits: Culprit[] }>(
			'GET',
			'/telemetry/culprits',
			undefined,
			{ days }
		),
	machines: (days: number) =>
		request<{ days: number; machines: MachineItem[] }>('GET', '/telemetry/machines', undefined, { days }),
	servers: (days: number) => request<ServerList>('GET', '/telemetry/servers', undefined, { days }),
	server: (id: string) => request<ServerDetail>('GET', `/telemetry/servers/${encodeURIComponent(id)}`),
	tokens: () => request<{ tokens: TelemetryToken[] }>('GET', '/telemetry/tokens'),
	createToken: (name: string) =>
		request<TelemetryToken & { token: string }>('POST', '/telemetry/tokens', { name }),
	revokeToken: (id: string) => request<void>('DELETE', `/telemetry/tokens/${encodeURIComponent(id)}`)
};

/** The periods a page looks back over, in days. */
export const PERIODS = [
	{ value: '1', label: 'Last 24 hours' },
	{ value: '7', label: 'Last 7 days' },
	{ value: '14', label: 'Last 14 days' },
	{ value: '30', label: 'Last 30 days' },
	{ value: '90', label: 'Last 90 days' }
];

/** The period of the page's `?days=`, 14 by default. */
export function daysOf(search: { get(name: string): string | null }): number {
	const days = Number(search.get('days'));
	return PERIODS.some((p) => Number(p.value) === days) ? days : 14;
}

/** The perf viewer's page of a snapshot, which it reads from the hub. */
export function viewerHref(snapshot: string): string {
	return `/admin/perf-viewer/?url=${encodeURIComponent(`/v1/admin/telemetry/snapshots/${snapshot}`)}`;
}

/** 97 FPS, from a frame in ms. */
export function fps(frameMs: number | null | undefined): string {
	if (!frameMs || !Number.isFinite(frameMs)) return '—';
	return `${Math.round(1000 / frameMs)}`;
}

export function ms(value: number | null | undefined, digits = 1): string {
	if (value === null || value === undefined || !Number.isFinite(value)) return '—';
	return value >= 100 ? `${Math.round(value)}` : value.toFixed(digits);
}

export function percent(share: number | null | undefined): string {
	if (share === null || share === undefined || !Number.isFinite(share)) return '—';
	const value = share * 100;
	if (value > 0 && value < 0.1) return '<0.1 %';
	return `${value < 10 ? value.toFixed(1) : Math.round(value)} %`;
}

export function hours(value: number): string {
	if (value < 1) return `${Math.round(value * 60)} min`;
	return `${value < 10 ? value.toFixed(1) : Math.round(value)} h`;
}

/** 12 min, 1 h 05: the length of a session. */
export function span(seconds: number): string {
	const minutes = Math.round(seconds / 60);
	if (minutes < 60) return `${minutes} min`;
	return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

/** 4:05, a time within a session. */
export function clock(t: number): string {
	const whole = Math.max(0, Math.round(t));
	const hours = Math.floor(whole / 3600);
	const minutes = Math.floor((whole % 3600) / 60);
	const seconds = String(whole % 60).padStart(2, '0');
	return hours > 0 ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}

/** The short name of a system or zone: its last path segments, its generics cut. */
export function shortName(name: string): string {
	const plain = name.replace(/<.*>/g, '');
	const parts = plain.split('::');
	return parts.length > 2 ? parts.slice(-2).join('::') : plain;
}

const METRICS: Record<Change['metric'], string> = {
	frame_p95: 'frame p95',
	under30_share: 'time under 30 FPS',
	hitches_per_min: 'hitches / min'
};

/** "hitches / min +116 %". */
export function changeText(change: Change): string {
	return `${METRICS[change.metric]} +${Math.round(change.worse * 100)} %`;
}

/** What made a hitch, in words: "system", "zone", "render" or "unknown". */
export function culpritLabel(by: string): string {
	return by === 'render' ? 'render thread' : by;
}

export function plainKind(kind: string): string {
	return kind.replaceAll('_', ' ');
}
