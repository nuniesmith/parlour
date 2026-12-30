<script lang="ts">
  import { untrack } from 'svelte';
  import type { Snapshot } from '@sveltejs/kit';
  import { afterNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import Poster from '$lib/Poster.svelte';
  import Rail from '$lib/Rail.svelte';
  import {
    clearSearches,
    committable,
    forgetSearch,
    loadRecent,
    recent,
    recordSearch,
  } from '$lib/recentSearches.svelte';
  import AlbumGrid from '$lib/AlbumGrid.svelte';
  import ListTile from '$lib/ListTile.svelte';
  import type { MusicHits } from '$lib/music';
  import TrackList from '$lib/TrackList.svelte';
  import { session } from '$lib/session.svelte';
  import ShowArt from '$lib/ShowArt.svelte';
  import { hitHref, type TranscriptHit } from '$lib/transcripts';
  import { formatDate, formatDurationMs, posterUrl, type Item, type RailItem } from '$lib/types';

  interface PersonHit {
    id: string;
    name: string;
    items: Item[];
  }
  interface PodcastHit {
    id: string;
    title: string;
    author: string | null;
    artwork_url: string | null;
  }
  interface ChannelHit {
    id: string;
    library_id: string;
    number: string | null;
    name: string;
    logo_url: string | null;
  }
  interface SearchData {
    items: Item[];
    people: PersonHit[];
    episodes: RailItem[];
    podcasts: PodcastHit[];
    channels: ChannelHit[];
    stations: ChannelHit[];
    music: MusicHits;
  }

  const found = (r: SearchData) =>
    r.items.length + r.people.length + r.episodes.length + r.podcasts.length +
    r.channels.length + r.stations.length +
    r.music.artists.length + r.music.albums.length + r.music.tracks.length;

  let q = $state('');
  let results = $state<SearchData | null>(null);
  /** What podcast transcripts say; its own request, `null` until it is in. */
  let said = $state<TranscriptHit[] | null>(null);
  let searching = $state(false);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function run(delay: number) {
    if (timer) clearTimeout(timer);
    const query = q.trim();
    if (query.length < 2) {
      searching = false;
      error = null;
      results = null;
      said = null;
      return;
    }
    timer = setTimeout(async () => {
      searching = true;
      said = null;
      void searchTranscripts(query);
      const { data, error: err } = await api<SearchData>(`/api/v1/search?q=${encodeURIComponent(query)}`);
      // A newer keystroke or sidebar search may have superseded this one.
      if (query !== q.trim()) return;
      searching = false;
      results = data;
      error = data ? null : (err ?? 'Could not search.');
    }, delay);
  }

  async function searchTranscripts(query: string) {
    const { data } = await api<TranscriptHit[]>(
      `/api/v1/podcasts/transcript-search?q=${encodeURIComponent(query)}`,
    );
    if (query === q.trim()) said = data ?? [];
  }

  function onInput() {
    run(300);
  }

  // UI9: Enter commits the search — run it now and remember it.
  function onSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!committable(q)) return;
    run(0);
    void recordSearch(q);
  }

  // Opening a result commits the search that found it.
  function onResultClick(event: MouseEvent) {
    if (event.target instanceof Element && event.target.closest('a')) void recordSearch(q);
  }

  function rerun(query: string) {
    q = query;
    run(0);
    void recordSearch(query);
  }

  const profileId = $derived(session.me?.active_profile?.id ?? null);
  const recentItems = $derived(recent.profileId === profileId ? recent.items : []);
  const showRecent = $derived(!committable(q) && recentItems.length > 0);

  // The list is per profile; refetch when the page opens or the
  // active profile becomes known / changes.
  $effect(() => {
    if (profileId) void loadRecent();
  });

  // Back finds what was searched for last (R25-71).
  export const snapshot: Snapshot<string> = {
    capture: () => q,
    restore: (was) => {
      q = was;
      run(0);
    },
  };

  afterNavigate(({ type }) => {
    // Arriving with nothing to search for: start typing right away.
    if (type !== 'popstate' && page.url.searchParams.get('q') === null)
      document.getElementById('q')?.focus();
  });

  // `/search?q=…` (the sidebar search box) seeds the field and runs at once.
  $effect(() => {
    const fromUrl = page.url.searchParams.get('q');
    if (fromUrl === null) return;
    untrack(() => {
      q = fromUrl;
      run(0);
    });
  });
