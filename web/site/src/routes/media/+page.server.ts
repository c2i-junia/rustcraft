// The pictures the media kit lists, from the folders scripts/pictures.ts copies into static/game.
import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const list = (folder: string, ext: RegExp) =>
	readdirSync(resolve(folder))
		.filter((file) => ext.test(file))
		.sort();

export function load() {
	return {
		portraits: list('../../assets/graphics/creatures', /\.png$/).map((f) => f.replace(/\.png$/, '')),
		shots: list('../../launcher/assets', /\.jpg$/)
	};
}
