<script lang="ts">
  // Who the feed says is in an episode, or makes a show (D161).
  import type { Credit } from '$lib/types';

  let { people }: { people: Credit[] } = $props();
</script>

{#if people.length}
  <p data-testid="people">
    With {#each people as { name, role }, i}{i ? ', ' : ''}{name} <span class="dim">({role})</span
      >{/each}
  </p>
{/if}

<style>
  p {
    margin: 0.6rem 0;
    max-width: 65ch;
    font-size: 0.95rem;
    overflow-wrap: anywhere;
  }
</style>
