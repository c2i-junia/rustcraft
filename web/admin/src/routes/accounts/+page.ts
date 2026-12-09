// The old address of this page, before the rework of the admin: it moved to /players.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ url }) => {
	redirect(308, resolve('/players') + url.search);
};
