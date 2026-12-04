// The modes of play and their colors. Each mode has one color across the admin (its dot in the
// sidebar, its tiles on the Map, its charts): `--mode-<mode>` in app.css.

export type Mode = 'invites' | 'official' | 'realms' | 'hub' | 'perf' | 'plain';

export const MODE_LABEL: Record<Mode, string> = {
	invites: 'Friend invites',
	official: 'Official server',
	realms: 'Realms',
	hub: 'The hub',
	perf: 'Performance',
	plain: ''
};

/** The CSS color of a mode: `var(--mode-official)`. */
export function modeColor(mode: Mode): string {
	return `var(--mode-${mode})`;
}

/** The tinted ground of a mode's band; `plain` has none. */
export function modeBackground(mode: Mode): string {
	return mode === 'plain' ? 'transparent' : `var(--mode-${mode}-bg)`;
}

/** The tones of a state pill (`Pill`) and of a point of a timeline. */
export type Tone = 'ok' | 'warn' | 'info' | 'off' | 'danger';

/** The color of a tone's dot. */
export function toneDot(tone: Tone): string {
	return tone === 'danger' ? 'var(--danger)' : `var(--${tone}-dot)`;
}
