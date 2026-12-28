<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import BookShelf from '$lib/BookShelf.svelte';
  import MusicShelf from '$lib/MusicShelf.svelte';
  import Pick from '$lib/Pick.svelte';
  import PodcastShelf from '$lib/PodcastShelf.svelte';
  import Poster from '$lib/Poster.svelte';
  import type { Item } from '$lib/types';

  const PAGE = 60;

  const SORTS = [
    ['title', 'Title'],
    ['added', 'Recently added'],
    ['year', 'Newest'],
    ['rating', 'Top rated'],
  ];

  let items = $state<Item[]>([]);
  let bothKinds = $state(false);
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
  const narrowed = $derived(!!(kind || genre || rating || year) || unwatched || favorite);

  function clear() {
    kind = genre = rating = year = '';
    unwatched = favorite = false;
    void load();
  }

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

  let asked = 0;

  async function load() {
    const mine = ++asked;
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
    // A slow answer to what was chosen before.
    if (mine !== asked) return;
    loading = false;
    error = data ? null : (err ?? 'Could not load this library.');
    if (data) {
      items = data;
      visible = PAGE;
      if (allGenres.length === 0) {
        bothKinds = new Set(data.map((i) => i.kind)).size > 1;
        allGenres = [...new Set(data.flatMap((i) => i.genres))].sort();
        allRatings = [...new Set(data.map((i) => i.content_rating).filter(Boolean) as string[])].sort();
        allYears = [...new Set(data.map((i) => i.year).filter(Boolean) as number[])].sort(
          (a, b) => b - a,
        );
      }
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
  <div class="toolbar">
    <div class="choices" role="group" aria-label="Sort">
      {#each SORTS as [id, label] (id)}
        <button type="button" aria-pressed={sort === id} onclick={() => { sort = id; void load(); }}>{label}</button>
      {/each}
    </div>
    <div class="choices" role="group" aria-label="Filters">
      <button type="button" aria-pressed={unwatched} onclick={() => { unwatched = !unwatched; void load(); }}>Unwatched</button>
      <button type="button" aria-pressed={favorite} onclick={() => { favorite = !favorite; void load(); }}>Favourites</button>
      {#if bothKinds}
        <Pick name="Type" all="All types" bind:value={kind} options={[['movie', 'Movies'], ['series', 'Series']]} onchange={load} />
      {/if}
      <Pick name="Genre" all="All genres" bind:value={genre} options={allGenres} onchange={load} />
      <Pick name="Rating" all="All ratings" bind:value={rating} options={allRatings} onchange={load} />
      <Pick name="Year" all="All years" bind:value={year} options={allYears.map(String)} onchange={load} />
      {#if narrowed}<button type="button" class="clear" onclick={clear}>Clear</button>{/if}
    </div>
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
    display: grid;
    gap: 0.6rem;
    margin: 1rem 0 1.4rem;
  }
  .toolbar .clear {
    border-color: transparent;
    color: var(--accent);
  }
  /* One line each on a phone, scrolled sideways as in the apps. */
  @media (max-width: 640px) {
    .toolbar .choices {
      flex-wrap: nowrap;
      margin-right: 1.4rem;
      overflow-x: auto;
      scrollbar-width: none;
    }
    .toolbar .choices > :global(*) {
      flex: none;
    }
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
