<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import Poster from '$lib/Poster.svelte';
  import Feedback from '$lib/Feedback.svelte';
  import Rail from '$lib/Rail.svelte';
  import WatchedMark from '$lib/WatchedMark.svelte';
  import SegmentEditor from '$lib/SegmentEditor.svelte';
  import { session } from '$lib/session.svelte';
  import {
    backdropUrl,
    airedDate,
    episodeLabel,
    episodeNumbers,
    formatBytes,
    formatDurationMs,
    watchedLabel,
    type Item,
    type ItemDetail,
    type RecommendationRow,
    type UserState,
  } from '$lib/types';

  let detail = $state<ItemDetail | null>(null);
  let related = $state<Item[]>([]);
  /** The episode a show's Play button opens. */
  let next = $state<Item | null>(null);
  let error = $state<string | null>(null);
  /** The edition chosen here (D158), by its file. */
  let edition = $state<string | null>(null);
  let seasons = $state<Record<string, Item[]>>({});

  async function mark(body: { played?: boolean; favorite?: boolean }) {
    if (!detail) return;
    const { data } = await api<UserState>(`/api/v1/items/${detail.id}/mark`, {
      method: 'POST',
      body: JSON.stringify(body),
    });
    if (data && detail) detail = { ...detail, user_state: data };
  }
  let openSeason = $state<string | null>(null);

  async function load(id: string) {
    detail = null;
    related = [];
    next = null;
    seasons = {};
    openSeason = null;
    const { data, error: err } = await api<ItemDetail>(`/api/v1/items/${id}`);
    // Books have their own page (Phase 10, AB5); links from Now
    // Playing or Activity that land here move on to it.
    if (data?.kind === 'audiobook') {
      void goto(`/book/${data.id}`, { replaceState: true });
      return;
    }
    if (data) {
      detail = data;
      edition = data.editions.find((e) => e.selected)?.file_id ?? null;
      if (data.kind === 'series') {
        const left = await api<Item[]>(`/api/v1/items/${id}/next-episodes`);
        if (page.params.id === id) next = left.data?.[0] ?? null;
      }
      if (data.kind === 'movie' || data.kind === 'series') {
        const result = await api<RecommendationRow[]>(`/api/v1/recommendations?seed=${id}`);
        if (page.params.id === id) related = result.data?.[0]?.items ?? [];
      } else related = data.similar;
    }
    else error = err ?? 'Could not load that item.';
  }

  onMount(() => load(page.params.id ?? ''));

  $effect(() => {
    const id = page.params.id;
    if (id && detail && detail.id !== id) void load(id);
  });

  const hasBackdrop = $derived(
    detail?.images.some(
      (i) => i.kind === 'backdrop' && i.path !== '' && !i.path.startsWith('pending:'),
    ) ?? false,
  );

  async function toggleSeason(season: Item) {
    if (openSeason === season.id) {
      openSeason = null;
      return;
    }
    openSeason = season.id;
    if (!seasons[season.id]) {
      const { data } = await api<ItemDetail>(`/api/v1/items/${season.id}`);
      if (data) seasons = { ...seasons, [season.id]: data.children };
    }
  }
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !detail}
  <p class="dim">Loading…</p>
{:else}
  <div class="hero">
    {#if hasBackdrop}
      <img class="backdrop" src={backdropUrl(detail)} alt="" />
    {/if}
    <div class="hero-inner">
      <div class="poster-wrap"><Poster item={detail} controls={false} /></div>
      <div class="info">
        <h1>{detail.title}</h1>
        <p class="meta">
          {#if detail.year}<span>{detail.year}</span>{/if}
          {#if detail.content_rating}<span class="chip">{detail.content_rating}</span>{/if}
          {#if detail.vote_average}<span>★ {detail.vote_average.toFixed(1)}</span>{/if}
          {#if detail.metadata_status !== 'matched'}<span class="chip">{detail.metadata_status}</span>{/if}
        </p>
        {#if detail.genres.length}
          <p class="genres">
            {#each detail.genres as g (g)}<span class="chip">{g}</span>{/each}
          </p>
        {/if}
        {#if detail.overview}<p class="overview">{detail.overview}</p>{/if}
        <Feedback item={detail} />
        {#if detail.files.length > 0}
          <p class="actions">
            <a
              class="btn primary big"
              href={`/watch/${detail.id}${edition ? `?file=${edition}` : ''}`}
              >▶ {!detail.user_state?.played && detail.user_state?.position_ms ? 'Resume' : 'Play'}</a
            >
            {#if detail.editions.length}
              <select aria-label="Edition" bind:value={edition}>
                {#each detail.editions as e (e.file_id)}
                  <option value={e.file_id}
                    >{e.name ?? 'Standard'} · {formatDurationMs(e.duration_ms)}</option
                  >
                {/each}
              </select>
            {/if}
            <button
              class="btn"
              onclick={() => mark({ played: !(detail?.user_state?.played ?? false) })}
            >
              {detail.user_state?.played ? 'Mark unplayed' : 'Mark played'}
            </button>
            <button
              class="btn"
              aria-pressed={detail.user_state?.is_favorite ?? false}
              onclick={() => mark({ favorite: !(detail?.user_state?.is_favorite ?? false) })}
            >
              {detail.user_state?.is_favorite ? '★ Favourite' : '☆ Favourite'}
            </button>
          </p>
        {:else if detail.kind === 'series'}
          {#if next}
            <p class="actions">
              <a class="btn primary big" href={`/watch/${next.id}`}
                >▶ Play {episodeLabel(next.season_number, next.episode_number, null, next.episode_number_end, next.aired_on)}</a
              >
            </p>
          {:else}
            <p class="dim">Pick an episode below to play.</p>
          {/if}
        {/if}
      </div>
    </div>
  </div>

  {#if detail.cast.length}
    <h2>Cast</h2>
    <div class="cast">
      {#each detail.cast as member (member.name)}
        <div class="person">
          <strong>{member.name}</strong>
          {#if member.character_name}<span class="dim">as {member.character_name}</span>{/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if detail.kind === 'series' && detail.children.length}
    <h2>Episodes</h2>
    {#each detail.children as season (season.id)}
      <div class="season">
        <button class="season-head" onclick={() => toggleSeason(season)}>
          {season.title}
          <span class="dim">{watchedLabel(season) ?? ''} {openSeason === season.id ? '▾' : '▸'}</span>
        </button>
        {#if openSeason === season.id}
          {#if seasons[season.id]}
            <ul class="episodes">
              {#each seasons[season.id] as ep (ep.id)}
                <li>
                  <a href={`/item/${ep.id}`}>
                    {#if seasons[season.id].some((e) => e.wide_artwork)}
                      <span class="still">
                        {#if ep.wide_artwork}<img src={`/api/v1/${ep.wide_artwork}`} alt="" loading="lazy" />{/if}
                        <WatchedMark item={ep} />
                        {#if !ep.user_state?.played && ep.user_state?.position_ms && ep.duration_ms}
                          <span class="part" style={`width: ${Math.min(100, (ep.user_state.position_ms / ep.duration_ms) * 100)}%`}></span>
                        {/if}
                      </span>
                    {/if}
                    <span class="ep-num">{ep.aired_on
                        ? airedDate(ep.aired_on)
                        : ep.episode_number === null
                        ? ''
                        : episodeNumbers(ep.episode_number, ep.episode_number_end)}</span>
                    <span class="ep-title">{ep.aired_on && ep.title === airedDate(ep.aired_on) ? '' : ep.title}</span>
                    <span class="ep-state">
                      {#if !ep.available}<span class="error">Unavailable</span>{/if}
                      {[formatDurationMs(ep.duration_ms ?? null), watchedLabel(ep)].filter(Boolean).join(' · ')}
                    </span>
                  </a>
                </li>
              {/each}
            </ul>
          {:else}
            <p class="dim">Loading episodes…</p>
          {/if}
        {/if}
      </div>
    {/each}
  {/if}

  {#if detail.files.length}
    <h2>Files</h2>
    {#each detail.files as file (file.id)}
      <div class="file">
        <p class="file-name">{file.relative_path}</p>
        <p class="dim">
          {file.container ?? 'unknown container'} · {formatBytes(file.size_bytes)} · {formatDurationMs(
            file.duration_ms,
          )}
          {#if file.probe_error}<span class="error">probe failed: {file.probe_error}</span>{/if}
        </p>
        <p class="dim streams">
          {#each file.streams as s (s.stream_index)}
            <span class="chip">
              {s.kind}
              {s.codec ?? ''}{#if s.width} {s.width}×{s.height}{/if}{#if s.hdr_format}
                {s.hdr_format}{/if}{#if s.language} {s.language}{/if}
            </span>
          {/each}
          {#each file.subtitles as sub (sub.path ?? sub.stream_index)}
            <span class="chip">
              sub {sub.language ?? '?'}{#if sub.is_forced} forced{/if}{#if sub.is_sdh} SDH{/if}
              ({sub.source})
            </span>
          {/each}
        </p>
      </div>
    {/each}
  {/if}

  <!-- SEG4 (D21): admins edit the segments of anything with a playable
       file, movies included. The API answers 404 to everyone else. -->
  {#if session.me?.user.is_admin && detail.files.some((f) => f.available)}
    <SegmentEditor itemId={detail.id} itemKind={detail.kind} />
  {/if}

  <Rail title={`More like ${detail.title}`} items={related} recommendations />
{/if}

<style>
  .hero {
    position: relative;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg-raise);
    border: 1px solid var(--line);
  }
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.32;
  }
  .hero-inner {
    position: relative;
    display: flex;
    gap: 1.6rem;
    padding: 1.6rem;
    flex-wrap: wrap;
  }
  .poster-wrap {
    width: 200px;
    flex: 0 0 auto;
  }
  .actions select {
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.55rem 0.8rem;
    max-width: 100%;
  }
  .info {
    flex: 1 1 320px;
    min-width: 0;
  }
  .info h1 {
    margin: 0.2rem 0 0.6rem;
    font-size: 2rem;
  }
  .meta {
    display: flex;
    gap: 0.8rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .genres {
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  .overview {
    max-width: 65ch;
  }
  .big {
    font-size: 1.1rem;
    padding: 0.7rem 1.6rem;
  }
  .actions {
    display: flex;
    gap: 0.6rem;
    flex-wrap: wrap;
    align-items: center;
  }
  .cast {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 0.7rem;
  }
  .person {
    display: grid;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.6rem 0.8rem;
  }
  .season {
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    margin-bottom: 0.6rem;
    background: var(--bg-raise);
  }
  .season-head {
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    padding: 0.8rem 1rem;
    cursor: pointer;
    font-size: 1rem;
    display: flex;
    justify-content: space-between;
  }
  .episodes {
    list-style: none;
    margin: 0;
    padding: 0 1rem 0.8rem;
  }
  .episodes a {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.45rem 0.2rem;
    border-top: 1px solid var(--line);
  }
  .episodes a:hover {
    color: var(--accent);
  }
  .still {
    position: relative;
    flex: 0 0 9rem;
    aspect-ratio: 16 / 9;
    border-radius: 0.5rem;
    overflow: hidden;
    background: linear-gradient(160deg, #2a3350, #171c2a);
  }
  .still img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .part {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 4px;
    background: var(--accent);
  }
  .ep-title {
    flex: 1 1 auto;
    min-width: 0;
  }
  .ep-state {
    color: var(--text-dim);
    font-size: 0.85rem;
    text-align: right;
  }
  .ep-num {
    color: var(--text-dim);
    min-width: 1.6rem;
    white-space: nowrap;
  }
  .file {
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.8rem 1rem;
    margin-bottom: 0.7rem;
  }
  .file-name {
    margin: 0 0 0.3rem;
    font-family: ui-monospace, monospace;
    font-size: 0.9rem;
    word-break: break-all;
  }
  .file p {
    margin: 0.2rem 0;
  }
  .streams {
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  @media (max-width: 640px) {
    .still {
      flex-basis: 6.5rem;
    }
    .poster-wrap {
      width: 130px;
    }
    .info h1 {
      font-size: 1.5rem;
    }
  }
</style>
