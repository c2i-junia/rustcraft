// An Atom feed (RFC 4287), for the changelog and the devlog.

export const escapeXml = (text: string) =>
	text
		.replace(/&/g, '&amp;')
		.replace(/</g, '&lt;')
		.replace(/>/g, '&gt;')
		.replace(/"/g, '&quot;');

export type Entry = {
	id: string;
	title: string;
	link: string;
	/** `2026-12-11` */
	date: string;
	summary?: string;
	html: string;
};

const stamp = (date: string) => `${date || '1970-01-01'}T00:00:00Z`;

export function atom(feed: {
	title: string;
	subtitle: string;
	self: string;
	page: string;
	entries: Entry[];
}): Response {
	const updated = feed.entries.map((e) => e.date).sort().at(-1) ?? '';
	const entries = feed.entries
		.map(
			(e) => `	<entry>
		<id>${escapeXml(e.id)}</id>
		<title>${escapeXml(e.title)}</title>
		<link rel="alternate" type="text/html" href="${escapeXml(e.link)}"/>
		<updated>${stamp(e.date)}</updated>${e.summary ? `\n\t\t<summary>${escapeXml(e.summary)}</summary>` : ''}
		<content type="html">${escapeXml(e.html)}</content>
	</entry>`
		)
		.join('\n');
	const xml = `<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
	<title>${escapeXml(feed.title)}</title>
	<subtitle>${escapeXml(feed.subtitle)}</subtitle>
	<id>${escapeXml(feed.page)}</id>
	<link rel="self" type="application/atom+xml" href="${escapeXml(feed.self)}"/>
	<link rel="alternate" type="text/html" href="${escapeXml(feed.page)}"/>
	<updated>${stamp(updated)}</updated>
	<author><name>Rustcraft</name></author>
${entries}
</feed>
`;
	return new Response(xml, { headers: { 'Content-Type': 'application/atom+xml; charset=utf-8' } });
}
