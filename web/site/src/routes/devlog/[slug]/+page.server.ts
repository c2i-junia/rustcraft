import { error } from '@sveltejs/kit';
import { readPosts } from '#lib/server/devlog.ts';
import type { EntryGenerator, PageServerLoad } from './$types';

export const trailingSlash = 'always';
// Every post is prerendered from `entries`; 'auto' rather than true so that a build with no post
// (all of them drafts) is not refused for a route it never reached.
export const prerender = 'auto';

export const entries: EntryGenerator = () => readPosts().map((post) => ({ slug: post.slug }));

export const load: PageServerLoad = ({ params }) => {
	const posts = readPosts();
	const index = posts.findIndex((post) => post.slug === params.slug);
	if (index < 0) error(404, 'No such post');
	const pick = (i: number) => (posts[i] ? { slug: posts[i].slug, title: posts[i].title } : null);
	return { post: posts[index], newer: pick(index - 1), older: pick(index + 1) };
};
