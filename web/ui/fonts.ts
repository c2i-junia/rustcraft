// The digits of the display font: those of Pixelify Sans are hard to tell apart (5 and 6, 0
// and 8), so the figures of titles and numbers come from Press Start 2P, pixel too but plainer.
// Each site's root layout puts `digitFaces(url)` in a <style> of its head, the url being its own
// import of '@fontsource/press-start-2p/files/press-start-2p-latin-400-normal.woff2?url'.
const DIGITS = 'U+0025, U+002B-002E, U+0030-003A, U+2212';

// One weight for all of them (100 900): the browser draws no fake bold over the pixels.
// Scaled down to the height of the letters of Pixelify Sans: its glyphs are much larger.
export const digitFaces = (url: string) =>
	`@font-face{font-family:'Display Digits';font-style:normal;font-display:swap;font-weight:100 900;src:url(${url}) format('woff2');unicode-range:${DIGITS};size-adjust:72%}`;
