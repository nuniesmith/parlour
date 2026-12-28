<script lang="ts">
  // An admin picks which film or show a title is: from what the matcher
  // wasn't sure about, or from a search of their own (R25-84). Books have
  // BookMatch.
  import { tick } from 'svelte';
  import { api } from './api';
  import { picturesChanged, type Candidate } from './types';

  let {
    item,
    candidates = [],
    ask,
    onapplied,
  }: {
    item: { id: string; kind: string; title: string };
    candidates?: Candidate[];
    /** What opens the search. */
    ask: string;
    onapplied: () => void;
  } = $props();

  let open = $state(false);
  let title = $state('');
  let year = $state<number | null>(null);
  let found = $state<Candidate[] | null>(null);
  let searching = $state(false);
  /** The one being applied, by the provider's id. */
  let applying = $state<number | null>(null);
  let error = $state<string | null>(null);
  let field: HTMLInputElement | null = $state(null);

  async function start() {
    open = true;
    title = item.title;
    void search();
    await tick();
    field?.focus();
  }

  function close() {
    open = false;
    found = null;
    error = null;
  }

  async function search(event?: SubmitEvent) {
    event?.preventDefault();
    searching = true;
    const params = new URLSearchParams({
      kind: item.kind === 'series' ? 'show' : 'movie',
      q: title.trim(),
    });
    if (year) params.set('year', String(year));
    const { data, error: err } = await api<Candidate[]>(`/api/v1/admin/metadata/search?${params}`);
    searching = false;
    found = data;
    error = data ? null : (err ?? 'The search failed.');
  }

  async function apply(choice: Candidate) {
    applying = choice.provider_id;
    error = null;
    const { status, error: err } = await api(`/api/v1/admin/items/${item.id}/metadata/apply`, {
      method: 'POST',
      body: JSON.stringify({ provider_id: choice.provider_id, provider: choice.provider }),
    });
    applying = null;
    if (status === 200) {
      close();
      picturesChanged();
      onapplied();
    } else error = err ?? 'Could not apply that match.';
  }
</script>

{#snippet list(choices: Candidate[], scored: boolean)}
  <ul>
    {#each choices as c (c.provider_id)}
      <li>
        <!-- TMDB's address of the whole picture, in a size that fits. -->
        {#if c.poster_url}<img src={c.poster_url.replace('/original/', '/w154/')} alt="" loading="lazy" />{/if}
        <div>
          <span>
            <strong>{c.title}</strong>
            <span class="dim">
              {[c.year, scored && `${Math.round(c.confidence * 100)}% match`].filter(Boolean).join(' · ')}
            </span>
          </span>
          {#if c.overview}<p class="dim overview">{c.overview}</p>{/if}
          <button
            class="btn small primary"
            aria-label={`This is the one: ${[c.title, c.year].filter(Boolean).join(', ')}`}
            disabled={applying !== null}
            onclick={() => apply(c)}
            >{applying === c.provider_id ? 'Fetching its details…' : 'This is the one'}</button
          >
        </div>
      </li>
    {/each}
  </ul>
{/snippet}

{#if candidates.length}{@render list(candidates, true)}{/if}
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if !open}
  <p><button class="btn small" onclick={start}>{ask}</button></p>
{:else}
  <form onsubmit={search}>
    <input class="find" type="search" placeholder="Title" aria-label="Title" required bind:value={title} bind:this={field} />
    <input class="find year" type="number" placeholder="Year" aria-label="Year" min="1870" max="2100" bind:value={year} />
    <button class="btn small" disabled={searching}>{searching ? 'Searching…' : 'Search'}</button>
    <button class="btn small" type="button" onclick={close}>Cancel</button>
  </form>
  {#if found?.length}
    {@render list(found, false)}
  {:else if found}
    <p class="dim">Nothing found. Try another title, or leave the year out.</p>
  {/if}
{/if}

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin: 0.8rem 0;
  }
  .year {
    width: 6.5rem;
  }
  ul {
    list-style: none;
    margin: 0.8rem 0;
    padding: 0;
    display: grid;
    gap: 0.8rem;
  }
  li {
    display: flex;
    gap: 0.9rem;
    align-items: flex-start;
  }
  img {
    width: 54px;
    aspect-ratio: var(--poster-ratio);
    object-fit: cover;
    border-radius: 0.4rem;
  }
  li > div {
    display: grid;
    justify-items: start;
    gap: 0.4rem;
  }
  .overview {
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin: 0;
    max-width: 70ch;
  }
  button:disabled {
    cursor: default;
    opacity: 0.6;
  }
</style>
