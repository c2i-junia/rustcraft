// Copies the game's pictures the site shows into static/game (ignored by git): the panoramas of
// the main menu, the portraits of the creatures and the screenshots of the launcher. The game's
// folders stay the only copy in the repository. Run before `dev` and `build`.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const repo = (path: string) => fileURLToPath(new URL(`../../../${path}`, import.meta.url));
const target = fileURLToPath(new URL('../static/game/', import.meta.url));

rmSync(target, { recursive: true, force: true });
mkdirSync(target, { recursive: true });
cpSync(repo('assets/graphics/panorama/'), `${target}panorama/`, { recursive: true });
cpSync(repo('assets/graphics/creatures/'), `${target}creatures/`, { recursive: true });
cpSync(repo('launcher/assets/'), `${target}shots/`, {
	recursive: true,
	filter: (path) => !/\.(otf|png)$/.test(path)
});
console.log(`pictures of the game copied to ${target}`);
