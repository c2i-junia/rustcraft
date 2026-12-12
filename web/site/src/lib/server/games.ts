// The games of the official network, read when the site is built: each game's manifest
// (`games/<id>/pack.toml`: its name and summary) and the hub's built-in catalogue
// (`hub/network.example.toml`: the players a round needs and takes, the order of the games, the
// coins of a round). What the release notes said of each game comes from `docs/releases/`.
import { parseToml, type Table, type Value } from './toml.ts';

const ROOT = '../../../../../';
const packs = import.meta.glob('../../../../../games/*/pack.toml', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;
const catalogue = import.meta.glob('../../../../../hub/network.example.toml', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;
const releases = import.meta.glob('../../../../../docs/releases/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

export interface Game {
	id: string;
	name: string;
	/** The French name, when the manifest gives one that differs. */
	nameFr: string | null;
	summary: string;
	minPlayers: number | null;
	maxPlayers: number | null;
	/** A round rewards finishing and the best time: a race against the clock. */
	timed: boolean;
	/** A round rewards a score (the loot brought up in The Descent). */
	scored: boolean;
}

export interface Note {
	version: string;
	kind: string;
	text: string;
}

const text = (v: Value | undefined): string => (typeof v === 'string' ? v : '');
const num = (v: Value | undefined): number | null => (typeof v === 'number' ? v : null);
const table = (v: Value | undefined): Table => (v && typeof v === 'object' ? v : {});

const hub = parseToml(Object.values(catalogue)[0] ?? '').arrays.games ?? [];
const order = hub.map((g) => text(g.id));

function readPack(source: string): Game {
	const { root } = parseToml(source);
	const name = table(root.name);
	const summary = table(root.summary);
	const id = text(root.id);
	const entry = hub.find((g) => text(g.id) === id);
	const rewards = table(entry?.rewards);
	const en = text(name.en) || id;
	const fr = text(name.fr);
	return {
		id,
		name: en,
		nameFr: fr && fr !== en ? fr : null,
		summary: text(summary.en),
		minPlayers: num(entry?.min_players),
		maxPlayers: num(entry?.max_players),
		timed: 'best_time' in rewards,
		scored: 'score' in rewards
	};
}

const all = Object.entries(packs)
	.filter(([path]) => path.startsWith(`${ROOT}games/`))
	.map(([, source]) => readPack(source))
	.filter((g) => g.id);

/** The lobby: Le Brasier, from which the portals lead to the games. */
export const lobby: Game | null = all.find((g) => g.id === 'lobby') ?? null;

/** The games, in the order of the hub's catalogue, then by name for any it does not list. */
export const games: Game[] = all
	.filter((g) => g.id !== 'lobby')
	.sort((a, b) => {
		const [x, y] = [order.indexOf(a.id), order.indexOf(b.id)];
		if (x >= 0 && y >= 0) return x - y;
		if (x >= 0 || y >= 0) return x >= 0 ? -1 : 1;
		return a.name.localeCompare(b.name);
	});

/** `2 to 6 players`, `2 players`, `Up to 8 players`, or '' when the catalogue does not say. */
export function playersOf(game: Game): string {
	const { minPlayers: lo, maxPlayers: hi } = game;
	if (hi === null) return '';
	if (lo === null || lo === hi) return `${hi} ${hi === 1 ? 'player' : 'players'}`;
	return `${lo} to ${hi} players`;
}

const versionOf = (path: string) => path.split('/').pop()!.replace(/\.md$/, '');
const plain = (s: string) =>
	s
		.replace(/\*\*|`/g, '')
		.replace(/\\</g, '<')
		.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
		.replace(/\s+/g, ' ')
		.trim();
/** The first sentence of a line of the notes, cut at a word past 220 characters. */
const firstSentence = (s: string) => {
	const end = s.search(/\.(\s|$)/);
	const sentence = end > 0 ? s.slice(0, end + 1) : s;
	if (sentence.length <= 220) return sentence;
	return `${sentence.slice(0, sentence.lastIndexOf(' ', 217))}…`;
};

/** What the newest release notes say of a game: their section named after it (`### Bedwars`). */
export function notesOf(id: string, most = 4): Note[] {
	const sorted = Object.entries(releases)
		.map(([path, source]) => ({ version: versionOf(path), source }))
		.filter(({ version }) => /^\d+(\.\d+)+$/.test(version))
		.sort((a, b) => b.version.localeCompare(a.version, 'en', { numeric: true }));
	const notes: Note[] = [];
	for (const { version, source } of sorted) {
		let kind = '';
		let inside = false;
		let item = '';
		const flush = () => {
			if (inside && item) notes.push({ version, kind, text: firstSentence(plain(item)) });
			item = '';
		};
		for (const line of source.split('\n')) {
			if (line.startsWith('## ')) {
				flush();
				kind = line.slice(3).trim();
				inside = false;
			} else if (line.startsWith('### ')) {
				flush();
				inside = line.slice(4).trim().toLowerCase() === id;
			} else if (line.startsWith('- ')) {
				flush();
				item = line.slice(2);
			} else if (item && line.trim()) {
				item += ` ${line.trim()}`;
			} else if (!line.trim()) {
				flush();
			}
		}
		flush();
		if (notes.length >= most) break;
	}
	return notes.slice(0, most);
}
