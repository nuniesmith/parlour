<script lang="ts">
  // Songs to play (D147): a click plays the list from that song on.
  import AddToPlaylist from './AddToPlaylist.svelte';
  import { artistNames, type Track } from './music';
  import { music } from './musicPlayer.svelte';
  import { formatDurationMs, posterUrl } from './types';

  let {
    tracks,
    album = false,
    albumArtists = '',
  }: {
    tracks: Track[];
    /** An album's own page: numbers and discs in place of covers. */
    album?: boolean;
    /** Names a song needn't repeat. */
    albumArtists?: string;
  } = $props();

  let menu = $state<string | null>(null);
  /** The menu shows the playlists instead. */
  let listing = $state(false);
  const discs = $derived(album && new Set(tracks.map((t) => t.disc ?? 1)).size > 1);

  function subtitle(t: Track): string {
    const names = artistNames(t.artists);
    if (album) return names === albumArtists ? '' : names;
    return [names, t.album].filter(Boolean).join(' · ');
  }

  function add(t: Track, where: 'next' | 'last') {
    music.add([t], where);
    menu = null;
  }

  /** After this click, which would otherwise find its button gone and close the menu. */
  const list = () => setTimeout(() => (listing = true));

  function closeMenu(e: Event) {
    if (menu && !(e.target instanceof Element && e.target.closest('.more'))) menu = null;
  }
</script>

<svelte:window onclick={closeMenu} onkeydown={(e) => e.key === 'Escape' && (menu = null)} />

<ol class="tracks">
  {#each tracks as t, i (t.id)}
    {#if discs && (i === 0 || (t.disc ?? 1) !== (tracks[i - 1].disc ?? 1))}
      <li class="disc">Disc {t.disc ?? 1}</li>
    {/if}
    {@const on = music.current?.track.id === t.id}
    {@const sub = subtitle(t)}
    <li class="track" class:on data-track={t.title}>
      <button
        type="button"
        class="play"
        aria-label={`Play ${t.title}`}
        aria-current={on ? 'true' : undefined}
        onclick={() => music.play(tracks, i)}
      >
        {#if album}
          <span class="number">{on ? '♪' : (t.number ?? '')}</span>
        {:else}
          <span class="cover">
            {#if t.has_cover}
              <img src={posterUrl(t.album_id)} alt="" loading="lazy" />
            {:else}
              <span aria-hidden="true">♪</span>
            {/if}
          </span>
        {/if}
        <span class="words">
          <span class="title">{t.title}</span>
          {#if sub}<span class="sub dim">{sub}</span>{/if}
        </span>
        <span class="length dim">{formatDurationMs(t.duration_ms)}</span>
      </button>
      <button
        type="button"
        class="icon like"
        aria-label={`Like ${t.title}`}
        aria-pressed={music.liked(t)}
        onclick={() => void music.toggleLike(t)}>{music.liked(t) ? '♥' : '♡'}</button
      >
      <div class="more">
        <button
          type="button"
          class="icon"
          aria-label={`More for ${t.title}`}
          aria-expanded={menu === t.id}
          onclick={() => {
            menu = menu === t.id ? null : t.id;
            listing = false;
          }}>⋯</button
        >
        {#if menu === t.id}
          <div class="menu">
            {#if listing}
              <AddToPlaylist libraryId={t.library_id} itemId={t.id} inline />
            {:else}
              <button type="button" onclick={() => add(t, 'next')}>Play next</button>
              <button type="button" onclick={() => add(t, 'last')}>Add to queue</button>
              <button type="button" onclick={list}>Add to playlist…</button>
              {#if !album}<a href={`/album/${t.album_id}`}>Go to album</a>{/if}
              {#each t.artists as a (a.id)}<a href={`/artist/${a.id}`}>Go to {a.name}</a>{/each}
            {/if}
          </div>
        {/if}
      </div>
    </li>
  {/each}
</ol>

<style>
  .tracks {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .disc {
    margin: 1.2rem 0 0.4rem;
    color: var(--text-dim);
    font-size: 0.9rem;
    font-weight: 600;
  }
  .disc:first-child {
    margin-top: 0;
  }
  .track {
    display: flex;
    align-items: center;
    gap: 0.2rem;
    border-bottom: 1px solid var(--line);
  }
  .play {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 0.8rem;
    min-height: 3.2rem;
    padding: 0.4rem 0.5rem;
    background: none;
    border: 0;
    border-radius: 0.5rem;
    text-align: left;
    cursor: pointer;
  }
  .play:hover {
    background: var(--bg-card);
  }
  .on .title,
  .on .number {
    color: var(--accent);
  }
  .number {
    flex: none;
    width: 1.8rem;
    text-align: right;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
  .cover {
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    display: grid;
    place-items: center;
    border-radius: 0.35rem;
    overflow: hidden;
    background: var(--bg-raise);
    color: var(--text-dim);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .words {
    flex: 1;
    min-width: 0;
    display: grid;
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: 0.85rem;
  }
  .length {
    flex: none;
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }
  .icon {
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    background: none;
    border: 0;
    border-radius: 50%;
    color: var(--text-dim);
    font-size: 1.15rem;
    cursor: pointer;
  }
  .icon:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  .like[aria-pressed='true'] {
    color: var(--accent);
  }
  .more {
    position: relative;
  }
  .menu {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 5;
    min-width: 12rem;
    max-width: 18rem;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    padding: 0.3rem;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    box-shadow: 0 0.6rem 1.6rem rgba(0, 0, 0, 0.5);
  }
  .menu > * {
    padding: 0.55rem 0.7rem;
    background: none;
    border: 0;
    border-radius: 0.4rem;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .menu > :hover {
    background: var(--bg-card);
  }
</style>
