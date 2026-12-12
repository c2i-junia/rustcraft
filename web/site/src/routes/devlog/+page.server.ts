import { readPosts } from '#lib/server/devlog.ts';
import type { PageServerLoad } from './$types';

export const trailingSlash = 'always';

// The list needs no bodies.
export const load: PageServerLoad = () => ({
	posts: readPosts().map(({ html: _html, ...post }) => post)
});
