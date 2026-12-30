<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import type { Snapshot } from '@sveltejs/kit';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import BookShelf from '$lib/BookShelf.svelte';
  import { nothingChosen, type Chosen } from '$lib/chosen';
  import ListTile from '$lib/ListTile.svelte';
  import MusicShelf from '$lib/MusicShelf.svelte';
  import Pick from '$lib/Pick.svelte';
  import PodcastShelf from '$lib/PodcastShelf.svelte';
  import PlaylistsRow from '$lib/PlaylistsRow.svelte';
  import Poster from '$lib/Poster.svelte';
  import { session } from '$lib/session.svelte';
  import { artworkUrl, type FilmCollection, type Item } from '$lib/types';

  const SORTS = [
    ['title', 'Title'],
    ['added', 'Recently added'],
    ['year', 'Newest'],
    ['rating', 'Top rated'],
  ];

  const FILTERS = ['kind', 'genre', 'rating', 'year', 'unwatched', 'favorite'] as const;

  let items = $state.raw<Item[]>([]);
  /** What there is to filter by, and the films' collections (D187). */
  let offered = $state<{
    kinds: string[];
    genres: string[];
    ratings: string[];
    years: number[];
    collections: FilmCollection[];
  }>();
  /** Why that isn't known. */
  let unoffered = $state<string | null>(null);
  /** The playlists (D189) rather than its titles, or its collections when it has some. */
  const view = $derived.by(() => {
    const asked = page.url.searchParams.get('view');
    return asked === 'playlists' || (asked === 'collections' && offered?.collections.length !== 0) ? asked : '';
  });
  const views = $derived([
    ['', 'All'],
    ...(offered?.collections.length ? [['collections', 'Collections']] : []),
    ['playlists', 'Playlists'],
  ]);
  let error = $state<string | null>(null);
  let loading = $state(true);

  let chosen = $state<Chosen>({
    ...nothingChosen,
    genre: page.url.searchParams.get('genre') ?? '',
  });
  export const snapshot: Snapshot<Chosen> = {
    capture: () => $state.snapshot(chosen),
    restore: (was) => {
      chosen = { ...nothingChosen, ...was };
      // A page that has just opened asks once it knows what it is.
      if (libraryKind && !shelf) void load();
    },
  };
  const narrowed = $derived(FILTERS.some((name) => chosen[name]));
  /** What an empty list says, in the apps' words. */
  const nothing = $derived.by(() => {
    const on = FILTERS.filter((name) => chosen[name]).join();
    if (on === 'unwatched') return 'Everything here is watched.';
    if (on === 'favorite') return 'No favourites here yet.';
    if (on) return 'Nothing matches. Try clearing a filter.';
    return `No titles here yet.${session.me?.user.is_admin ? ' Scan the library from Server → Library.' : ''}`;
  });

  function toggle(name: 'unwatched' | 'favorite') {
    chosen[name] = chosen[name] ? '' : 'true';
    void load();
  }

  function clear() {
    for (const name of FILTERS) chosen[name] = '';
    void load();
  }

  // Only the rows on the screen are drawn, and a few more either way: every
  // poster of a large library takes seconds (R25-73). The grid is as high as
  // if they all were.
  const SPARE = 3;
  let grid: HTMLDivElement | null = $state(null);
  let width = $state(0);
  let columns = $state(1);
  /** A row's height, with the gap under it. */
  let row = $state(0);
  let first = $state(0);
  let last = $state(1);
  const rows = $derived(Math.ceil(items.length / columns));
  /** The first title on the screen. */
  let top = 0;

  async function look() {
    const poster = grid?.firstElementChild;
    if (!grid || !poster) return;
    const { gridTemplateColumns, rowGap } = getComputedStyle(grid);
    const across = gridTemplateColumns.split(' ').length;
    const height = poster.getBoundingClientRect().height + parseFloat(rowGap);
    let above = -grid.getBoundingClientRect().top;
    // Turning a phone keeps that title there.
    const turned = across !== columns && top > 0;
    if (turned) above = Math.floor(top / across) * height;
    else top = Math.max(0, Math.floor(above / height)) * across;
    columns = across;
    row = height;
    first = Math.max(0, Math.floor(above / height) - SPARE);
    last = Math.ceil((above + window.innerHeight) / height) + SPARE;
    if (!turned) return;
    await tick();
    window.scrollBy(0, grid.getBoundingClientRect().top + above);
  }

  $effect(() => {
    void [items, width, grid];
    untrack(() => void look());
  });

  // The letters down the side (D163), in title order only.
  const LETTERS = ['#', ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];

  async function jump(letter: string) {
    // As the server sorts them: "“Quoted” Film" stands at Q (R25-90).
    const found =
      letter === '#'
        ? 0
        : items.findIndex((i) => i.sort_title.localeCompare(letter, 'en', { sensitivity: 'base', ignorePunctuation: true }) >= 0);
    // Nothing from this letter on: the end of the library.
    const index = found < 0 ? items.length - 1 : found;
    first = Math.floor(index / columns);
    last = first + 1;
    await tick();
    grid?.children[index % columns]?.scrollIntoView({ block: 'start' });
    void look();
  }

  let asked = 0;

  async function load() {
    const mine = ++asked;
    loading = true;
    const params = new URLSearchParams({ sort: chosen.sort });
    for (const name of FILTERS) if (chosen[name]) params.set(name, chosen[name]);
    const { data, error: err } = await api<Item[]>(
      `/api/v1/libraries/${page.params.id}/items?${params}`,
    );
    // A slow answer to what was chosen before.
    if (mine !== asked) return;
    loading = false;
    error = data ? null : (err ?? 'Could not load this library.');
    if (data) {
      items = data;
      first = top = 0;
    }
  }

  async function loadFilters() {
    const { data, error: err } = await api<typeof offered>(`/api/v1/libraries/${page.params.id}/filters`);
    if (data) offered = data;
    else unoffered = err ?? 'Could not load the collections.';
  }

  // Audiobooks libraries list books instead (Phase 10, AB5),
  // podcasts libraries their shows (POD6), and music libraries their
  // albums (D147); the library's kind decides
  // which view this page is.
  let libraryKind = $state<string | null>(null);
  const shelf = $derived(['audiobooks', 'podcasts', 'music'].includes(libraryKind ?? ''));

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
    if (shelf) return;
    void loadFilters();
    void load();
  });
