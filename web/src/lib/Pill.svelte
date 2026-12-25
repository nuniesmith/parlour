<script lang="ts">
  // One of a title's marks or ratings (D165): an icon with its name,
  // or the icon alone under a poster.
  import type { Snippet } from 'svelte';

  let {
    label,
    of,
    on,
    compact = false,
    disabled = false,
    onclick,
    children,
  }: {
    label: string;
    /** The title it is about, for screen readers. */
    of: string;
    on: boolean;
    compact?: boolean;
    disabled?: boolean;
    onclick: () => void;
    children: Snippet;
  } = $props();
</script>

<button class:compact title={label} aria-label={`${label}: ${of}`} aria-pressed={on} {disabled} {onclick}>
  <svg viewBox="0 0 24 24" aria-hidden="true">{@render children()}</svg>
  {#if !compact}{label}{/if}
</button>

<style>
  button { display: inline-flex; align-items: center; justify-content: center; gap: .45rem;
    background: transparent; color: inherit; border: 1px solid #8886; border-radius: 2rem; padding: .5rem .8rem; }
  .compact { width: 33%; height: 36px; padding: 0; border-color: transparent; color: var(--dim); }
  button:hover, button[aria-pressed='true'] { color: var(--accent); background: #ffffff12; }
  svg { width: 18px; height: 18px; stroke: currentColor; stroke-width: 1.7; fill: none; stroke-linecap: round; stroke-linejoin: round; }
</style>
