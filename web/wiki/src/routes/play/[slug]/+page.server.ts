// A page of the player guide, `docs/play/<slug>.md` of the repository (`#lib/server/docs.ts`).
import { error } from '@sveltejs/kit';
import { PLAY } from '#lib/server/docs.ts';
import type { EntryGenerator } from './$types';

export const entries: EntryGenerator = () => PLAY.map((p) => ({ slug: p.slug }));

export function load({ params }) {
	const page = PLAY.find((p) => p.slug === params.slug);
	if (!page) error(404, 'No page of the player guide has this name');
	return page;
}
