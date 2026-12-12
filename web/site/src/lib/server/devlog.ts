// The posts of the devlog: src/content/devlog/<date>-<slug>.md, a front matter (title, date,
// summary, draft) and Markdown. A draft is left out of the build unless DEVLOG_DRAFTS=1.
import { Marked } from 'marked';

const FILES = import.meta.glob('/src/content/devlog/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

export type Post = {
	slug: string;
	title: string;
	/** `2026-12-12` */
	date: string;
	summary: string;
	draft: boolean;
	html: string;
};

const marked = new Marked({ gfm: true, async: false });

const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env;
const showDrafts = env?.DEVLOG_DRAFTS === '1';

function parse(path: string, source: string): Post | null {
	const name = /(\d{4}-\d{2}-\d{2})-([a-z0-9-]+)\.md$/.exec(path);
	const match = /^---\n([\s\S]*?)\n---\n?([\s\S]*)$/.exec(source.replace(/\r\n/g, '\n'));
	if (!name || !match) return null;
	const front: Record<string, string> = {};
	for (const line of match[1].split('\n')) {
		const colon = line.indexOf(':');
		if (colon > 0) front[line.slice(0, colon).trim()] = line.slice(colon + 1).trim();
	}
	return {
		slug: name[2],
		title: front.title ?? name[2],
		date: front.date ?? name[1],
		summary: front.summary ?? '',
		draft: front.draft === 'true',
		html: marked.parse(match[2]) as string
	};
}

/** The posts to publish, the newest first. */
export const readPosts = (): Post[] =>
	Object.entries(FILES)
		.map(([path, source]) => parse(path, source))
		.filter((post): post is Post => post !== null && (showDrafts || !post.draft))
		.sort((a, b) => b.date.localeCompare(a.date) || a.slug.localeCompare(b.slug));
