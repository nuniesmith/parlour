<script lang="ts">
  // Home's library tile row (UI8): one landscape tile per library
  // the profile can see, linking to that library's grid. It has its
  // kind's colour and icon, over the backdrop of the library's newest
  // item that has one.
  import Icon from './Icon.svelte';
  import { countLabel, kindLook } from './libraryKinds';
  import Shelf from './Shelf.svelte';
  import { artworkUrl, type LibraryTile } from './types';

  let { libraries }: { libraries: LibraryTile[] } = $props();
</script>

{#if libraries.length > 0}
  <Shelf title="Libraries">
    {#each libraries as lib (lib.id)}
      {@const look = kindLook(lib.kind)}
      {@const count = countLabel(lib.kind, lib.item_count)}
      <a
        class="tile"
        class:pictured={lib.art_item_id}
        style={`--kind: ${look.colour}`}
        href={`/library/${lib.id}`}
        aria-label={`${lib.name}, ${count}`}
      >
        {#if lib.art_item_id}
          <img src={artworkUrl(`items/${lib.art_item_id}/artwork/backdrop?v=w780`)} alt="" loading="lazy" />
        {/if}
        <span class="icon"><Icon name={look.icon} /></span>
        <span class="name">{lib.name}</span>
        <span class="meta">{count}</span>
      </a>
    {/each}
  </Shelf>
{/if}

<style>
  .tile {
    position: relative;
    flex: 0 0 230px;
    aspect-ratio: 16 / 9;
    scroll-snap-align: start;
    display: grid;
    grid-template-rows: 1fr auto auto;
    padding: 0.8rem 0.9rem;
    border-radius: var(--radius);
    overflow: hidden;
    background: linear-gradient(135deg, var(--kind), var(--bg-card));
    color: #fff;
  }
  .tile:hover,
  .tile:focus-visible {
    box-shadow: 0 0 0 2px var(--accent);
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .pictured::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(rgb(0 0 0 / 0.35), rgb(0 0 0 / 0.1) 40%, rgb(0 0 0 / 0.8));
  }
  .icon,
  .name,
  .meta {
    position: relative;
    z-index: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon {
    font-size: 1.15rem;
  }
  .name {
    font-weight: 600;
  }
  .meta {
    font-size: 0.8rem;
    color: #d6dbe6;
  }
  @media (max-width: 640px) {
    .tile {
      flex-basis: 168px;
      padding: 0.6rem 0.75rem;
    }
  }
</style>