</script>

<svelte:window onscroll={look} onresize={look} />

{#snippet choose()}
  <nav class="choices views" aria-label="Browse this library by">
    {#each views as [id, label] (id)}
      <a
        href={id ? `?view=${id}` : '?'}
        aria-current={view === id ? 'page' : undefined}
        data-sveltekit-replacestate
        data-sveltekit-noscroll>{label}</a
      >
    {/each}
  </nav>
{/snippet}

{#if libraryKind === 'audiobooks'}
  <BookShelf libraryId={page.params.id ?? ''} bind:chosen />
{:else if libraryKind === 'podcasts'}
  <PodcastShelf libraryId={page.params.id ?? ''} bind:chosen />
{:else if libraryKind === 'music'}
  <MusicShelf libraryId={page.params.id ?? ''} bind:chosen />
{:else if libraryKind === null}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else}
    <p class="dim">Loading…</p>
  {/if}
{:else if view === 'playlists'}
  {@render choose()}
  <PlaylistsRow libraryId={page.params.id ?? ''} kind="videos" />
{:else if view}
  {@render choose()}
  {#if offered}
    <div class="grid">
      {#each offered.collections as c (c.id)}
        <ListTile
          tall
          href={`/film-collection/${c.id}`}
          name={c.name}
          sub={`${c.film_count} films`}
          covers={c.picture ? [artworkUrl(c.picture)] : []}
        />
      {/each}
    </div>
  {:else if unoffered}
    <p class="error" role="alert">{unoffered}</p>
  {:else}
    <p class="dim">Loading…</p>
  {/if}
{:else}
  {@render choose()}
  <div class="toolbar">
    <div class="choices" role="group" aria-label="Sort">
      {#each SORTS as [id, label] (id)}
        <button type="button" aria-pressed={chosen.sort === id} onclick={() => { chosen.sort = id; void load(); }}>{label}</button>
      {/each}
    </div>
    <div class="choices" role="group" aria-label="Filters">
      <button type="button" aria-pressed={!!chosen.unwatched} onclick={() => toggle('unwatched')}>Unwatched</button>
      <button type="button" aria-pressed={!!chosen.favorite} onclick={() => toggle('favorite')}>Favourites</button>
      {#if offered}
        {#if offered.kinds.length > 1}
          <Pick name="Type" all="All types" bind:value={chosen.kind} options={[['movie', 'Movies'], ['series', 'Series']]} onchange={load} />
        {/if}
        <Pick name="Genre" all="All genres" bind:value={chosen.genre} options={offered.genres} onchange={load} />
        <Pick name="Rating" all="All ratings" bind:value={chosen.rating} options={offered.ratings} onchange={load} />
        <Pick name="Year" all="All years" bind:value={chosen.year} options={offered.years.map(String)} onchange={load} />
      {/if}
      {#if narrowed}<button type="button" class="clear" onclick={clear}>Clear</button>{/if}
    </div>
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if loading}
    <p class="dim">Loading…</p>
  {:else if items.length === 0}
    <p class="dim">{nothing}</p>
  {:else}
    {#if chosen.sort === 'title'}
      <nav class="letters" aria-label="Jump to a letter">
        {#each LETTERS as letter (letter)}
          <button aria-label={letter === '#' ? 'Go to the start' : `Go to ${letter}`} onclick={() => jump(letter)}>{letter}</button>
        {/each}
      </nav>
    {/if}
    <div
      class="grid"
      class:lettered={chosen.sort === 'title'}
      style:padding-block={`${first * row}px ${Math.max(0, rows - last) * row}px`}
      bind:this={grid}
      bind:clientWidth={width}
    >
      {#each items.slice(first * columns, last * columns) as item (item.id)}
        <Poster {item} />
      {/each}
    </div>
  {/if}
{/if}

<style>
  .views {
    margin: 1rem 0;
  }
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
</style>
