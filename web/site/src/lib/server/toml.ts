// A reader of the small part of TOML the manifests of the repository use: `key = value` lines,
// `[[array]]` tables, strings, numbers, booleans and inline tables of them. Enough for
// `games/*/pack.toml` and `hub/network.example.toml`; arrays are kept as their text.

export type Value = string | number | boolean | { [key: string]: Value };
export type Table = Record<string, Value>;

export function parseToml(text: string): { root: Table; arrays: Record<string, Table[]> } {
	const root: Table = {};
	const arrays: Record<string, Table[]> = {};
	let current = root;
	for (const raw of text.split('\n')) {
		const line = stripComment(raw).trim();
		if (!line) continue;
		const array = line.match(/^\[\[\s*([\w.-]+)\s*\]\]$/);
		if (array) {
			current = {};
			(arrays[array[1]] ??= []).push(current);
			continue;
		}
		const eq = line.indexOf('=');
		if (eq < 0) continue;
		current[line.slice(0, eq).trim()] = parseValue(line.slice(eq + 1).trim());
	}
	return { root, arrays };
}

function stripComment(line: string): string {
	let quoted = false;
	for (let i = 0; i < line.length; i++) {
		if (line[i] === '"' && line[i - 1] !== '\\') quoted = !quoted;
		else if (line[i] === '#' && !quoted) return line.slice(0, i);
	}
	return line;
}

function parseValue(text: string): Value {
	if (text.startsWith('"')) return JSON.parse(text) as string;
	if (text === 'true' || text === 'false') return text === 'true';
	if (/^-?\d+(\.\d+)?$/.test(text)) return Number(text);
	if (text.startsWith('{') && text.endsWith('}')) {
		const table: Table = {};
		for (const pair of splitTopLevel(text.slice(1, -1))) {
			const eq = pair.indexOf('=');
			if (eq > 0) table[pair.slice(0, eq).trim()] = parseValue(pair.slice(eq + 1).trim());
		}
		return table;
	}
	return text;
}

/** `a = "x, y", b = 2` into its pairs, the commas inside strings and braces kept. */
function splitTopLevel(text: string): string[] {
	const out: string[] = [];
	let depth = 0;
	let quoted = false;
	let start = 0;
	for (let i = 0; i < text.length; i++) {
		const c = text[i];
		if (c === '"' && text[i - 1] !== '\\') quoted = !quoted;
		else if (!quoted && (c === '{' || c === '[')) depth++;
		else if (!quoted && (c === '}' || c === ']')) depth--;
		else if (!quoted && depth === 0 && c === ',') {
			out.push(text.slice(start, i));
			start = i + 1;
		}
	}
	if (text.slice(start).trim()) out.push(text.slice(start));
	return out.map((s) => s.trim()).filter(Boolean);
}
