import { readNext, readReleases } from '#lib/server/releases.ts';
import type { PageServerLoad } from './$types';

// Built as changelog/index.html: the home page links to /changelog/#<version>.
export const trailingSlash = 'always';

export const load: PageServerLoad = () => ({ releases: readReleases(), next: readNext() });