</script>

<form role="search" onsubmit={onSubmit}>
  <input
    id="q"
    class="find"
    type="search"
    bind:value={q}
    oninput={onInput}
    placeholder="Title, person or something said"
    aria-label="Title, person or something said"
    autocomplete="off"
    aria-keyshortcuts="/"
  />
</form>

{#if showRecent}
  <section class="recent" aria-labelledby="recent-heading">
    <div class="recent-head">
      <h2 id="recent-heading">Recent searches</h2>
      <button type="button" class="link" onclick={() => void clearSearches()}>Clear all</button>
    </div>
    <ul>
      {#each recentItems as r (r.id)}
        <li>
          <button type="button" class="again" onclick={() => rerun(r.query)}>{r.query}</button>
          <button
            type="button"
            class="forget"
            aria-label={`Remove "${r.query}" from recent searches`}
            title="Remove"
            onclick={() => void forgetSearch(r.id)}>×</button
          >
        </li>
      {/each}
    </ul>
  </section>
{/if}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="results" onclick={onResultClick}>
  {#if searching}
    <p class="dim">Searching…</p>
  {:else if error}
    <p class="error" role="alert">{error}</p>
  {:else if results}
    {#if found(results) === 0 && !said?.length}
      <p class="dim">{said ? `No matches for "${q}".` : 'Searching…'}</p>
    {/if}
    {#if results.items.length}
      <div class="grid">
        {#each results.items as item (item.id)}
          <Poster {item} />
        {/each}
      </div>
    {/if}
    {#if results.episodes.length}
      <Rail title="Episodes" items={results.episodes} />
    {/if}
    {#each results.people as person (person.id)}
      <Rail title={person.name} href={`/person/${person.id}`} items={person.items} />
    {/each}
    {#if results.music.artists.length}
      <section aria-labelledby="artists-heading">
        <h2 id="artists-heading">Artists</h2>
        <div class="grid">
          {#each results.music.artists as a (a.id)}
            <ListTile
              round
              href={`/artist/${a.id}`}
              name={a.name}
              sub={`${a.album_count} ${a.album_count === 1 ? 'album' : 'albums'}`}
              covers={a.cover_item_id ? [posterUrl(a.cover_item_id)] : []}
            />
          {/each}
        </div>
      </section>
    {/if}
    {#if results.music.albums.length}
      <section aria-labelledby="albums-heading">
        <h2 id="albums-heading">Albums</h2>
        <AlbumGrid albums={results.music.albums} />
      </section>
    {/if}
    {#if results.music.tracks.length}
      <section aria-labelledby="songs-heading">
        <h2 id="songs-heading">Songs</h2>
        <TrackList tracks={results.music.tracks} />
      </section>
    {/if}
    {#if results.podcasts.length}
      <section aria-labelledby="podcasts-heading">
        <h2 id="podcasts-heading">Podcasts</h2>
        <ul class="hits">
          {#each results.podcasts as p (p.id)}
            <li>
              <a href={`/podcast/${p.id}`}>
                <span class="logo">
                  {#if p.artwork_url}<img src={p.artwork_url} alt="" loading="lazy" />{:else}<span aria-hidden="true">{p.title.charAt(0)}</span>{/if}
                </span>
                <span class="name">
                  {p.title}
                  {#if p.author}<span class="sub dim">{p.author}</span>{/if}
                </span>
              </a>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if results.channels.length}
      <section aria-labelledby="channels-heading">
        <h2 id="channels-heading">Live TV</h2>
        <ul class="hits">
          {#each results.channels as ch (ch.id)}
            <li>
              <a href={`/watch/live/${ch.id}`} aria-label={`Watch ${ch.number ?? ''} ${ch.name}`.trim()}>
                <span class="logo">
                  {#if ch.logo_url}<img src={ch.logo_url} alt="" loading="lazy" />{:else}<span aria-hidden="true">{ch.name.charAt(0)}</span>{/if}
                </span>
                <span class="name">{#if ch.number}<span class="num dim">{ch.number}</span>{/if}{ch.name}</span>
              </a>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if results.stations.length}
      <section aria-labelledby="stations-heading">
        <h2 id="stations-heading">Radio</h2>
        <ul class="hits">
          {#each results.stations as st (st.id)}
            <li>
              <a href={`/radio?library=${st.library_id}&station=${st.id}`}>
                <span class="logo">
                  {#if st.logo_url}<img src={st.logo_url} alt="" loading="lazy" />{:else}<span aria-hidden="true">{st.name.charAt(0)}</span>{/if}
                </span>
                <span class="name">{st.name}</span>
              </a>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if said?.length}
      <section aria-labelledby="said-heading">
        <h2 id="said-heading">Said in podcasts</h2>
        <ul class="said">
          {#each said as hit (hit.episode_id)}
            <li>
              <a href={hitHref(hit)}>
                <span class="art"><ShowArt url={hit.artwork_url} title={hit.show_title} /></span>
                <span class="words">
                  <span class="episode">{hit.title}</span>
                  <span class="sub dim">
                    {[
                      hit.show_title,
                      formatDate(hit.published_at),
                      hit.start_ms !== null && `at ${formatDurationMs(hit.start_ms) || '0:00'}`,
                      hit.mentions > 1 && `${hit.mentions} mentions`,
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                  </span>
                  <span class="snippet">
                    {#if hit.speaker}<span class="dim">{hit.speaker}:</span>{' '}{/if}{#each hit.snippet as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
                  </span>
                </span>
              </a>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  {/if}
</div>

<style>
  form {
    margin: 0.4rem 0 1.4rem;
  }
  .results h2 {
    margin: 1.4rem 0 0.5rem;
    font-size: 1.05rem;
  }
  .hits {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
    gap: 0.5rem;
  }
  .hits a {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    padding: 0.45rem 0.6rem;
    border-radius: 8px;
    background: var(--bg-card);
    color: var(--text);
    text-decoration: none;
    min-height: 3.2rem;
  }
  .hits a:hover,
  .hits a:focus-visible {
    background: var(--bg-hover, var(--line));
  }
  .hits .logo {
    flex: none;
    width: 2.4rem;
    height: 2.4rem;
    border-radius: 6px;
    background: var(--line);
    display: grid;
    place-items: center;
    overflow: hidden;
    font-weight: 600;
  }
  .hits .logo img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .hits .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hits .num {
    margin-right: 0.45rem;
  }
  .hits .sub {
    display: block;
    font-size: 0.85rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .said {
    list-style: none;
    margin: 0;
    padding: 0;
    max-width: 52rem;
    display: grid;
    gap: 0.5rem;
  }
  .said a {
    display: grid;
    grid-template-columns: 3.5rem minmax(0, 1fr);
    gap: 0.8rem;
    padding: 0.6rem;
    border-radius: 8px;
    background: var(--bg-card);
    color: var(--text);
    text-decoration: none;
  }
  .said a:hover,
  .said a:focus-visible {
    background: var(--bg-hover, var(--line));
  }
  .words > span {
    display: block;
    overflow-wrap: anywhere;
  }
  .episode {
    font-weight: 600;
  }
  .said .sub {
    font-size: 0.85rem;
  }
  .snippet {
    margin-top: 0.25rem;
    font-size: 0.95rem;
    line-height: 1.45;
  }
  mark {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    color: inherit;
    border-radius: 0.2rem;
  }
  .recent {
    max-width: 34rem;
    margin-bottom: 1.6rem;
  }
  .recent-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 1rem;
  }
  .recent h2 {
    margin: 0 0 0.4rem;
  }
  .recent ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .recent li {
    display: flex;
    align-items: center;
    border-top: 1px solid var(--line);
  }
  .again {
    flex: 1;
    min-width: 0;
    min-height: 2.5rem;
    text-align: left;
    background: none;
    border: 0;
    padding: 0.4rem 0.6rem;
    cursor: pointer;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .again:hover {
    background: var(--bg-card);
  }
  .forget {
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    background: none;
    border: 0;
    border-radius: 50%;
    cursor: pointer;
    color: var(--text-dim);
    font-size: 1.2rem;
  }
  .forget:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  .link {
    background: none;
    border: 0;
    padding: 0.2rem 0;
    cursor: pointer;
    color: var(--text-dim);
    font-size: 0.85rem;
  }
  .link:hover {
    color: var(--text);
  }
</style>
