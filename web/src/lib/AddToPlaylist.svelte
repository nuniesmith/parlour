<script lang="ts">
  // POD8 (D35): "Add to playlist" for a book, an episode, a song or a whole
  // album, and for a film, a show, a season or an episode of one (D189). The
  // menu lists this profile's playlists that take it (those of the item's
  // library, or those of films and episodes), marks the ones already holding
  // it, and can start a new playlist with it. Playlists are the profile's own.
  import { onMount } from 'svelte';
  import { api } from './api';
  import Pill from './Pill.svelte';
  import type { PlaylistDetail, PlaylistSummary } from './types';

  let {
    libraryId,
    itemId = null,
    episodeId = null,
    albumId = null,
    small = false,
    pill = null,
    inline = false,
  }: {
    libraryId: string;
    itemId?: string | null;
    episodeId?: string | null;
    albumId?: string | null;
    small?: boolean;
    /** One of the marks on the page of the title named here. */
    pill?: string | null;
    /** Only the list, inside a menu that is open already. */
    inline?: boolean;
  } = $props();

  let box = $state<HTMLElement | null>(null);
  let open = $state(false);
  /** How far left its menu, 20rem wide, has to start to stay in the window. */
  let shift = $state(0);
  let playlists = $state<PlaylistSummary[] | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let newName = $state('');
  let busy = $state(false);

  const target = $derived(
    itemId ? { item_id: itemId } : albumId ? { album_id: albumId } : { episode_id: episodeId },
  );

  onMount(() => {
    if (inline) toggle();
  });

  async function load() {
    const params = new URLSearchParams({ library_id: libraryId });
    if (itemId) params.set('item_id', itemId);
    if (episodeId) params.set('episode_id', episodeId);
    const r = await api<PlaylistSummary[]>(`/api/v1/playlists?${params}`);
    if (r.data) playlists = r.data;
    else error = r.error ?? 'Could not load your playlists.';
  }

  function toggle() {
    open = !open;
    error = null;
    notice = null;
    if (box) shift = Math.min(0, document.documentElement.clientWidth - 344 - box.getBoundingClientRect().left);
    if (open) void load();
  }

  function outside(e: MouseEvent) {
    if (!inline && box && !e.composedPath().includes(box)) open = false;
  }

  async function addTo(p: PlaylistSummary) {
    busy = true;
    error = null;
    notice = null;
    const r = await api<PlaylistDetail>(`/api/v1/playlists/${p.id}/items`, {
      method: 'POST',
      body: JSON.stringify(target),
    });
    busy = false;
    if (r.data) {
      notice = `Added to “${p.name}”.`;
      await load();
    } else error = r.error ?? 'Could not add it.';
  }

  async function createWith(e: SubmitEvent) {
    e.preventDefault();
    const name = newName.trim();
    if (!name) return;
    busy = true;
    error = null;
    const made = await api<PlaylistDetail>('/api/v1/playlists', {
      method: 'POST',
      body: JSON.stringify({ library_id: libraryId, name }),
    });
    if (!made.data) {
      busy = false;
      error = made.error ?? 'Could not make the playlist.';
      return;
    }
    newName = '';
    await addTo(made.data);
  }
</script>

<svelte:window onclick={outside} onkeydown={(e) => !inline && e.key === 'Escape' && (open = false)} />

<div class="add-to" class:inline class:pill bind:this={box} style:--shift={`${shift}px`}>
  {#if pill}
    <Pill label="Playlist" of={pill} on={open} opens onclick={toggle}>
      <path d="M4 6h12M4 11h12M4 16h6M17 13.5v7M13.5 17h7" />
    </Pill>
  {:else if !inline}<button
    class="btn"
    class:small
    type="button"
    aria-expanded={open}
    onclick={toggle}
    data-add-to-playlist>Add to playlist</button
  >{/if}
  {#if open}
    <div class="menu" role="group" aria-label="Your playlists">
      {#if playlists === null && !error}
        <p class="dim">Loading…</p>
      {:else if playlists}
        {#if playlists.length === 0}
          <p class="dim">No playlists to add it to yet.</p>
        {/if}
        <ul>
          {#each playlists as p (p.id)}
            <li>
              {#if p.contains}
                <a href={`/playlist/${p.id}`} class="in">✓ In “{p.name}”</a>
              {:else}
                <button type="button" class="pick" disabled={busy} onclick={() => addTo(p)}
                  >{p.name}<span class="dim">{` · ${p.item_count}`}</span></button
                >
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      <form onsubmit={createWith}>
        <input
          type="text"
          placeholder="New playlist"
          maxlength="200"
          bind:value={newName}
          aria-label="New playlist name"
        />
        <button class="btn small" type="submit" disabled={busy || !newName.trim()}>Create</button>
      </form>
      {#if notice}<p class="ok" role="status">{notice}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .add-to {
    position: relative;
    display: inline-block;
  }
  .inline {
    display: block;
    white-space: normal;
  }
  .inline .menu {
    position: static;
    width: auto;
    padding: 0.3rem;
    border: 0;
    box-shadow: none;
    background: none;
  }
  .menu {
    position: absolute;
    z-index: 20;
    top: calc(100% + 0.3rem);
    left: var(--shift);
    width: 20rem;
    background: var(--bg-card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 0.6rem;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  ul {
    list-style: none;
    margin: 0 0 0.5rem;
    padding: 0;
  }
  .pick,
  .in {
    display: block;
    width: 100%;
    text-align: left;
    background: transparent;
    border: 0;
    border-radius: 0.4rem;
    padding: 0.4rem 0.5rem;
    color: inherit;
    font: inherit;
    cursor: pointer;
    text-decoration: none;
  }
  .pick:hover,
  .pick:focus-visible {
    background: var(--bg-raise);
  }
  .in {
    color: var(--accent);
  }
  form {
    display: flex;
    gap: 0.4rem;
  }
  input {
    flex: 1;
    min-width: 0;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.35rem 0.5rem;
    color: var(--text);
  }
  .ok {
    color: var(--accent);
    margin: 0.4rem 0 0;
    font-size: 0.88rem;
  }
  .menu p {
    margin: 0.3rem 0;
    font-size: 0.88rem;
  }
  /* Its button is one of the row, and its menu as wide as that. */
  @media (max-width: 640px) {
    .pill {
      display: contents;
    }
    .pill .menu {
      inset-inline: 0.5rem;
      width: auto;
    }
  }
</style>
