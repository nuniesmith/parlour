<script lang="ts">
  // A row's ⋯ button and the menu it opens (D168). A choice closes the
  // menu; `list` turns it into the playlists to add [playlist]'s entry to.
  import type { Snippet } from 'svelte';
  import AddToPlaylist from './AddToPlaylist.svelte';

  let {
    of,
    onPicture = false,
    playlist = null,
    children,
  }: {
    /** What it is about, for screen readers. */
    of: string;
    /** On a tile's picture, and no wider than the tile: its row would cut it off. */
    onPicture?: boolean;
    playlist?: { libraryId: string; itemId?: string; episodeId?: string } | null;
    children: Snippet<[() => void]>;
  } = $props();

  let box = $state<HTMLElement | null>(null);
  let dots = $state<HTMLElement | null>(null);
  let open = $state(false);
  let listing = $state(false);

  function close() {
    open = false;
    dots?.focus();
  }

  function choose(e: MouseEvent) {
    if (!listing && (e.target as Element).closest('.menu > :is(button, a)')) close();
  }

  function outside(e: MouseEvent) {
    if (box && !e.composedPath().includes(box)) open = false;
  }
</script>

<svelte:window onclick={outside} onkeydown={(e) => open && e.key === 'Escape' && close()} />

<div class="more" class:over={onPicture} bind:this={box}>
  <button
    bind:this={dots}
    type="button"
    class="dots"
    aria-label={`More for ${of}`}
    aria-expanded={open}
    onclick={() => {
      open = !open;
      listing = false;
    }}>⋯</button
  >
  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="menu" onclick={choose}>
      {#if listing && playlist}
        <AddToPlaylist {...playlist} inline />
      {:else}
        {@render children(() => (listing = true))}
      {/if}
    </div>
  {/if}
</div>

<style>
  .more {
    position: relative;
    flex: none;
  }
  .dots {
    width: 2.5rem;
    height: 2.5rem;
    background: none;
    border: 0;
    border-radius: 50%;
    color: var(--text-dim);
    font-size: 1.15rem;
    cursor: pointer;
  }
  .dots:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  .menu {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 5;
    width: max-content;
    min-width: 12rem;
    max-width: 18rem;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    padding: 0.3rem;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    box-shadow: 0 0.6rem 1.6rem rgba(0, 0, 0, 0.5);
  }
  .menu > :global(:is(button, a)) {
    padding: 0.55rem 0.7rem;
    background: none;
    border: 0;
    border-radius: 0.4rem;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .menu > :global(:is(button, a):hover:not(:disabled)) {
    background: var(--bg-card);
  }
  .over {
    position: static;
  }
  .over .dots {
    position: absolute;
    top: 0.35rem;
    right: 0.35rem;
    width: 1.9rem;
    height: 1.9rem;
    line-height: 1;
    background: rgba(0, 0, 0, 0.65);
    color: #fff;
  }
  .over .menu {
    top: 2.5rem;
    inset-inline: 0.2rem;
    width: auto;
    min-width: 0;
  }
  .over .menu > :global(button) {
    white-space: normal;
  }
  .menu > :global(button:disabled) {
    color: var(--text-dim);
    cursor: default;
  }
</style>
