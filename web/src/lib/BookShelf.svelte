<script lang="ts">
  // An audiobooks library's page (Phase 10, AB5): the books this
  // profile can reach, with cover, authors and where it is in each.
  // AB7 adds two more views of the same library, picked with
  // `?view=`: its series (each a page of books in sequence order) and
  // its authors (each a page of their books).
  // AB8 adds the library's Home (the default view, as Audiobookshelf
  // opens a library): its book shelves (D29), in the order and with the
  // visibility the profile chose in Preferences → Home Screen.
  // POD8 (D35) adds Collections (UI-AUDIO-REFERENCE §4.2): the library's
  // shared collections, which admins make, beside this profile's own
  // playlists.
  import { untrack } from 'svelte';
  import { page } from '$app/state';
  import { api } from './api';
  import AudioShelf from './AudioShelf.svelte';
  import BookGrid from './BookGrid.svelte';
  import type { Chosen } from './chosen';
  import ListTile from './ListTile.svelte';
  import PlaylistsRow from './PlaylistsRow.svelte';
  import { session } from './session.svelte';
  import {
    AUDIO_RAILS,
    isAudioRail,
    posterUrl,
    type AudioRail,
    type AudioShelves,
    type Author,
    type Book,
    type CollectionSummary,
    type Series,
  } from './types';

  let { libraryId, chosen = $bindable() }: { libraryId: string; chosen: Chosen } = $props();

  type View = 'home' | 'books' | 'series' | 'authors' | 'collections';
  const VIEWS: { id: View; label: string }[] = [
    { id: 'home', label: 'Home' },
    { id: 'books', label: 'Books' },
    { id: 'series', label: 'Series' },
    { id: 'authors', label: 'Authors' },
    { id: 'collections', label: 'Collections' },
  ];
  const view = $derived<View>(
    (VIEWS.find((v) => v.id === page.url.searchParams.get('view'))?.id ?? 'home') as View,
  );

  // The shelves in the profile's Home Screen order, minus hidden ones.
  const shelfOrder = $derived<AudioRail[]>(
    (
      session.me?.active_profile?.home_rails ??
      AUDIO_RAILS.map((id) => ({ id, visible: true }))
    )
      .filter((r) => r.visible)
      .map((r) => r.id)
      .filter(isAudioRail),
  );
  let shelves = $state<AudioShelves | null>(null);
  const shelvesEmpty = $derived(
    !!shelves &&
      shelves.continue_listening.length +
        shelves.continue_series.length +
        shelves.recently_added.length +
        shelves.recent_series.length +
        shelves.discover.length +
        shelves.listen_again.length +
        shelves.newest_authors.length ===
        0,
  );

  let books = $state<Book[]>([]);
  let series = $state<Series[]>([]);
  let authors = $state<Author[]>([]);
  let collections = $state<CollectionSummary[] | null>(null);
  let newCollection = $state('');
  let collectionError = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  const q = $derived(chosen.q.trim());
  let timer: ReturnType<typeof setTimeout> | undefined;

  const shown = $derived(
    view === 'books' ? books.length : view === 'series' ? series.length : authors.length,
  );

  async function loadShelves() {
    const r = await api<AudioShelves>(
      `/api/v1/audiobooks/home?library_id=${encodeURIComponent(libraryId)}`,
    );
    if (r.data) shelves = r.data;
    return r.data ? null : (r.error ?? 'Could not load the shelves.');
  }

  let asked = 0;

  async function load() {
    const mine = ++asked;
    loading = true;
    const params = new URLSearchParams({ library_id: libraryId });
    if (q) params.set('q', q);
    let failed: string | null = null;
    if (view === 'home') {
      failed = await loadShelves();
    } else if (view === 'collections') {
      failed = await loadCollections();
    } else if (view === 'series') {
      const r = await api<Series[]>(`/api/v1/series?${params}`);
      if (mine !== asked) return;
      if (r.data) series = r.data;
      else failed = r.error ?? 'Could not load the series.';
    } else if (view === 'authors') {
      const r = await api<Author[]>(`/api/v1/authors?${params}`);
      if (mine !== asked) return;
      if (r.data) authors = r.data;
      else failed = r.error ?? 'Could not load the authors.';
    } else {
      params.set('sort', chosen.sort);
      const r = await api<Book[]>(`/api/v1/audiobooks?${params}`);
      if (mine !== asked) return;
      if (r.data) books = r.data;
      else failed = r.error ?? 'Could not load the books.';
    }
    if (mine !== asked) return;
    loading = false;
    error = failed;
  }

  async function loadCollections() {
    const r = await api<CollectionSummary[]>(
      `/api/v1/collections?library_id=${encodeURIComponent(libraryId)}`,
    );
    if (r.data) collections = r.data;
    return r.data ? null : (r.error ?? 'Could not load the collections.');
  }

  async function createCollection(e: SubmitEvent) {
    e.preventDefault();
    const name = newCollection.trim();
    if (!name) return;
    const r = await api('/api/v1/admin/collections', {
      method: 'POST',
      body: JSON.stringify({ library_id: libraryId, name }),
    });
    if (r.status === 201) {
      newCollection = '';
      collectionError = null;
      await loadCollections();
    } else collectionError = r.error ?? 'Could not make the collection.';
  }

  function searchSoon() {
    clearTimeout(timer);
    timer = setTimeout(load, 250);
  }

  $effect(() => {
    void libraryId;
    void view;
    void chosen;
    untrack(() => void load());
    return () => clearTimeout(timer);
  });

  function initials(name: string): string {
    return name
      .split(/\s+/)
      .filter(Boolean)
      .map((w) => w.charAt(0).toUpperCase())
      .slice(0, 2)
      .join('');
  }

  function plural(n: number, one: string): string {
    return `${n} ${one}${n === 1 ? '' : 's'}`;
  }

  const placeholder = $derived(
    view === 'series' ? 'Series name' : view === 'authors' ? 'Author name' : 'Title, author, narrator or series',
  );
  const empty = $derived(
    q
      ? `No ${view === 'books' ? 'book' : view === 'series' ? 'series' : 'author'} matches that search.`
      : view === 'books'
        ? `No books yet.${session.me?.user.is_admin ? ' Scan the library from Server → Library.' : ''}`
        : view === 'series'
          ? 'No series yet. Series come from a book’s Author/Series/Title folder or its tags.'
          : 'No authors yet.',
  );
