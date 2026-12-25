<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import BookShelf from '$lib/BookShelf.svelte';
  import MusicShelf from '$lib/MusicShelf.svelte';
  import PodcastShelf from '$lib/PodcastShelf.svelte';
  import Poster from '$lib/Poster.svelte';
  import type { Item } from '$lib/types';

  const PAGE = 60;

  let items = $state<Item[]>([]);
  let allGenres = $state<string[]>([]);
  let allRatings = $state<string[]>([]);
  let allYears = $state<number[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let visible = $state(PAGE);

  let kind = $state('');
  let genre = $state('');
  let rating = $state('');
  let year = $state('');
  let unwatched = $state(false);
  let favorite = $state(false);
  let sort = $state('title');

  // The letters down the side (D163), in title order only.
  const LETTERS = ['#', ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];
  let grid: HTMLDivElement | null = $state(null);

  async function jump(letter: string) {
    const found = letter === '#' ? 0 : items.findIndex((i) => i.sort_title.localeCompare(letter, 'en', { sensitivity: 'base' }) >= 0);
    // Nothing from this letter on: the end of the library.
    const index = found < 0 ? items.length - 1 : found;
    visible = Math.max(visible, index + PAGE);
    await tick();
    grid?.children[index]?.scrollIntoView({ block: 'start' });
  }

  let sentinel: HTMLDivElement | null = $state(null);

  async function load() {
    loading = true;
    const params = new URLSearchParams();
    if (kind) params.set('kind', kind);
    if (genre) params.set('genre', genre);
    if (rating) params.set('rating', rating);
    if (year) params.set('year', year);
    if (unwatched) params.set('unwatched', 'true');
    if (favorite) params.set('favorite', 'true');
    if (sort !== 'title') params.set('sort', sort);
    const qs = params.toString();
    const { data, error: err } = await api<Item[]>(
      `/api/v1/libraries/${page.params.id}/items${qs ? `?${qs}` : ''}`,
    );
    loading = false;
    if (data) {
      items = data;
      visible = PAGE;
      if (allGenres.length === 0) {
        allGenres = [...new Set(data.flatMap((i) => i.genres))].sort();
        allRatings = [...new Set(data.map((i) => i.content_rating).filter(Boolean) as string[])].sort();
        allYears = [...new Set(data.map((i) => i.year).filter(Boolean) as number[])].sort(
          (a, b) => b - a,
        );
      }
    } else {
      error = err ?? 'Could not load this library.';
    }
  }

  // Audiobooks libraries list books instead (Phase 10, AB5),
  // podcasts libraries their shows (POD6), and music libraries their
  // albums (D147); the library's kind decides
  // which view this page is.
  let libraryKind = $state<string | null>(null);

  onMount(async () => {
    const { data, error: err } = await api<{ kind: string }>(`/api/v1/libraries/${page.params.id}`);
    if (!data) {
      loading = false;
      error = err ?? 'Could not load this library.';
      return;
    }
    // LTV7: a Live TV library is its channel list.
    if (data.kind === 'livetv') {
      void goto(`/livetv?library=${encodeURIComponent(page.params.id ?? '')}`, { replaceState: true });
      return;
    }
    // LTV10: a radio library is its stations.
    if (data.kind === 'radio') {
      void goto(`/radio?library=${encodeURIComponent(page.params.id ?? '')}`, { replaceState: true });
      return;
    }
    libraryKind = data.kind;
    if (!['audiobooks', 'podcasts', 'music'].includes(data.kind)) await load();
  });

  // The grid (and its sentinel) only exists once the kind is known.
  $effect(() => {
    if (!sentinel) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) visible += PAGE;
      },
      { rootMargin: '600px' },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });

</script>

{#if libraryKind === 'audiobooks'}
  <BookShelf libraryId={page.params.id ?? ''} />
{:else if libraryKind === 'podcasts'}
  <PodcastShelf libraryId={page.params.id ?? ''} />
{:else if libraryKind === 'music'}
  <MusicShelf libraryId={page.params.id ?? ''} />
{:else if libraryKind === null}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else}
    <p class="dim">Loading…</p>
  {/if}
{:else}
  <div class="toolbar" role="group" aria-label="Filters">
    <label>
      Type
      <select bind:value={kind} onchange={load}>
        <option value="">All</option>
        <option value="movie">Movies</option>
        <option value="series">Series</option>
      </select>
    </label>
    <label>
      Genre
      <select bind:value={genre} onchange={load}>
        <option value="">All</option>
        {#each allGenres as g (g)}<option value={g}>{g}</option>{/each}
      </select>
    </label>
    <label>
      Rating
      <select bind:value={rating} onchange={load}>
        <option value="">All</option>
        {#each allRatings as r (r)}<option value={r}>{r}</option>{/each}
      </select>
    </label>
    <label>
      Year
      <select bind:value={year} onchange={load}>
        <option value="">All</option>
        {#each allYears as y (y)}<option value={String(y)}>{y}</option>{/each}
      </select>
    </label>
    <label>
      Sort
      <select bind:value={sort} onchange={load}>
        <option value="title">Title</option>
        <option value="added">Recently added</option>
        <option value="year">Year (newest)</option>
        <option value="rating">Top rated</option>
      </select>
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={unwatched} onchange={load} /> Unwatched only
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={favorite} onchange={load} /> Favourites only
    </label>
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if loading}
    <p class="dim">Loading…</p>
  {:else if items.length === 0}
    <p class="dim">Nothing matches. Try clearing a filter — or scan the library from Server → Library.</p>
  {:else}
    {#if sort === 'title'}
      <nav class="letters" aria-label="Jump to a letter">
        {#each LETTERS as letter (letter)}
          <button aria-label={letter === '#' ? 'Go to the start' : `Go to ${letter}`} onclick={() => jump(letter)}>{letter}</button>
        {/each}
      </nav>
    {/if}
    <div class="grid" class:lettered={sort === 'title'} bind:this={grid}>
      {#each items.slice(0, visible) as item (item.id)}
        <Poster {item} />
      {/each}
    </div>
    <div bind:this={sentinel} class="sentinel" aria-hidden="true"></div>
    {#if visible < items.length}
      <p class="dim center">Showing {Math.min(visible, items.length)} of {items.length}</p>
    {/if}
  {/if}
{/if}

<style>
  .toolbar {
    display: flex;
    gap: 1rem;
    flex-wrap: wrap;
    align-items: end;
    margin: 1rem 0 1.4rem;
  }
  .toolbar label {
    display: grid;
    gap: 0.25rem;
    font-size: 0.82rem;
    color: var(--text-dim);
  }
  .toolbar select {
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.45rem 0.6rem;
  }
  .toolbar .check {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.95rem;
    color: var(--text);
    padding-bottom: 0.5rem;
  }
  .lettered {
    padding-right: 1.4rem;
  }
  .grid > :global(*) {
    scroll-margin-top: 5rem;
  }
  .letters {
    position: fixed;
    top: 5rem;
    bottom: 1rem;
    right: 0.2rem;
    z-index: 2;
    display: flex;
    flex-direction: column;
  }
  .letters button {
    flex: 1 1 0;
    min-height: 0;
    max-height: 1.6rem;
    width: 1.6rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-dim);
    font-size: 0.72rem;
    line-height: 1;
    cursor: pointer;
  }
  .letters button:hover,
  .letters button:focus-visible {
    color: var(--accent);
    font-weight: 700;
  }
  .sentinel {
    height: 1px;
  }
  .center {
    text-align: center;
  }
</style>
