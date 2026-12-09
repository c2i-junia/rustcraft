// The old address of this page, before the rework of the admin: it moved to /log.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ url }) => {
	redirect(308, resolve('/log') + url.search);
};
