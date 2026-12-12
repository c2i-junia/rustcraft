// How the site draws the games of the official network: a colour each, and the guide of the
// wiki that tells one, when there is one.
import { WIKI } from '$ui/links.ts';

const COLOURS: Record<string, string> = {
	floor: '#e3593f',
	course: '#78c75f',
	arena: '#d9463b',
	replica: '#f0b54a',
	wall: '#4aa8e0',
	pass: '#9b7be8',
	descent: '#3fc4b4',
	bedwars: '#e0455f',
	skyway: '#6fc3f0',
	skyblock: '#5fbf7a',
	orb: '#b47cf0',
	weightless: '#7a8cf0',
	bombercraft: '#f08a3a',
	chambers: '#3f8ff0',
	overload: '#36d6e0',
	vertigo: '#e05fc0',
	pit: '#f06a2a',
	redline: '#f04848',
	lobby: '#f0b54a'
};
const SPARE = ['#f0b54a', '#3fc4b4', '#9b7be8', '#78c75f', '#4aa8e0', '#e05fc0'];

export function colourOf(id: string, index = 0): string {
	return COLOURS[id] ?? SPARE[index % SPARE.length];
}

const GUIDES: Record<string, string> = {
	skyway: 'skyway',
	orb: 'orb',
	weightless: 'room-without-up'
};

/** The wiki's guide of a game, or null. */
export function guideOf(id: string): string | null {
	return GUIDES[id] ? `${WIKI}/guides/${GUIDES[id]}` : null;
}
