// The player guide, `docs/play/*.md` of the repository, read when the wiki is built: the README
// links to the same pages, so they are written once, in Markdown, and shown in both places.
import { Marked, type Tokens } from 'marked';

/** Where a link of a page to the rest of the repository goes. */
const REPOSITORY = 'https://github.com/rustcraft-dev/rustcraft/blob/main/';
/** Where an image of a page is read from. */
const RAW = 'https://raw.githubusercontent.com/rustcraft-dev/rustcraft/main/';

const files = import.meta.glob('../../../../../docs/play/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

export type PlayPage = { slug: string; title: string; description: string; html: string };

/** The id GitHub gives a heading, so that the anchors of the pages work in both places. */
export function anchorOf(text: string): string {
	return text
		.toLowerCase()
		.replace(/<[^>]*>/g, '')
		.replace(/[^\p{L}\p{N}\s_-]/gu, '')
		.trim()
		.replace(/\s/g, '-');
}

/**
 * A link of a page of `docs/play/`: another page of it is a page of the wiki, anything else of
 * the repository is shown on GitHub, an image read from it.
 */
export function rewrite(href: string, image: boolean): string {
	if (/^[a-z]+:/i.test(href) || href.startsWith('#')) return href;
	const [path, hash] = href.split('#');
	const file = new URL(path, 'file:///docs/play/').pathname.slice(1);
	const anchor = hash ? `#${hash}` : '';
	const page = /^docs\/play\/([\w-]+)\.md$/.exec(file);
	if (page && !image) return `/play/${page[1]}${anchor}`;
	return (image ? RAW : REPOSITORY) + file + anchor;
}

const marked = new Marked({
	gfm: true,
	walkTokens(token) {
		if (token.type === 'link' || token.type === 'image') {
			const link = token as Tokens.Link | Tokens.Image;
			link.href = rewrite(link.href, token.type === 'image');
		}
	},
	renderer: {
		heading({ tokens, depth, text }) {
			return `<h${depth} id="${anchorOf(text)}">${this.parser.parseInline(tokens)}</h${depth}>\n`;
		}
	}
});

function pageOf(path: string, source: string): PlayPage {
	const slug = path.split('/').pop()!.replace(/\.md$/, '');
	const [, title = slug, body = source] = /^# (.+)\n([\s\S]*)$/.exec(source) ?? [];
	const first = body.split(/\n\s*\n/).find((p) => /^[A-Za-z]/.test(p.trim())) ?? title;
	const plain = first.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*`]/g, '').replace(/\s+/g, ' ')
		.trim();
	const description = plain.length > 160 ? `${plain.slice(0, 157).trimEnd()}...` : plain;
	return { slug, title, description, html: marked.parse(body, { async: false }) };
}

/** Every page of the player guide, in the order of their names. */
export const PLAY: PlayPage[] = Object.entries(files)
	.sort(([a], [b]) => a.localeCompare(b))
	.map(([path, source]) => pageOf(path, source));
