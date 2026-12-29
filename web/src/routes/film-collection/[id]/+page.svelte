<script lang="ts">
  // A film and its sequels (D187): those this profile may open, in the
  // order they came out.
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import Poster from '$lib/Poster.svelte';
  import { artworkUrl, type FilmCollection } from '$lib/types';

  let collection = $state<FilmCollection | null>(null);
  let error = $state<string | null>(null);
  let broken = $state(false);

  async function load(id: string) {
    collection = null;
    error = null;
    broken = false;
    const { data, error: err } = await api<FilmCollection>(`/api/v1/film-collections/${id}`);
    if (page.params.id !== id) return;
    if (data) collection = data;
    else error = err ?? 'Could not load that collection.';
  }

  $effect(() => {
    void load(page.params.id ?? '');
  });
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !collection}
  <p class="dim">Loading…</p>
{:else}
  <header>
    {#if collection.picture && !broken}
      <img src={artworkUrl(collection.picture)} alt="" onerror={() => (broken = true)} />
    {/if}
    <div>
      <h1>{collection.name}</h1>
      <p class="dim">{collection.film_count} films</p>
    </div>
  </header>
  <div class="grid">
    {#each collection.items ?? [] as item (item.id)}
      <Poster {item} />
    {/each}
  </div>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 1.4rem;
    margin: 1rem 0 1.4rem;
  }
  img {
    flex: none;
    width: clamp(6rem, 18vw, 9rem);
    aspect-ratio: var(--poster-ratio);
    border-radius: var(--radius);
    object-fit: cover;
  }
  h1 {
    margin: 0;
  }
  p {
    margin: 0.3rem 0 0;
  }
</style>
