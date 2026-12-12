// The notes of every version, read at build time from the pages `cargo xtask release` writes
// (docs/releases/*.md, docs/releases/archive/*.md), and the next version's, from the fragments of
// changelog.d/ (changelog.d/README.md). Never written here: only read and rendered.
import { Marked } from 'marked';

// The pages and the fragments, from the root of the repository (web/site/src/lib/server/../..).
const PAGES = import.meta.glob('../../../../../docs/releases/{,archive/}*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;
const FRAGMENTS = import.meta.glob('../../../../../changelog.d/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

/** The headings of the kinds, in the order a page lists them (tools/xtask/src/fragments.rs). */
const KINDS = { feature: 'New', fix: 'Fixes', balance: 'Balance', mods: 'Mods', perf: 'Performance' };
const KIND_ORDER: string[] = Object.values(KINDS);

export type Area = {
	/** Its heading, `Official network`; '' for the pages before the areas (one list). */
	title: string;
	slug: string;
	/** Its id in the page: `0.27-new-bedwars`. */
	id: string;
	count: number;
	html: string;
};
export type Section = { title: string; slug: string; id: string; count: number; areas: Area[] };
export type Release = {
	/** `0.27`, `0.27.1`, or `next` for the fragments not yet released. */
	version: string;
	/** `2026-12-11`; '' for the next version. */
	date: string;
	protocol: number | null;
	/** Whether the protocol changed: older games and servers cannot join. */
	protocolChanged: boolean;
	summary: string;
	sections: Section[];
	count: number;
};

const marked = new Marked({ gfm: true, async: false });
const render = (md: string) => marked.parse(md) as string;

export const slugify = (text: string) =>
	text
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-|-$/g, '');

/** Gives each entry of the outer list an id, `<prefix>-<n>`, so that one can be linked to. */
function anchorEntries(html: string, prefix: string): string {
	let depth = 0;
	let n = 0;
	return html.replace(/<(\/?)(ul|ol)\b[^>]*>|<li>/g, (tag, close: string, list: string) => {
		if (list) {
			depth += close ? -1 : 1;
			return tag;
		}
		if (depth !== 1) return tag;
		n += 1;
		return `<li id="${prefix}-${n}">`;
	});
}

const countEntries = (md: string) => md.split('\n').filter((line) => line.startsWith('- ')).length;

/** The sections of a page: a `##` per kind, a `###` per area under it, the lists. */
function parseSections(version: string, body: string): Section[] {
	const sections: Section[] = [];
	let section: Section | null = null;
	let areaTitle = '';
	let lines: string[] = [];

	const flush = () => {
		const md = lines.join('\n').trim();
		lines = [];
		if (!section || !md) return;
		const slug = areaTitle ? slugify(areaTitle) : 'all';
		const id = `${section.id}-${slug}`;
		const count = countEntries(md);
		section.areas.push({ title: areaTitle, slug, id, count, html: anchorEntries(render(md), id) });
		section.count += count;
	};

	for (const line of body.split('\n')) {
		if (line.startsWith('## ')) {
			flush();
			const title = line.slice(3).trim();
			const slug = slugify(title);
			section = { title, slug, id: `${version}-${slug}`, count: 0, areas: [] };
			sections.push(section);
			areaTitle = '';
		} else if (line.startsWith('### ')) {
			flush();
			areaTitle = line.slice(4).trim();
		} else {
			lines.push(line);
		}
	}
	flush();
	return sections;
}

/** A version's page: the title, the line of the date and the protocol, the summary, the sections. */
export function parseRelease(source: string): Release | null {
	const text = source.replace(/\r\n/g, '\n');
	const title = /^# Rustcraft (\S+)\s*$/m.exec(text);
	if (!title) return null;
	const version = title[1];
	const date = /Released on (\d{4}-\d{2}-\d{2})\./.exec(text)?.[1] ?? '';
	const protocolMatch = /Network protocol (\d+)(:)?/.exec(text);

	const firstSection = text.search(/^## /m);
	const head = text.slice(0, firstSection < 0 ? text.length : firstSection);
	const body = firstSection < 0 ? '' : text.slice(firstSection);
	// The paragraphs after the title and the line of the date are the summary.
	const summary = head
		.split(/\n\s*\n/)
		.map((p) => p.trim())
		.filter((p) => p && !p.startsWith('# ') && !p.startsWith('Released on'))
		.join('\n\n');

	const sections = parseSections(version, body);
	return {
		version,
		date,
		protocol: protocolMatch ? Number(protocolMatch[1]) : null,
		protocolChanged: Boolean(protocolMatch?.[2]),
		summary: summary ? render(summary) : '',
		sections,
		count: sections.reduce((sum, s) => sum + s.count, 0)
	};
}

const compareVersions = (a: string, b: string) => {
	const pa = a.split('.').map(Number);
	const pb = b.split('.').map(Number);
	for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
		const d = (pb[i] ?? 0) - (pa[i] ?? 0);
		if (d) return d;
	}
	return 0;
};

/** The Markdown files of a glob but their README, with the name of each. */
const markdownIn = (files: Record<string, string>) =>
	Object.entries(files)
		.map(([path, source]) => ({ name: path.split('/').at(-1) ?? path, source }))
		.filter(({ name }) => name !== 'README.md');

/** Every released version, the newest first. */
export function readReleases(): Release[] {
	return markdownIn(PAGES)
		.map((page) => parseRelease(page.source))
		.filter((release): release is Release => release !== null)
		.sort((a, b) => compareVersions(a.version, b.version));
}

type Fragment = { file: string; kind: string; area: string; protocol: boolean; text: string };

function parseFragment(file: string, source: string): Fragment | null {
	const match = /^---\n([\s\S]*?)\n---\n?([\s\S]*)$/.exec(source.replace(/\r\n/g, '\n'));
	if (!match) return null;
	const header: Record<string, string> = {};
	for (const raw of match[1].split('\n')) {
		const line = raw.split('#')[0].trim();
		const colon = line.indexOf(':');
		if (colon > 0) header[line.slice(0, colon).trim()] = line.slice(colon + 1).trim();
	}
	const kind = KINDS[header.kind as keyof typeof KINDS];
	if (!kind || !header.area) return null;
	return {
		file,
		kind,
		area: header.area,
		protocol: header.protocol === 'true',
		text: match[2].trim()
	};
}

/** An area as a heading: `official-network` reads "Official network". */
const areaHeading = (area: string) => {
	const words = area.replace(/-/g, ' ');
	return words.charAt(0).toUpperCase() + words.slice(1);
};

/**
 * What the next version would say: the fragments of changelog.d/, grouped as the release
 * groups them (a kind, then its areas in alphabetical order, the newest file first), or null.
 */
export function readNext(): Release | null {
	const fragments = markdownIn(FRAGMENTS)
		.map((f) => parseFragment(f.name, f.source))
		.filter((f): f is Fragment => f !== null)
		.sort(
			(a, b) =>
				KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind) ||
				a.area.localeCompare(b.area) ||
				b.file.localeCompare(a.file)
		);
	if (!fragments.length) return null;

	let md = '';
	let last = '';
	for (const fragment of fragments) {
		if (!last.startsWith(fragment.kind + '/')) md += `\n## ${fragment.kind}\n`;
		const key = `${fragment.kind}/${fragment.area}`;
		if (key !== last) md += `\n### ${areaHeading(fragment.area)}\n\n`;
		last = key;
		const [first, ...rest] = fragment.text.split('\n');
		md += `- ${first}\n`;
		for (const line of rest) md += line.trim() ? `  ${line}\n` : '\n';
	}
	const sections = parseSections('next', md);
	return {
		version: 'next',
		date: '',
		protocol: null,
		protocolChanged: fragments.some((f) => f.protocol),
		summary: '',
		sections,
		count: fragments.length
	};
}
