<script lang="ts">
  // An album (D147): its songs, disc by disc.
  import { page } from '$app/state';
  import AddToPlaylist from '$lib/AddToPlaylist.svelte';
  import { api } from '$lib/api';
  import { artistNames, type AlbumDetail } from '$lib/music';
  import { music, playerQuery } from '$lib/musicPlayer.svelte';
  import TrackList from '$lib/TrackList.svelte';
  import { formatRuntime, posterUrl } from '$lib/types';

  let album = $state<AlbumDetail | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    void api<AlbumDetail>(`/api/v1/music/albums/${page.params.id}?${playerQuery()}`).then((r) => {
      if (r.data) album = r.data;
      else error = r.error ?? 'Could not load that album.';
    });
  });

  const playing = $derived(!!album && music.playing && music.current?.track.album_id === album.id);
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !album}
  <p class="dim">Loading…</p>
{:else}
  {@const a = album}
  <header class="head">
    <div class="cover">
      {#if a.has_cover}
        <img src={posterUrl(a.id, 'w600')} alt="" />
      {:else}
        <span aria-hidden="true">♪</span>
      {/if}
    </div>
    <div class="about">
      <h1>{a.title}</h1>
      <p class="artists">
        {#each a.artists as artist, i (artist.id)}{#if i},{' '}{/if}<a href={`/artist/${artist.id}`}
            >{artist.name}</a
          >{/each}
      </p>
      <p class="dim">
        {[
          a.year,
          `${a.track_count} ${a.track_count === 1 ? 'song' : 'songs'}`,
          formatRuntime(Math.max(1, Math.round(a.duration_ms / 60_000))),
        ]
          .filter(Boolean)
          .join(' · ')}
      </p>
      {#if a.genres.length}
        <p class="genres">
          {#each a.genres as g (g)}
            <a class="chip" href={`/library/${a.library_id}?genre=${encodeURIComponent(g)}`}>{g}</a>
          {/each}
        </p>
      {/if}
      <div class="actions">
        <button
          type="button"
          class="btn primary"
          onclick={() => (playing ? music.pause() : music.current?.track.album_id === a.id ? music.toggle() : music.play(a.tracks))}
          >{playing ? 'Pause' : 'Play'}</button
        >
        <button type="button" class="btn" onclick={() => music.play(a.tracks, null, true)}
          >Shuffle</button
        >
        <button type="button" class="btn" onclick={() => music.add(a.tracks, 'last')}
          >Add to queue</button
        >
        <AddToPlaylist libraryId={a.library_id} albumId={a.id} />
        <button
          type="button"
          class="btn"
          aria-pressed={music.liked(a)}
          onclick={() => void music.toggleLike(a)}>{music.liked(a) ? '♥ Liked' : '♡ Like'}</button
        >
      </div>
    </div>
  </header>
  <TrackList tracks={a.tracks} album albumArtists={artistNames(a.artists)} />
{/if}

<style>
  .head {
    display: flex;
    gap: 1.6rem;
    align-items: end;
    margin-bottom: 1.6rem;
  }
  .cover {
    flex: none;
    width: 14rem;
    aspect-ratio: 1;
    display: grid;
    place-items: center;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-raise);
    color: var(--text-dim);
    font-size: 4rem;
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .about {
    min-width: 0;
  }
  h1 {
    margin: 0 0 0.3rem;
    overflow-wrap: anywhere;
  }
  .about p {
    margin: 0 0 0.6rem;
  }
  .artists {
    font-size: 1.1rem;
  }
  .artists a:hover {
    color: var(--accent);
  }
  .genres,
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .chip:hover {
    border-color: var(--accent);
  }
  @media (max-width: 640px) {
    .head {
      flex-direction: column;
      align-items: start;
      gap: 1rem;
    }
    .cover {
      width: min(14rem, 60vw);
    }
  }
</style>
