import { latest, longDate } from '#lib/server/release.ts';
import { games, lobby, playersOf } from '#lib/server/games.ts';

export function load() {
	return {
		release: latest ? { ...latest, when: longDate(latest.date) } : null,
		lobby,
		games: games.map((g) => ({ id: g.id, name: g.name, summary: g.summary, players: playersOf(g) }))
	};
}
