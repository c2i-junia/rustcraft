// The old address of a player's file, before the rework of the admin: it moved to /players/<id>.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ params, url }) => {
	redirect(308, resolve('/players/[id]', { id: params.id }) + url.search);
};
