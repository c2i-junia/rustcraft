// Dates written out, the same on the server and in the browser: `11 December 2026`.
const MONTHS = [
	'January',
	'February',
	'March',
	'April',
	'May',
	'June',
	'July',
	'August',
	'September',
	'October',
	'November',
	'December'
];

/** `2026-12-11` as `11 December 2026`, or `11 Dec 2026` when short. */
export function longDate(date: string, short = false): string {
	const [y, m, d] = date.split('-').map(Number);
	if (!y || !m || !d) return date;
	const month = MONTHS[m - 1];
	return `${d} ${short ? month.slice(0, 3) : month} ${y}`;
}
