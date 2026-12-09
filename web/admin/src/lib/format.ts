// Times from the hub are unix seconds. Every date and time of the admin is written here, in
// English and on 24 hours, whatever the browser's locale: "20:31", "Tue 21:15", "26 Nov",
// "26 Nov 2025". No other file formats a time itself.

/** en-GB writes "26 Nov", "Tue" and, with h23, "20:31": never AM or PM. */
const LOCALE = 'en-GB';
const HOURS = { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' } as const;

const clockFormat = new Intl.DateTimeFormat(LOCALE, HOURS);
const secondsFormat = new Intl.DateTimeFormat(LOCALE, { ...HOURS, second: '2-digit' });
const weekdayClock = new Intl.DateTimeFormat(LOCALE, { weekday: 'short', ...HOURS });
const dayMonth = new Intl.DateTimeFormat(LOCALE, { day: 'numeric', month: 'short' });
const dayMonthYear = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	year: 'numeric'
});
const monthYearFormat = new Intl.DateTimeFormat(LOCALE, { month: 'short', year: 'numeric' });
const fullFormat = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'short',
	day: 'numeric',
	month: 'short',
	year: 'numeric',
	...HOURS
});
const weekdayUtc = new Intl.DateTimeFormat(LOCALE, { weekday: 'short', timeZone: 'UTC' });
const shortDayUtc = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'short',
	day: 'numeric',
	month: 'short',
	timeZone: 'UTC'
});
const dayMonthUtcFormat = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	timeZone: 'UTC'
});
const relative = new Intl.RelativeTimeFormat('en', { numeric: 'auto', style: 'short' });

const units: [Intl.RelativeTimeFormatUnit, number][] = [
	['year', 365 * 24 * 3600],
	['month', 30 * 24 * 3600],
	['week', 7 * 24 * 3600],
	['day', 24 * 3600],
	['hour', 3600],
	['minute', 60]
];

const date = (seconds: number) => new Date(seconds * 1000);

/** "20:31". */
export function clock(seconds: number): string {
	return clockFormat.format(date(seconds));
}

/** "20:31:07", for the lines of a chat. */
export function clockSeconds(milliseconds: number): string {
	return secondsFormat.format(new Date(milliseconds));
}

/** A moment as a list shows it: "20:31" today, "Tue 21:15" within the week, then "26 Nov", or
 * "26 Nov 2025" in another year. */
export function when(seconds: number, now = Date.now() / 1000): string {
	const at = date(seconds);
	const today = date(now);
	if (at.toDateString() === today.toDateString()) return clockFormat.format(at);
	if (Math.abs(now - seconds) < 6 * 24 * 3600) return weekdayClock.format(at).replace(',', '');
	if (at.getFullYear() === today.getFullYear()) return dayMonth.format(at);
	return dayMonthYear.format(at);
}

/** "26 Nov 2026". */
export function day(seconds: number): string {
	return dayMonthYear.format(date(seconds));
}

/** "Nov 2026". */
export function monthYear(seconds: number): string {
	return monthYearFormat.format(date(seconds));
}

/** "Tue 26 Nov 2026, 20:31": in full, for a tooltip or an exact time. */
export function fullTime(seconds: number): string {
	return fullFormat.format(date(seconds)).replace(/^(\w+),/, '$1');
}

/** "Tue", for a day written YYYY-MM-DD (UTC). */
export function weekday(isoDay: string): string {
	return weekdayUtc.format(new Date(`${isoDay}T12:00:00Z`));
}

/** "Mon 7 Dec", for a day written YYYY-MM-DD (UTC). */
export function shortDay(isoDay: string): string {
	return shortDayUtc.format(new Date(`${isoDay}T12:00:00Z`)).replace(',', '');
}

/** "26 Nov", for a midnight UTC in unix seconds (the days of the performance charts). */
export function dayMonthUtc(seconds: number): string {
	return dayMonthUtcFormat.format(date(seconds));
}

/** "26 Nov", for a day written YYYY-MM-DD (UTC). */
export function isoDayShort(isoDay: string): string {
	return dayMonthUtcFormat.format(new Date(`${isoDay}T12:00:00Z`));
}

/** Today (UTC) as YYYY-MM-DD. */
export function todayUtc(): string {
	return new Date().toISOString().slice(0, 10);
}

export function isoTime(seconds: number): string {
	return new Date(seconds * 1000).toISOString();
}

/** "3 hr. ago", "in 5 min.", "now". */
export function sinceNow(seconds: number, now = Date.now() / 1000): string {
	const delta = seconds - now;
	for (const [unit, size] of units) {
		if (Math.abs(delta) >= size) return relative.format(Math.round(delta / size), unit);
	}
	return 'just now';
}

/** "in 12 minutes", for a wait in seconds. */
export function waitFor(seconds: number): string {
	if (seconds < 60) return `${seconds} second${seconds === 1 ? '' : 's'}`;
	const minutes = Math.ceil(seconds / 60);
	return `${minutes} minute${minutes === 1 ? '' : 's'}`;
}

/** The details of an audit row as short "key: value" pairs, without the admin's id, nor the diff
 * of a publication, which the log shows apart. */
export function detailPairs(details: Record<string, unknown>): [string, string][] {
	return Object.entries(details)
		.filter(([key]) => key !== 'admin_id' && key !== 'diff')
		.map(([key, value]) => [
			key.replaceAll('_', ' '),
			typeof value === 'string' ? value : JSON.stringify(value)
		]);
}

export function plural(count: number, one: string, many = `${one}s`): string {
	return `${count} ${count === 1 ? one : many}`;
}

/** Where a report was sent from: the lobby, or a game by its id. */
export function place(where: string | null): string {
	if (where === null) return '—';
	return where === 'lobby' ? 'Lobby' : `Game “${where}”`;
}
