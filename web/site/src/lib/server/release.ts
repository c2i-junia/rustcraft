// The newest version of the game, read from its release notes (`docs/releases/<version>.md`,
// written by `cargo xtask release`) when the site is built.

const files = import.meta.glob('../../../../../docs/releases/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

export interface Release {
	version: string;
	/** `YYYY-MM-DD`, or '' when the notes do not say. */
	date: string;
	/** The first paragraph of the notes, after the line of the date. */
	summary: string;
}

const parts = (version: string) => version.split('.').map((n) => Number.parseInt(n, 10) || 0);

function newer(a: string, b: string): number {
	const [x, y] = [parts(a), parts(b)];
	for (let i = 0; i < Math.max(x.length, y.length); i++) {
		const d = (x[i] ?? 0) - (y[i] ?? 0);
		if (d) return d;
	}
	return 0;
}

function parse(version: string, text: string): Release {
	const paragraphs = text
		.split(/\n\s*\n/)
		.map((p) => p.trim())
		.filter((p) => p && !p.startsWith('#'));
	const dated = paragraphs.findIndex((p) => /^Released on \d{4}-\d{2}-\d{2}/.test(p));
	const date = dated >= 0 ? (paragraphs[dated].match(/\d{4}-\d{2}-\d{2}/)?.[0] ?? '') : '';
	const summary = (paragraphs[dated + 1] ?? '').replace(/\s+/g, ' ').replace(/\*\*|`/g, '');
	return { version, date, summary };
}

const versions = Object.entries(files)
	.map(([path, text]) => ({ version: path.split('/').pop()!.replace(/\.md$/, ''), text }))
	.filter(({ version }) => /^\d+(\.\d+)+$/.test(version))
	.sort((a, b) => newer(b.version, a.version));

export const latest: Release | null = versions[0] ? parse(versions[0].version, versions[0].text) : null;

/** `12 December 2026`. */
export function longDate(date: string): string {
	if (!date) return '';
	return new Date(`${date}T12:00:00Z`).toLocaleDateString('en-GB', {
		day: 'numeric',
		month: 'long',
		year: 'numeric',
		timeZone: 'UTC'
	});
}
