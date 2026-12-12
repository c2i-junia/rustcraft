// What the world page shows of the game's data: the biomes and the creatures, from the export of
// the game's registries the wiki is built from (`web/wiki/src/lib/data/game.json`), so that both
// sites name the same things. Read when the site is built.
import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const files = import.meta.glob('../../../../wiki/src/lib/data/game.json', {
	import: 'default',
	eager: true
}) as Record<string, GameData>;

interface Text {
	text: string;
}
interface Mob {
	id: string;
	name: { en: string };
	animal: boolean;
	hostile: boolean;
	boss: boolean;
	villager: boolean;
	vehicle: boolean;
	codex: { summary?: Text[] };
}
interface Biome {
	key: string;
	name: string;
}
interface GameData {
	mobs: Mob[];
	biomes: Biome[];
	biomeNotes: Record<string, Text[]>;
}

const game: GameData = Object.values(files)[0] ?? { mobs: [], biomes: [], biomeNotes: {} };

// The portraits rendered from the game's models (`assets/graphics/creatures`), from the folder
// of the site the build runs in (web/site)
const portraits = new Set(
	readdirSync(resolve('../../assets/graphics/creatures'))
		.filter((file) => file.endsWith('.png'))
		.map((file) => file.replace(/\.png$/, ''))
);

const spaced = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1 $2');
/** The wiki's address of a creature (`slugOf` of the wiki). */
const slugOf = (id: string) =>
	id
		.replace(/([a-z0-9])([A-Z])/g, '$1-$2')
		.replace(/_/g, '-')
		.toLowerCase();

export interface Creature {
	id: string;
	name: string;
	summary: string;
	slug: string;
}

const creature = (m: Mob): Creature => ({
	id: m.id,
	name: m.name.en,
	summary: m.codex.summary?.map((t) => t.text).join(' ') ?? '',
	slug: slugOf(m.id)
});

const pictured = game.mobs.filter((m) => !m.vehicle && portraits.has(m.id));
// The guardians of the great structures say so in the first words of their summary
const guardian = (m: Mob) => /^The guardian of/.test(m.codex.summary?.[0]?.text ?? '');

export const creatures = {
	animals: pictured.filter((m) => m.animal).map(creature),
	hostile: pictured.filter((m) => m.hostile && !m.boss && !guardian(m)).map(creature),
	guardians: pictured.filter((m) => m.boss || guardian(m)).map(creature),
	villagers: pictured.filter((m) => m.villager).map(creature)
};

export const biomes = game.biomes.map((b) => {
	const id = b.key.replace(/^rustcraft:/, '');
	return {
		name: spaced(b.name),
		slug: id.replace(/_/g, '-'),
		note: game.biomeNotes[id]?.map((t) => t.text).join(' ') ?? ''
	};
});
