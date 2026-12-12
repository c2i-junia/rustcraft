// The few Node APIs the build reads the repository with (the site has no @types/node).
declare module 'node:fs' {
	export function readdirSync(path: string): string[];
}
declare module 'node:path' {
	export function resolve(...paths: string[]): string;
}
