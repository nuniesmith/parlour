<script lang="ts">
  import Poster from './Poster.svelte';
  import { session } from './session.svelte';
  import Shelf from './Shelf.svelte';
  import type { Item } from './types';

  let {
    title,
    items,
    recommendations = false,
    href = null,
    progressFor = null,
    wide = false,
  }: {
    title: string;
    items: Item[];
    recommendations?: boolean;
    /** When set, the heading links here (e.g. the library's grid). */
    href?: string | null;
    progressFor?: ((item: Item) => number | null) | null;
    /** Wide pictures instead of posters. */
    wide?: boolean;
  } = $props();
  const visible = $derived(recommendations ? items.filter((item) =>
    !['down', 'not_interested'].includes(session.feedback[item.id])) : items);
</script>

{#if visible.length > 0}
  <Shelf {title} {href}>
    {#each visible as item (item.id)}
      <div class="cell" class:wide>
        <Poster {item} {wide} progress={progressFor ? progressFor(item) : null} />
        {#if item.shared_genres?.length || item.shared_people?.length}
          <div class="shared">
            {#each [...(item.shared_genres ?? []), ...(item.shared_people ?? [])] as reason}
              <span class="chip">{reason}</span>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </Shelf>
{/if}

<style>
  .cell {
    min-width: 0;
    flex: 0 0 150px;
    scroll-snap-align: start;
  }
  .wide {
    flex-basis: 290px;
  }
  .shared { display: flex; flex-wrap: wrap; gap: .25rem; margin-top: .4rem; overflow-wrap: anywhere; }
  @media (max-width: 640px) {
    .cell {
      flex-basis: 126px;
    }
    .wide {
      flex-basis: 250px;
    }
  }
</style>
