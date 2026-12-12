// The Atom feed of the devlog: one entry per post.
import { SITE } from '$ui/links.ts';
import { readPosts } from '#lib/server/devlog.ts';
import { atom } from '#lib/server/atom.ts';

export const prerender = true;

export function GET() {
	return atom({
		title: 'Rustcraft devlog',
		subtitle: 'Notes from the development of Rustcraft.',
		self: `${SITE}/devlog.xml`,
		page: `${SITE}/devlog/`,
		entries: readPosts().map((post) => ({
			id: `${SITE}/devlog/${post.slug}/`,
			title: post.title,
			link: `${SITE}/devlog/${post.slug}/`,
			date: post.date,
			summary: post.summary,
			html: post.html
		}))
	});
}
