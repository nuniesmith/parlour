<script lang="ts">
  import Poster from './Poster.svelte';
  import { session } from './session.svelte';
  import type { Item } from './types';

  let {
    title,
    items,
    recommendations = false,
    href = null,
    progressFor = null,
  }: {
    title: string;
    items: Item[];
    recommendations?: boolean;
    /** When set, the heading links here (e.g. the library's grid). */
    href?: string | null;
    progressFor?: ((item: Item) => number | null) | null;
  } = $props();
  const visible = $derived(recommendations ? items.filter((item) =>
    !['down', 'not_interested'].includes(session.feedback[item.id])) : items);
</script>

{#if visible.length > 0}
  <section class="rail">
    <h2>
      {#if href}<a class="more" {href}>{title} <span aria-hidden="true">›</span></a>{:else}{title}{/if}
    </h2>
    <div class="track">
      {#each visible as item (item.id)}
        <div class="cell">
          <Poster {item} progress={progressFor ? progressFor(item) : null} />
          {#if item.shared_genres?.length || item.shared_people?.length}
            <div class="shared">
              {#each [...(item.shared_genres ?? []), ...(item.shared_people ?? [])] as reason}
                <span class="chip">{reason}</span>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  .rail {
    margin: 1.6rem 0;
  }
  h2 {
    font-size: 1.15rem;
    margin: 0 0 0.7rem;
  }
  .more {
    color: inherit;
    text-decoration: none;
  }
  .more:hover,
  .more:focus-visible {
    color: var(--accent);
  }
  .track {
    display: flex;
    gap: 1rem;
    overflow-x: auto;
    padding-bottom: 0.4rem;
    scroll-snap-type: x proximity;
  }
  .cell {
    min-width: 0;
    flex: 0 0 150px;
    scroll-snap-align: start;
  }
  .shared { display: flex; flex-wrap: wrap; gap: .25rem; margin-top: .4rem; overflow-wrap: anywhere; }
  @media (max-width: 640px) {
    .cell {
      flex-basis: 112px;
    }
  }
</style>
