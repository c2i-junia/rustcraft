// The Atom feed of the versions: one entry per version, its summary and its notes.
import { SITE } from '$ui/links.ts';
import { readReleases, type Release } from '#lib/server/releases.ts';
import { atom, escapeXml } from '#lib/server/atom.ts';

export const prerender = true;

const notes = (release: Release) =>
	release.summary +
	release.sections
		.map(
			(section) =>
				`<h2>${escapeXml(section.title)}</h2>` +
				section.areas
					.map((area) => (area.title ? `<h3>${escapeXml(area.title)}</h3>` : '') + area.html)
					.join('')
		)
		.join('');

export function GET() {
	const releases = readReleases();
	return atom({
		title: 'Rustcraft changelog',
		subtitle: 'The notes of each version of Rustcraft.',
		self: `${SITE}/changelog.xml`,
		page: `${SITE}/changelog/`,
		entries: releases.map((release) => ({
			id: `${SITE}/changelog/#${release.version}`,
			title: `Rustcraft ${release.version}`,
			link: `${SITE}/changelog/#${release.version}`,
			date: release.date,
			html: notes(release)
		}))
	});
}