</script>

<nav class="choices views" aria-label="Browse this library by">
  {#each VIEWS as v (v.id)}
    <a
      href={v.id === 'home' ? '?' : `?view=${v.id}`}
      aria-current={view === v.id ? 'page' : undefined}
      data-sveltekit-replacestate
      data-sveltekit-noscroll>{v.label}</a
    >
  {/each}
</nav>

{#if view !== 'home' && view !== 'collections'}
<div class="toolbar" role="group" aria-label="Find in this library">
  <input class="find" type="search" {placeholder} aria-label={placeholder} bind:value={chosen.q} oninput={searchSoon} />
  {#if view === 'books'}
    <select class="pick" aria-label="Sort" bind:value={chosen.sort} onchange={load}>
      <option value="title">Title</option>
      <option value="added">Recently added</option>
      <option value="recent">Recently listened</option>
    </select>
  {/if}
</div>
{/if}

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if view === 'home'}
  {#if !shelves}
    <p class="dim">Loading…</p>
  {:else if shelvesEmpty}
    <p class="dim">
      Nothing on the shelves yet. Books show up here once the library has been scanned — see
      <a href="?view=books">Books</a>.
    </p>
  {:else}
    {#each shelfOrder as id (id)}
      <AudioShelf {id} {shelves} {libraryId} inLibrary onchanged={loadShelves} />
    {/each}
  {/if}
{:else if view === 'collections'}
  <section aria-label="Collections">
    <h2>Collections</h2>
    <p class="dim small">Shared with everyone who can open this library.</p>
    {#if session.me?.user.is_admin}
      <form class="new" onsubmit={createCollection}>
        <input
          type="text"
          placeholder="New collection"
          maxlength="200"
          bind:value={newCollection}
          aria-label="New collection name"
        />
        <button class="btn small primary" type="submit" disabled={!newCollection.trim()}
          >Create</button
        >
      </form>
      {#if collectionError}<p class="error" role="alert">{collectionError}</p>{/if}
    {/if}
    {#if collections === null}
      <p class="dim">Loading…</p>
    {:else if collections.length === 0}
      <p class="dim">
        No collections yet.{session.me?.user.is_admin
          ? ' Make one here, or use “Add to collection” on a book.'
          : ' An administrator makes them.'}
      </p>
    {:else}
      <ul class="grid tiles">
        {#each collections as c (c.id)}
          <li>
            <ListTile
              href={`/collection/${c.id}`}
              name={c.name}
              sub={plural(c.book_count, 'book')}
              covers={c.covers}
            />
          </li>
        {/each}
      </ul>
    {/if}
  </section>
  <PlaylistsRow {libraryId} kind="audiobooks" />
{:else if loading && shown === 0}
  <p class="dim">Loading…</p>
{:else if shown === 0}
  <p class="dim">{empty}</p>
{:else if view === 'books'}
  <BookGrid {books} />
{:else if view === 'series'}
  <ul class="grid tiles">
    {#each series as s (s.id)}
      <li>
        <a class="tile-link" href={`/series/${s.id}`}>
          <span class="cover">
            {#if s.cover_book_id}
              <img src={posterUrl(s.cover_book_id)} alt="" loading="lazy" />
            {:else}
              <span class="stand-in" aria-hidden="true">{s.name.charAt(0).toUpperCase()}</span>
            {/if}
            <span class="count">{s.book_count}</span>
          </span>
          <span class="name">{s.name}</span>
          <span class="dim small">
            {plural(s.book_count, 'book')}{s.finished_count > 0
              ? ` · ${s.finished_count} finished`
              : ''}
          </span>
        </a>
      </li>
    {/each}
  </ul>
{:else}
  <ul class="grid tiles">
    {#each authors as a (a.id)}
      <li>
        <a class="tile-link" href={`/author/${a.id}?library_id=${libraryId}`}>
          <span class="cover round">
            <span class="stand-in" aria-hidden="true">{initials(a.name)}</span>
          </span>
          <span class="name">{a.name}</span>
          <span class="dim small">{plural(a.book_count, 'book')}</span>
        </a>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .views {
    margin-top: 1rem;
  }
  .toolbar {
    display: flex;
    gap: 0.6rem;
    flex-wrap: wrap;
    align-items: center;
    margin: 1rem 0 1.4rem;
  }
  .tiles {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .tile-link {
    display: grid;
    gap: 0.2rem;
    color: inherit;
    text-decoration: none;
  }
  .cover {
    position: relative;
    display: block;
    aspect-ratio: 1;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg-raise);
    border: 1px solid var(--line);
  }
  .cover.round {
    border-radius: 50%;
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .count {
    position: absolute;
    top: 0.4rem;
    right: 0.4rem;
    background: rgba(0, 0, 0, 0.7);
    color: #fff;
    font-size: 0.75rem;
    padding: 0.1rem 0.45rem;
    border-radius: 0.3rem;
  }
  .tile-link:hover .cover,
  .tile-link:focus-visible .cover {
    outline: 2px solid var(--accent);
  }
  .name {
    font-weight: 600;
    line-height: 1.25;
    margin-top: 0.3rem;
  }
  .small {
    font-size: 0.82rem;
  }
  h2 {
    font-size: 1.15rem;
    margin: 1rem 0 0.2rem;
  }
  .new {
    display: flex;
    gap: 0.4rem;
    margin: 0.4rem 0 0.8rem;
    max-width: 28rem;
  }
  .new input {
    flex: 1;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.35rem 0.5rem;
    color: var(--text);
  }
</style>
