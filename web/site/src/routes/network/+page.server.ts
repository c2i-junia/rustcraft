import { games, lobby, playersOf } from '#lib/server/games.ts';

export function load() {
	return {
		lobby,
		games: games.map((g) => ({ ...g, players: playersOf(g) }))
	};
}
