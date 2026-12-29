<script lang="ts">
  // Someone's page (D186): what they are in that this profile may open.
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import Poster from '$lib/Poster.svelte';
  import { artworkUrl, type Person } from '$lib/types';

  let person = $state<Person | null>(null);
  let error = $state<string | null>(null);
  let broken = $state(false);

  const shelves = $derived(
    [
      { kind: 'movie', one: 'film', many: 'Films' },
      { kind: 'series', one: 'show', many: 'Shows' },
      { kind: 'audiobook', one: 'book', many: 'Books' },
    ]
      .map((s) => ({ ...s, items: person?.items.filter((i) => i.kind === s.kind) ?? [] }))
      .filter((s) => s.items.length),
  );

  async function load(id: string) {
    person = null;
    error = null;
    broken = false;
    const { data, error: err } = await api<Person>(`/api/v1/people/${id}`);
    if (page.params.id !== id) return;
    if (data) person = data;
    else error = err ?? 'Could not load that person.';
  }

  $effect(() => {
    void load(page.params.id ?? '');
  });
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !person}
  <p class="dim">Loading…</p>
{:else}
  <header>
    <span class="photo">
      {#if person.photo && !broken}
        <img src={artworkUrl(person.photo)} alt="" onerror={() => (broken = true)} />
      {:else}
        <span class="stand-in" aria-hidden="true">{person.name.charAt(0).toUpperCase()}</span>
      {/if}
    </span>
    <div>
      <h1>{person.name}</h1>
      <p class="dim">
        {shelves
          .map((s) => `${s.items.length} ${s.items.length === 1 ? s.one : s.many.toLowerCase()}`)
          .join(' · ')}
      </p>
    </div>
  </header>

  {#each shelves as shelf (shelf.kind)}
    <section aria-label={shelf.many}>
      <h2>{shelf.many}</h2>
      <div class="grid">
        {#each shelf.items as item (item.id)}
          <Poster {item} />
        {/each}
      </div>
    </section>
  {/each}
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 1.4rem;
    margin: 1rem 0 1.4rem;
  }
  .photo {
    flex: none;
    width: clamp(6.5rem, 24vw, 10rem);
    aspect-ratio: 1;
    border-radius: 50%;
    overflow: hidden;
    background: var(--bg-raise);
    border: 1px solid var(--line);
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 20%;
  }
  h1 {
    margin: 0;
  }
  p {
    margin: 0.3rem 0 0;
  }
</style>
