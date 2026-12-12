import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// The look shared with the site (web/ui/README.md)
			alias: { $ui: '../ui' },
			adapter: adapter({ fallback: '404.html' })
		})
	],
	// web/ui lies outside this folder: its imports of svelte are this wiki's
	resolve: { dedupe: ['svelte'] },
	server: { fs: { allow: ['..'] } }
});
