<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import AddToPlaylist from '$lib/AddToPlaylist.svelte';
  import Pill from '$lib/Pill.svelte';
  import Feedback from '$lib/Feedback.svelte';
  import ItemMatch from '$lib/ItemMatch.svelte';
  import ListTile from '$lib/ListTile.svelte';
  import Rail from '$lib/Rail.svelte';
  import WatchedMark from '$lib/WatchedMark.svelte';
  import SegmentEditor from '$lib/SegmentEditor.svelte';
  import Shelf from '$lib/Shelf.svelte';
  import { onTvChange, remote } from '$lib/remote.svelte';
  import { session } from '$lib/session.svelte';
  import {
    artworkUrl,
    episodeLabel,
    episodeNumbers,
    formatBytes,
    formatLength,
    posterUrl,
    watchedLabel,
    wideUrl,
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
  /** Why a mark isn't set, or a season isn't there. */
  let problem = $state<string | null>(null);
  /** The edition chosen here (D158), by its file. */
  let edition = $state<string | null>(null);
  let seasons = $state<Record<string, Item[]>>({});

  /** A show or season marks every episode in it (D165), so that asks first. */
  async function mark(item: Item, body: { played?: boolean; favorite?: boolean }) {
    const all = body.played !== undefined && ['series', 'season'].includes(item.kind);
    if (
      all &&
      !confirm(
        body.played
          ? `Mark all of “${item.title}” as watched? Every episode gets a tick, also the ones you haven’t seen.`
          : `Mark all of “${item.title}” as unwatched? Every episode loses its tick and starts from the beginning.`,
      )
    )
      return;
    const { data, error: err } = await api<UserState>(`/api/v1/items/${item.id}/mark`, {
      method: 'POST',
      body: JSON.stringify(body),
    });
    problem = data ? null : `Not saved. ${err ?? 'Try again.'}`;
    if (!data || !detail) return;
    if (item.id === detail.id) detail = { ...detail, user_state: data };
    if (all) await recount(detail.id);
  }

  /** What is left of a show, after its episodes changed. */
  async function recount(id: string) {
    const open = openSeason;
    const [show, left, season] = await Promise.all([
      api<ItemDetail>(`/api/v1/items/${id}`),
      api<Item[]>(`/api/v1/items/${id}/next-episodes`),
      open ? api<ItemDetail>(`/api/v1/items/${open}`) : null,
    ]);
    if (page.params.id !== id) return;
    if (show.data) detail = show.data;
    next = left.data?.[0] ?? null;
    seasons = open && season?.data ? { [open]: season.data.children } : {};
  }
  let openSeason = $state<string | null>(null);
  onTvChange(() => detail && void recount(detail.id));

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

  /** "2. Pilot" in a season's list, or "5 Mar 2024 · Ann". */
  function listed(ep: Item): string | null {
    if (ep.aired_on) return episodeLabel(null, null, ep.title, null, ep.aired_on);
    const number = ep.episode_number === null ? null : episodeNumbers(ep.episode_number, ep.episode_number_end);
    return [number, ep.title].filter(Boolean).join('. ');
  }

  const there = $derived(remote.tv ? ' on TV' : '');
  const wide = $derived(detail && wideUrl(detail));
  const length = $derived(detail?.files.find((f) => f.duration_ms)?.duration_ms);

  async function toggleSeason(season: Item) {
    if (openSeason === season.id) {
      openSeason = null;
      return;
    }
    openSeason = season.id;
    if (!seasons[season.id]) {
      const { data, error: err } = await api<ItemDetail>(`/api/v1/items/${season.id}`);
      problem = data ? null : (err ?? 'Could not load the episodes.');
      if (data) seasons = { ...seasons, [season.id]: data.children };
      else if (openSeason === season.id) openSeason = null;
    }
  }
</script>

{#snippet episodeList(episodes: Item[])}
  {@const pictured = episodes.some((e) => e.wide_artwork)}
  <ul class="episodes">
    {#each episodes as ep (ep.id)}
      <li>
        <a href={`/item/${ep.id}`}>
          {#if pictured}
            <span class="still">
              {#if ep.wide_artwork}<img src={artworkUrl(ep.wide_artwork)} alt="" loading="lazy" />{/if}
              <WatchedMark item={ep} />
              {#if ep.user_state?.position_ms && ep.duration_ms}
                <span class="part" style={`width: ${Math.min(100, (ep.user_state.position_ms / ep.duration_ms) * 100)}%`}></span>
              {/if}
            </span>
          {/if}
          <span class="ep">
            <span>{listed(ep)}</span>
            <span class="ep-state">
              {#if !ep.available}<span class="error">Unavailable</span>{/if}
              {[formatLength(ep.duration_ms), watchedLabel(ep)].filter(Boolean).join(' · ')}
            </span>
          </span>
        </a>
      </li>
    {/each}
  </ul>
{/snippet}

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !detail}
  <p class="dim">Loading…</p>
{:else}
  {@const item = detail}
  <div class="hero" class:pictured={wide}>
    {#if wide}
      <img class="wide" src={wide} srcset={`${wideUrl(item, 'w1280')} 1280w, ${wide} 1920w`} alt="" />
    {/if}
    <div class="title-head" class:bare={!detail.has_poster}>
      {#if detail.has_poster}<img class="cover" src={posterUrl(detail.id)} alt="" />{/if}
      <div class="info">
        {#if detail.series_id}<a class="show" href={`/item/${detail.series_id}`}>{detail.series_title}</a>{/if}
        <h1>{detail.title}</h1>
        <p class="meta">
          {#if detail.kind === 'episode'}
            {@const where = episodeLabel(detail.season_number, detail.episode_number, null, detail.episode_number_end, detail.aired_on)}
            {#if where && where !== detail.title}<span>{where}</span>{/if}
          {/if}
          {#if detail.year}<span>{detail.year}</span>{/if}
          {#if detail.content_rating}<span class="chip">{detail.content_rating}</span>{/if}
          {#if detail.vote_average}<span>★ {detail.vote_average.toFixed(1)}</span>{/if}
          {#if length}<span>{formatLength(length)}</span>{/if}
          {#if session.me?.user.is_admin && detail.metadata_status !== 'matched'}<span class="chip">{detail.metadata_status}</span>{/if}
        </p>
        {#if detail.genres.length}
          <p class="genres">
            {#each detail.genres as g (g)}<span class="chip">{g}</span>{/each}
          </p>
        {/if}
      </div>
      <div class="about">
        {#if detail.files.length > 0}
          <p class="actions">
            <a
              class="btn primary big"
              href={`/watch/${detail.id}${edition ? `?file=${edition}` : ''}`}
              >{detail.user_state?.position_ms ? 'Resume' : 'Play'}{there}</a
            >
            {#if detail.editions.length}
              <select class="pick" aria-label="Edition" bind:value={edition}>
                {#each detail.editions as e (e.file_id)}
                  <option value={e.file_id}
                    >{e.name ?? 'Standard'} · {formatLength(e.duration_ms)}</option
                  >
                {/each}
              </select>
            {/if}
          </p>
        {:else if detail.kind === 'series'}
          {#if next}
            <p class="actions">
              <a class="btn primary big" href={`/watch/${next.id}`}
                >Play {episodeLabel(next.season_number, next.episode_number, null, next.episode_number_end, next.aired_on)}{there}</a
              >
            </p>
          {:else}
            <p class="dim">Pick an episode below to play.</p>
          {/if}
        {/if}
        <div class="marks">
          {#if !['series', 'season'].includes(item.kind) || typeof item.unwatched_episodes === 'number'}
            {@const played = item.user_state?.played ?? false}
            <Pill label="Watched" of={item.title} on={played} onclick={() => mark(item, { played: !played })}>
              <path d="M5 12.5 10 17.5 19.5 7" />
            </Pill>
          {/if}
          {#if item.kind !== 'season'}
            <Pill
              label="Favourite"
              of={item.title}
              on={item.user_state?.is_favorite ?? false}
              onclick={() => mark(item, { favorite: !(item.user_state?.is_favorite ?? false) })}
            >
              <path d="M12 3.8 14.5 9.2 20.4 9.9 16 14 17.2 19.8 12 16.9 6.8 19.8 8 14 3.6 9.9 9.5 9.2Z" />
            </Pill>
          {/if}
          <Feedback {item} />
          {#if item.available && item.kind !== 'extra'}
            <AddToPlaylist libraryId={item.library_id} itemId={item.id} pill={item.title} />
          {/if}
        </div>
        {#if problem}<p class="error" role="alert">{problem}</p>{/if}
        {#if detail.overview}<p class="overview">{detail.overview}</p>{/if}
      </div>
    </div>
  </div>

  {#if detail.cast.length}
    <Shelf title="Cast">
      {#each detail.cast as member}
        <div class="member">
          <ListTile
            round
            href={`/person/${member.id}`}
            name={member.name}
            sub={member.character_name ?? ''}
            covers={member.photo ? [artworkUrl(member.photo)] : []}
          />
        </div>
      {/each}
    </Shelf>
  {/if}

  <Rail
    title="Extras"
    items={detail.extras}
    wide
    progressFor={(e) => (e.user_state?.position_ms && e.duration_ms ? e.user_state.position_ms / e.duration_ms : null)}
  />

  {#if detail.collection?.items}
    <Rail title={detail.collection.name} href={`/film-collection/${detail.collection.id}`} items={detail.collection.items} />
  {/if}

  {#if detail.kind === 'series' && detail.children.length}
    <h2>Episodes</h2>
    {#each detail.children as season (season.id)}
      <div class="season">
        <button class="season-head" onclick={() => toggleSeason(season)}>
          <span class="name">{season.title}</span>
          <span class="dim">{watchedLabel(season) ?? ''} {openSeason === season.id ? '▾' : '▸'}</span>
        </button>
        {#if openSeason === season.id}
          {#if seasons[season.id]}
            <div class="season-mark">
              <button class="btn small" onclick={() => mark(season, { played: !season.user_state?.played })}>
                {season.user_state?.played ? 'Mark season unwatched' : 'Mark season watched'}
              </button>
              <AddToPlaylist libraryId={season.library_id} itemId={season.id} small />
            </div>
            {@render episodeList(seasons[season.id])}
          {:else}
            <p class="dim">Loading episodes…</p>
          {/if}
        {/if}
      </div>
    {/each}
  {:else if detail.kind === 'season' && detail.children.length}
    <h2>Episodes</h2>
    <div class="season">{@render episodeList(detail.children)}</div>
  {/if}

  {#if detail.files.length}
    <h2>Files</h2>
    {#each detail.files as file (file.id)}
      <div class="file">
        <p class="file-name">{file.relative_path}</p>
        <p class="dim">
          {file.container ?? 'unknown container'} · {formatBytes(file.size_bytes)} · {formatLength(file.duration_ms)}
          {#if file.probe_error}<span class="error">probe failed: {file.probe_error}</span>{/if}
        </p>
        <p class="dim streams">
          {#each file.streams as s (s.stream_index)}
            <span class="chip">
              {[s.kind, s.codec, s.width && `${s.width}×${s.height}`, s.hdr_format, s.language].filter(Boolean).join(' ')}
            </span>
          {/each}
          {#each file.subtitles as sub}
            <span class="chip">
              {['sub', sub.language ?? '?', sub.is_forced && 'forced', sub.is_sdh && 'SDH', `(${sub.source})`].filter(Boolean).join(' ')}
            </span>
          {/each}
        </p>
      </div>
    {/each}
  {/if}

  {#if session.me?.user.is_admin && ['movie', 'series'].includes(item.kind)}
    {@const matched = item.metadata_status === 'matched'}
    <section aria-label="Metadata">
      <h2>Metadata</h2>
      <p class="dim">
        {matched
          ? `Matched with ${item.metadata_provider?.toUpperCase() ?? 'a provider'}. If the description and pictures are another ${item.kind === 'series' ? 'show' : 'film'}'s, pick the right one.`
          : 'Not matched yet.'}
      </p>
      <ItemMatch {item} ask={matched ? 'Fix match…' : 'Match…'} onapplied={() => load(item.id)} />
    </section>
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
    background: var(--bg-raise);
    border: 1px solid var(--line);
  }
  /* At the right, fading into the words. A phone has it above them. */
  .wide {
    position: absolute;
    top: 0;
    right: 0;
    width: 72%;
    height: 100%;
    border-radius: inherit;
    object-fit: cover;
    mask-image: linear-gradient(to right, transparent, rgb(0 0 0 / 0.8) 70%);
  }
  .title-head {
    position: relative;
    margin: 0;
    padding: 1.6rem;
  }
  .bare {
    grid-template-columns: minmax(0, 1fr);
  }
  .cover {
    width: 100%;
    aspect-ratio: var(--poster-ratio);
    object-fit: cover;
    border-radius: var(--radius);
  }
  .marks {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin: 0.9rem 0;
  }
  .season-mark {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding: 0 1rem 0.8rem;
  }
  .show {
    font-weight: 600;
  }
  .meta {
    display: flex;
    gap: 0.4rem 0.8rem;
    align-items: center;
    flex-wrap: wrap;
    margin: 0.4rem 0;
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
  .member {
    flex: 0 0 104px;
    font-size: 0.88rem;
    min-width: 0;
    scroll-snap-align: start;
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
    gap: 1rem;
  }
  .season-head .dim {
    flex: none;
  }
  .episodes {
    list-style: none;
    margin: 0;
    padding: 0 1rem 0.4rem;
  }
  .episodes a {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.55rem 0.2rem;
  }
  .episodes li + li {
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
  .ep {
    display: grid;
    gap: 0.15rem;
    min-width: 0;
  }
  .ep-state {
    color: var(--text-dim);
    font-size: 0.85rem;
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
  /* As in the apps: the picture to the screen's edges, the words on the page. */
  @media (max-width: 640px) {
    .still {
      flex-basis: 7.5rem;
    }
    .hero {
      margin-inline: calc(-1 * var(--side));
      border: 0;
      border-radius: 0;
      background: none;
    }
    .pictured {
      margin-top: -1rem !important;
    }
    .wide {
      width: 100%;
      height: auto;
      aspect-ratio: 16 / 9;
      mask-image: linear-gradient(to top, transparent, #000 60%);
    }
    .title-head {
      padding: 0 var(--side);
    }
    .bare {
      grid-template-columns: minmax(0, 1fr);
    }
    .pictured .title-head {
      padding-top: 34vw;
    }
    .info {
      align-self: end;
    }
    .big {
      flex: 1 1 100%;
      justify-content: center;
    }
    .marks {
      flex-wrap: nowrap;
      gap: 0;
      margin-inline: -0.5rem;
    }
  }
</style>
