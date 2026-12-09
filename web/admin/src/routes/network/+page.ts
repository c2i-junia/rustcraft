// The old address of this page, before the rework of the admin: it moved to /official.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ url }) => {
	redirect(308, resolve('/official') + url.search);
};
