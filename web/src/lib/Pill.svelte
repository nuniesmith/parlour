<script lang="ts">
  // One of a title's marks or ratings (D165): an icon with its name,
  // or the icon alone under a poster.
  import type { Snippet } from 'svelte';

  let {
    label,
    of,
    on,
    opens = false,
    compact = false,
    disabled = false,
    onclick,
    children,
  }: {
    label: string;
    /** The title it is about, for screen readers. */
    of: string;
    on: boolean;
    /** It opens a menu, and `on` says whether that is there. */
    opens?: boolean;
    compact?: boolean;
    disabled?: boolean;
    onclick: () => void;
    children: Snippet;
  } = $props();
</script>

<button class:compact title={label} aria-label={`${label}: ${of}`} aria-pressed={opens ? undefined : on} aria-expanded={opens ? on : undefined} {disabled} {onclick}>
  <svg viewBox="0 0 24 24" aria-hidden="true">{@render children()}</svg>
  {#if !compact}{label}{/if}
</button>

<style>
  button { display: inline-flex; align-items: center; justify-content: center; gap: .45rem;
    background: transparent; color: inherit; border: 1px solid #8886; border-radius: 2rem; padding: .5rem .8rem; }
  .compact { width: 33%; height: 36px; padding: 0; border-color: transparent; color: var(--dim); }
  button:hover, .compact[aria-pressed='true'] { color: var(--accent); background: #ffffff12; }
  button[aria-pressed='true']:not(.compact) { background: var(--accent); border-color: var(--accent); color: var(--accent-ink); }
  svg { width: 18px; height: 18px; stroke: currentColor; stroke-width: 1.7; fill: none; stroke-linecap: round; stroke-linejoin: round; }
  /* As in the apps: a round button, its name under it (D168). */
  @media (max-width: 640px) {
    button:not(.compact) { flex: 0 1 4.75rem; min-width: 0; flex-direction: column; justify-content: start; gap: .4rem; padding: 0; border: 0; font-size: .75rem; line-height: 1.3; }
    button:not(.compact), button[aria-pressed='true']:not(.compact) { background: none; color: var(--text-dim); }
    button[aria-pressed='true']:not(.compact) { color: var(--accent); }
    button:not(.compact) svg { box-sizing: content-box; width: 22px; height: 22px; padding: 11px; border-radius: 50%; background: var(--bg-card); color: var(--text); }
    button[aria-pressed='true']:not(.compact) svg { background: var(--accent); color: var(--accent-ink); }
  }
</style>
