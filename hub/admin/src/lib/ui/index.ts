// The admin's components, for every page: import them from `#lib/ui/index.ts`.
// Colors come from the variables of app.css (`--mode-*`, `--ok`…); see modes.ts.

export { default as Bars, type Bar } from './Bars.svelte';
export { default as Button, type ButtonSize, type ButtonVariant } from './Button.svelte';
export { default as Chip } from './Chip.svelte';
export { default as ComingSoon } from './ComingSoon.svelte';
export { default as Facts, type Fact } from './Facts.svelte';
export { default as Gauge } from './Gauge.svelte';
export { default as LinkButton } from './LinkButton.svelte';
export { default as ModeDot } from './ModeDot.svelte';
export { default as PageHeader } from './PageHeader.svelte';
export { default as Panel } from './Panel.svelte';
export { default as Pill } from './Pill.svelte';
export { default as SearchButton } from './SearchButton.svelte';
export { default as Sparkline } from './Sparkline.svelte';
export { default as Stat } from './Stat.svelte';
export { default as Table } from './Table.svelte';
export { default as Tabs, type TabItem } from './Tabs.svelte';
export { default as Tag } from './Tag.svelte';
export { default as Timeline, type TimelineEntry } from './Timeline.svelte';
export * from './modes.ts';
