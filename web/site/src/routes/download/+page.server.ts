import { latest, longDate } from '#lib/server/release.ts';

export function load() {
	return { release: latest ? { version: latest.version, when: longDate(latest.date) } : null };
}
