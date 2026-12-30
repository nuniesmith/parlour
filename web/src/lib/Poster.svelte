<script lang="ts">
  import { artworkUrl, episodeLabel, formatLength, itemHref, posterUrl, watchedLabel, type RailItem } from './types';
  import Feedback from './Feedback.svelte';
  import WatchedMark from './WatchedMark.svelte';
  import { api } from './api';

  let {
    item,
    progress = null,
    controls = true,
    wide = false,
  }: {
    item: RailItem;
    progress?: number | null;
    controls?: boolean;
    /** Its wide picture, cut from the poster when it has none. */
    wide?: boolean;
  } = $props();

  // An episode reads as its show first (UI11, like the Now Playing
  // card): the series title on top, "S1:E2 · Title" under it, and
  // the series' poster. Rows without `series_title` (search, the
  // library grid) keep the item's own title.
  const isEpisode = $derived(item.kind === 'episode');
  const heading = $derived(item.series_title ?? item.title);
  const epLine = $derived(
    isEpisode ? episodeLabel(item.season_number, item.episode_number, item.series_title ? item.title : null, item.episode_number_end, item.aired_on) : null,
  );
  // Rail rows say which item's poster to use; everything else
  // uses the item's own when it has one.
  const artId = $derived(
    item.poster_item_id !== undefined ? item.poster_item_id : item.has_poster ? item.id : null,
  );
  const art = $derived(
    wide && item.wide_artwork ? artworkUrl(item.wide_artwork) : artId ? posterUrl(artId, wide) : null,
  );
  // Or what it is, as in the apps.
  const facts = $derived(
    item.what
      ? [item.what !== item.title && item.what, formatLength(item.duration_ms)].filter(Boolean).join(' · ')
      : [item.year, item.vote_average && `★ ${item.vote_average.toFixed(1)}`, item.content_rating].filter(Boolean).join(' · ') ||
          item.kind.charAt(0).toUpperCase() + item.kind.slice(1),
  );
  const label = $derived([heading, epLine, watchedLabel(item)].filter(Boolean).join(', '));
</script>

<div class="card">
<!-- An extra has nothing more to say, so it plays at once. -->
<a class="poster" href={item.what ? `/watch/${item.id}` : itemHref(item)} aria-label={label} onclick={() => {
  if (item.impression) void api(`/api/v1/recommendations/${item.impression}/open`,
    { method: 'POST', keepalive: true });
}}>
  <span class="frame" class:wide>
    {#if art}
      <img src={art} alt="" loading="lazy" />
    {:else}
      <span class="stand-in" aria-hidden="true">
        {heading.charAt(0).toUpperCase()}
        <span class="tile-title">{heading}</span>
      </span>
    {/if}
    {#if progress !== null}
      <span class="progress"><span style={`width: ${Math.round(progress * 100)}%`}></span></span>
    {/if}
    <WatchedMark {item} />
    {#if !item.available}
      <span class="missing">Unavailable</span>
    {/if}
  </span>
  <span class="caption">
    <span class="title">{heading}</span>
    {#if epLine}
      <span class="meta">{epLine}</span>
    {:else}
      <span class="meta">{facts}</span>
    {/if}
  </span>
</a>
{#if controls}<Feedback {item} compact />{/if}
</div>

<style>
  .card { min-width: 0; }
  .poster {
    display: grid;
    gap: 0.45rem;
  }
  .frame {
    position: relative;
    display: block;
    aspect-ratio: var(--poster-ratio);
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg-card);
    border: 1px solid var(--line);
  }
  .wide {
    aspect-ratio: 16 / 9;
  }
  .poster:hover .frame,
  .poster:focus-visible .frame {
    border-color: var(--accent);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .stand-in {
    gap: 0.5rem;
    padding: 0.6rem;
    text-align: center;
  }
  .tile-title {
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--text-dim);
  }
  .progress {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 5px;
    background: rgba(0, 0, 0, 0.55);
  }
  .progress > span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  /* At the bottom: a narrow tile's top has the tick. */
  .missing {
    position: absolute;
    bottom: 0.6rem;
    left: 0.4rem;
    background: rgba(0, 0, 0, 0.7);
    color: var(--danger);
    font-size: 0.7rem;
    padding: 0.15rem 0.45rem;
    border-radius: 999px;
  }
  .caption {
    display: grid;
    gap: 0.1rem;
    min-width: 0;
  }
  .title {
    font-size: 0.92rem;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    font-size: 0.78rem;
    color: var(--text-dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
