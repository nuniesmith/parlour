<script lang="ts">
  // A music library's page (D147): its albums, artists, songs and playlists, picked
  // with `?view=`; `&genre=` narrows the albums.
  import { untrack } from 'svelte';
  import { page } from '$app/state';
  import { api } from './api';
  import AlbumGrid from './AlbumGrid.svelte';
  import ListTile from './ListTile.svelte';
  import Pick from './Pick.svelte';
  import PlaylistsRow from './PlaylistsRow.svelte';
  import TrackList from './TrackList.svelte';
  import type { Album, Artist, Track } from './music';
  import { music, playerQuery } from './musicPlayer.svelte';
  import { posterUrl } from './types';

  let { libraryId }: { libraryId: string } = $props();

  type View = 'albums' | 'artists' | 'songs' | 'playlists';
  const VIEWS: { id: View; label: string }[] = [
    { id: 'albums', label: 'Albums' },
    { id: 'artists', label: 'Artists' },
    { id: 'songs', label: 'Songs' },
    { id: 'playlists', label: 'Playlists' },
  ];
  const PAGE = 100;

  const view = $derived<View>(
    VIEWS.find((v) => v.id === page.url.searchParams.get('view'))?.id ?? 'albums',
  );
  let genre = $state(page.url.searchParams.get('genre') ?? '');
  let genres = $state<{ name: string; album_count: number }[]>([]);
  let q = $state('');
  let albumSort = $state('title');
  let songSort = $state('title');
  let liked = $state(false);

  let albums = $state<Album[]>([]);
  let artists = $state<Artist[]>([]);
  let songs = $state<Track[]>([]);
  let more = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let sentinel = $state<HTMLDivElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let asked = 0;

  /** What the lists and Shuffle share. */
  function filters(): URLSearchParams {
    const params = new URLSearchParams({ library_id: libraryId });
    if (q.trim()) params.set('q', q.trim());
    if (view === 'albums' && genre) params.set('genre', genre);
    if (view === 'songs' && liked) params.set('liked', 'true');
    return params;
  }

  async function load(from = 0) {
    const mine = ++asked;
    const showing = view;
    more = false;
    if (showing === 'playlists') return;
    loading = true;
    const params = filters();
    if (showing !== 'artists') {
      params.set('sort', showing === 'albums' ? albumSort : songSort);
      params.set('limit', String(PAGE));
      params.set('offset', String(from));
    }
    const path =
      showing === 'albums' ? 'albums' : showing === 'artists' ? 'artists' : 'tracks';
    const player = showing === 'songs' ? `&${playerQuery()}` : '';
    const { data, error: failed } = await api<(Album | Artist | Track)[]>(
      `/api/v1/music/${path}?${params}${player}`,
    );
    if (mine !== asked) return;
    loading = false;
    error = data ? null : (failed ?? 'Could not load the music.');
    if (!data) return;
    more = showing !== 'artists' && data.length === PAGE;
    if (showing === 'artists') artists = data as Artist[];
    else if (showing === 'albums') albums = join(from ? albums : [], data as Album[]);
    else songs = join(from ? songs : [], data as Track[]);
  }

  /** A scan between two pages can move an entry into both. */
  function join<T extends { id: string }>(have: T[], got: T[]): T[] {
    const ids = new Set(have.map((x) => x.id));
    return [...have, ...got.filter((x) => !ids.has(x.id))];
  }

  function searchSoon() {
    clearTimeout(timer);
    timer = setTimeout(load, 250);
  }

  let shuffling = $state(false);
  async function shuffle() {
    shuffling = true;
    const params = filters();
    // The text narrows albums by their own title, not their songs'.
    if (view !== 'songs') params.delete('q');
    params.set('sort', 'random');
    params.set('limit', '200');
    const { data } = await api<Track[]>(`/api/v1/music/tracks?${params}&${playerQuery()}`);
    shuffling = false;
    if (data) music.play(data);
  }

  $effect(() => {
    void view;
    void libraryId;
    untrack(() => void load());
    return () => clearTimeout(timer);
  });

  $effect(() => {
    void api<typeof genres>(`/api/v1/music/genres?library_id=${libraryId}`).then((r) => {
      if (r.data) genres = r.data;
    });
  });

  $effect(() => {
    if (!sentinel) return;
    const seen = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting) || loading) return;
        void load(view === 'albums' ? albums.length : songs.length);
      },
      { rootMargin: '600px' },
    );
    seen.observe(sentinel);
    return () => seen.disconnect();
  });

  const count = $derived(
    view === 'albums' ? albums.length : view === 'artists' ? artists.length : songs.length,
  );
  const empty = $derived(
    q.trim() || (view === 'albums' && genre)
      ? 'Nothing matches.'
      : view === 'songs' && liked
        ? 'No liked songs yet. Press ♡ on a song to keep it here.'
        : view === 'songs' && songSort !== 'title'
          ? 'Nothing played yet.'
          : view === 'albums' && albumSort === 'played'
            ? 'Nothing played yet.'
            : 'No music yet. Scan the library from Server → Library.',
  );
