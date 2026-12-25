<script lang="ts">
  // An album (D147): its songs, disc by disc.
  import { page } from '$app/state';
  import AddToPlaylist from '$lib/AddToPlaylist.svelte';
  import { api } from '$lib/api';
  import { artistNames, type AlbumDetail } from '$lib/music';
  import { music, playerQuery } from '$lib/musicPlayer.svelte';
  import ShowArt from '$lib/ShowArt.svelte';
  import TrackList from '$lib/TrackList.svelte';
  import { formatLength, posterUrl } from '$lib/types';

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
  <header class="title-head">
    <div class="cover">
      <ShowArt url={a.has_cover ? posterUrl(a.id, true) : null} title={a.title} size="lg" />
    </div>
    <div class="info">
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
          formatLength(a.duration_ms),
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
    </div>
    <div class="about">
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
  .info p {
    margin: 0 0 0.6rem;
  }
  .artists {
    font-size: 1.1rem;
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
</style>
