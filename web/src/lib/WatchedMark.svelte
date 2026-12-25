<script lang="ts">
  import { watchedLabel, type Item } from './types';

  // On a picture's corner: a tick once it was watched, or how many
  // episodes are left (D163). The link around it says so in words.
  let { item }: { item: Item } = $props();
</script>

{#if watchedLabel(item)}
  <span class="mark" aria-hidden="true">{item.user_state?.played ? '✓' : item.unwatched_episodes}</span>
{/if}

<style>
  .mark {
    position: absolute;
    top: 0.4rem;
    right: 0.4rem;
    min-width: 1.5rem;
    height: 1.5rem;
    padding: 0 0.4rem;
    display: grid;
    place-items: center;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 0.8rem;
    font-weight: 700;
  }
</style>