</script>

<nav class="choices views" aria-label="Browse this library by">
  {#each VIEWS as v (v.id)}
    <a
      href={v.id === 'albums' ? '?' : `?view=${v.id}`}
      aria-current={view === v.id ? 'page' : undefined}
      data-sveltekit-replacestate
      data-sveltekit-noscroll>{v.label}</a
    >
  {/each}
</nav>

{#if view === 'playlists'}
  <PlaylistsRow {libraryId} kind="music" />
{:else}
<div class="toolbar">
  <input
    class="find"
    type="search"
    bind:value={q}
    oninput={searchSoon}
    placeholder={view === 'albums' ? 'Album title' : view === 'artists' ? 'Artist name' : 'Song title'}
    aria-label={`Find ${view}`}
  />
  {#if view !== 'artists' && count > 0}
    <button type="button" class="btn primary" disabled={shuffling} onclick={() => void shuffle()}
      >{view === 'albums' && genre ? `Shuffle ${genre}` : 'Shuffle'}</button
    >
  {/if}
  {#if view === 'albums'}
    <select class="pick" aria-label="Sort" bind:value={albumSort} onchange={() => void load()}>
      <option value="title">Title</option>
      <option value="artist">Artist</option>
      <option value="year">Newest</option>
      <option value="added">Recently added</option>
      <option value="played">Recently played</option>
    </select>
    <Pick name="Genre" all="All genres" bind:value={genre} options={genres.map((g) => g.name)} onchange={() => void load()} />
  {:else if view === 'songs'}
    <select class="pick" aria-label="Sort" bind:value={songSort} onchange={() => void load()}>
      <option value="title">Title</option>
      <option value="played">Recently played</option>
      <option value="most_played">Most played</option>
    </select>
    <div class="choices">
      <button type="button" aria-pressed={liked} onclick={() => { liked = !liked; void load(); }}>Liked</button>
    </div>
  {/if}
</div>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if loading && count === 0}
  <p class="dim">Loading…</p>
{:else if count === 0}
  <p class="dim">{empty}</p>
{:else if view === 'albums'}
  <AlbumGrid {albums} />
{:else if view === 'artists'}
  <div class="grid">
    {#each artists as a (a.id)}
      <ListTile
        round
        href={`/artist/${a.id}`}
        name={a.name}
        sub={`${a.album_count} ${a.album_count === 1 ? 'album' : 'albums'}`}
        covers={a.cover_item_id ? [posterUrl(a.cover_item_id)] : []}
      />
    {/each}
  </div>
{:else}
  <TrackList tracks={songs} />
{/if}
{#if more && !error}
  <div bind:this={sentinel} class="sentinel" aria-hidden="true"></div>
{/if}
{/if}

<style>
  .views {
    margin-bottom: 1rem;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
    margin-bottom: 1.2rem;
  }
  .sentinel {
    height: 1px;
  }
</style>
