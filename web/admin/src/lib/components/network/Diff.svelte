<script lang="ts">
	import type { Hunk } from '#lib/api/official.ts';

	let { hunks }: { hunks: Hunk[] } = $props();
</script>

{#if hunks.length === 0}
	<p class="faint">No change.</p>
{:else}
	<div class="diff" role="group" aria-label="Changes">
		{#each hunks as hunk, index (index)}
			<div class="hunk">
				<div class="place">@@ {hunk.place ?? 'top'}</div>
				{#each hunk.lines as line, at (at)}
					<div class="line" data-op={line.op === '+' ? 'add' : line.op === '-' ? 'remove' : 'same'}>
						<span class="op" aria-hidden="true">{line.op}</span><span
							class="visually-hidden">{line.op === '+' ? 'added' : line.op === '-' ? 'removed' : ''}</span
						>{line.text}
					</div>
				{/each}
			</div>
		{/each}
	</div>
{/if}

<style>
	.diff {
		font-family: var(--mono);
		font-size: 0.8125rem;
		border: 1px solid var(--line);
		border-radius: var(--radius);
		overflow-x: auto;
		max-height: 24rem;
	}
	.hunk + .hunk {
		border-top: 1px solid var(--line);
	}
	.place {
		padding: 2px 8px;
		color: var(--info);
		background: var(--surface-2);
	}
	.line {
		padding: 0 8px;
		white-space: pre;
	}
	.op {
		display: inline-block;
		width: 1.5ch;
		color: var(--faint);
	}
	.line[data-op='add'] {
		background: color-mix(in oklab, var(--ok) 14%, transparent);
	}
	.line[data-op='remove'] {
		background: color-mix(in oklab, var(--danger) 14%, transparent);
	}
</style>
