// The state of the codebase, read by the browser from `/codebase.json`: written every 2 minutes
// on the official machine by `tools/dev/codebase_stats.py` from a mirror of the repository
// (deploy/systemd/rustcraft-codebase.sh). The site is prerendered, so nothing is read at build
// time: a failed or malformed answer gives `null`.

export const CODEBASE_URL = '/codebase.json';
const TIMEOUT_MS = 8000;

export interface Sized {
	name: string;
	files: number;
	lines: number;
}

export interface Language extends Sized {
	kind: 'code' | 'data' | 'docs';
}

export interface Area extends Sized {
	code: number;
}

export interface Window {
	commits: number;
	added: number;
	removed: number;
	/** The same, in the files of code only (absent from a JSON written before them). */
	code_added?: number;
	code_removed?: number;
	authors: number;
}

export interface Day {
	date: string;
	commits: number;
	added: number;
	removed: number;
	lines: number;
	code: number;
}

export interface Hour {
	hour: string;
	commits: number;
	added: number;
	removed: number;
}

export interface Commit {
	sha: string;
	time: number;
	author: string;
	title: string;
	added: number;
	removed: number;
}

export interface Codebase {
	version: 1;
	generated_at: string;
	timezone: string;
	repository: string;
	head: { sha: string; title: string; time: string | null; author: string };
	totals: {
		files: number;
		lines: number;
		code: number;
		data: number;
		docs: number;
		commits: number;
		contributors: number;
		first_commit: string | null;
	};
	languages: Language[];
	areas: Area[];
	windows: { '24h': Window; '7d': Window; '30d': Window };
	daily: Day[];
	hourly: Hour[];
	kinds_30d: Record<string, number>;
	authors: { name: string; commits: number; commits_30d: number }[];
	recent: Commit[];
}

export async function fetchCodebase(url = CODEBASE_URL): Promise<Codebase | null> {
	const abort = new AbortController();
	const timer = setTimeout(() => abort.abort(), TIMEOUT_MS);
	try {
		const response = await fetch(url, { signal: abort.signal, cache: 'no-cache' });
		if (!response.ok) return null;
		const value = await response.json();
		return isCodebase(value) ? value : null;
	} catch {
		return null;
	} finally {
		clearTimeout(timer);
	}
}

/** The shape the page relies on; the script is ours, so a light check is enough. */
function isCodebase(value: unknown): value is Codebase {
	if (typeof value !== 'object' || value === null) return false;
	const v = value as Record<string, unknown>;
	return (
		v.version === 1 &&
		typeof v.totals === 'object' &&
		typeof v.windows === 'object' &&
		Array.isArray(v.daily) &&
		Array.isArray(v.hourly) &&
		Array.isArray(v.languages) &&
		Array.isArray(v.areas) &&
		Array.isArray(v.recent)
	);
}

/** `883 004`: thin spaces between thousands. */
export function num(n: number): string {
	return Math.round(n)
		.toString()
		.replace(/\B(?=(\d{3})+(?!\d))/g, ' ');
}

/** As `num`, with a whole space between thousands: the digits of the display font have no
 * thin space, and the one of the fallback is too narrow to read between them. */
export function big(n: number): string {
	return num(n).replace(/\u202f/g, '\u00a0');
}

/** `883k`, `1.2M`. */
export function short(n: number): string {
	const a = Math.abs(n);
	if (a >= 1e6) return `${(n / 1e6).toFixed(a >= 1e7 ? 0 : 1)}M`;
	if (a >= 1e3) return `${(n / 1e3).toFixed(a >= 1e4 ? 0 : 1)}k`;
	return `${n}`;
}

/** `3 min ago`, `5 h ago`, `2 d ago`. */
export function ago(seconds: number): string {
	if (seconds < 60) return 'just now';
	if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
	if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ago`;
	return `${Math.floor(seconds / 86400)} d ago`;
}
