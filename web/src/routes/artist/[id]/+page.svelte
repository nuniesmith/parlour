<script lang="ts">
  // An artist (D147): their albums, newest first, and the ones they only
  // appear on. Play takes all their songs, album by album.
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import AlbumGrid from '$lib/AlbumGrid.svelte';
  import type { ArtistDetail, Track } from '$lib/music';
  import { music, playerQuery } from '$lib/musicPlayer.svelte';

  let artist = $state<ArtistDetail | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    void api<ArtistDetail>(`/api/v1/music/artists/${page.params.id}`).then((r) => {
      if (r.data) artist = r.data;
      else error = r.error ?? 'Could not load that artist.';
    });
  });

  async function play(shuffle: boolean) {
    busy = true;
    const { data } = await api<Track[]>(
      `/api/v1/music/tracks?artist_id=${page.params.id}${shuffle ? '&sort=random' : ''}&${playerQuery()}`,
    );
    busy = false;
    if (data) music.play(data);
  }
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !artist}
  <p class="dim">Loading…</p>
{:else}
  <header>
    <h1>{artist.name}</h1>
    <button type="button" class="btn primary" disabled={busy} onclick={() => void play(false)}
      >Play</button
    >
    <button type="button" class="btn" disabled={busy} onclick={() => void play(true)}>Shuffle</button>
  </header>
  {#if artist.albums.length}
    <h2>Albums</h2>
    <AlbumGrid albums={artist.albums} years />
  {/if}
  {#if artist.appears_on.length}
    <h2>Appears on</h2>
    <AlbumGrid albums={artist.appears_on} />
  {/if}
{/if}

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
  }
  h1 {
    flex: 1 1 100%;
    margin: 0;
    overflow-wrap: anywhere;
  }
  h2 {
    font-size: 1.05rem;
    margin: 1.6rem 0 0.7rem;
  }
</style>
