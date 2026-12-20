<script lang="ts">
  import { api } from '$lib/api';
  import { session } from '$lib/session.svelte';
  import type { Candidate } from '$lib/types';

  type Row = { title: string; items: Candidate[] };
  let kind = $state('movie');
  let rows = $state<Row[] | null>(null);
  let error = $state('');
  let attempt = $state(0);
  let active = $state<Candidate | null>(null);
  let seasons = $state<number[] | null>(null), selected = $state<number[]>([]);
  let submitted = $state<number[]>([]);
  let saving = $state(false), problem = $state('');
  let dialog: HTMLDialogElement;

  $effect(() => {
    if (!session.me?.active_profile?.id) return;
    attempt;
    let stale = false;
    rows = null;
    error = '';
    submitted = [];
    void api<Row[]>(`/api/v1/discover/${kind}`).then(result => {
      if (stale) return;
      rows = result.data;
      error = result.error ?? '';
    }).catch(() => { if (!stale) error = 'Could not load Discover.'; });
    return () => { stale = true; dialog?.close(); };
  });
  async function choose(item: Candidate) {
    active = item;
    selected = [];
    seasons = null;
    problem = '';
    dialog.showModal();
    if (kind === 'movie') return;
    const result = await api<number[]>(`/api/v1/requests/seasons/${item.provider_id}`).catch(() => null);
    if (active?.provider_id !== item.provider_id) return;
    seasons = result?.data ?? [];
    if (!seasons.length) problem = result?.error ?? 'No seasons available.';
  }
  async function request() {
    if (!active || saving) return;
    const id = active.provider_id;
    saving = true;
    const result = await api('/api/v1/requests', {method:'POST',body:JSON.stringify({kind,tmdb_id:id,seasons:selected})}).catch(() => null);
    saving = false;
    if (result?.status === 201) { submitted.push(id); dialog.close(); }
    else problem = result?.error ?? 'Could not confirm your request. Check Requests before retrying.';
  }
</script>

<header>
  <p class="dim">Worldwide picks from TMDB, independent of your watch history. Titles in your library are hidden.</p>
  <div>{#each ['movie','series'] as type}
    <button class="btn" aria-pressed={type === kind} onclick={() => kind = type}>{type === 'movie' ? 'Movies' : 'TV shows'}</button>
  {/each}</div>
</header>
{#if error}<p role="alert">{error}</p><button class="btn" onclick={() => attempt++}>Retry</button>
{:else if !rows}<p role="status">Loading worldwide picks…</p>
{:else}
  {#each rows as row}
    <section>
      <h2>{row.title}</h2>
      <div class="track">
        {#each row.items as item (item.provider_id)}
          <article>
            {#if item.poster_url}<img alt="" loading="lazy" src={item.poster_url.replace('/original/', '/w342/')} />
            {:else}<div class="tile" aria-hidden="true">{item.title}</div>{/if}
            <strong title={item.title}>{item.title}</strong>
            <span class="dim">{item.year ?? 'Year unknown'}</span>
            {#if submitted.includes(item.provider_id)}<a class="btn small" href="/requests">Requested ✓</a>
            {:else}<button class="btn small" aria-label={`Request ${item.title}`} onclick={() => choose(item)}>Request</button>{/if}
          </article>
        {/each}
      </div>
    </section>
  {:else}<p>No new titles in these lists today.</p>{/each}
{/if}
<dialog bind:this={dialog} aria-labelledby="request-title" oncancel={e => { if (saving) e.preventDefault(); }}>
  {#if active}
    <h2 id="request-title">Request {active.title}?</h2>
    {#if active.overview}<p class="dim">{active.overview}</p>{/if}
    {#if kind === 'series'}
      {#if !seasons}<p>Loading seasons…</p>
      {:else}{#each seasons as season}<label><input type="checkbox" disabled={saving} bind:group={selected} value={season}/> Season {season}</label>{/each}{/if}
    {/if}
    {#if problem}<p role="alert">{problem}</p>{/if}
    <footer><button class="btn" disabled={saving} onclick={() => dialog.close()}>Cancel</button>
    <button class="btn primary" disabled={saving || (kind === 'series' && !selected.length)} onclick={request}>{saving ? 'Sending…' : 'Submit request'}</button></footer>
  {/if}
</dialog>
<style>
  header, footer, header div { display:flex; flex-wrap:wrap; align-items:center; gap:.6rem; }
  header { justify-content:space-between; }
  button[aria-pressed=true] { color:var(--accent); border-color:currentColor; }
  section { margin:1.5rem 0; }
  .track { display:flex; overflow-x:auto; gap:1rem; padding:.8rem 0; }
  article { flex:0 0 clamp(8rem,15vw,11rem); min-width:0; display:grid; gap:.4rem; grid-template-columns:minmax(0,1fr); }
  img,.tile { width:100%; aspect-ratio:2/3; object-fit:cover; border-radius:.6rem; }
  .tile { display:grid; place-items:center; text-align:center; padding:1rem; background:linear-gradient(145deg,#33415d,#181e2b); font-size:1.2rem; overflow-wrap:anywhere; }
  strong { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
  dialog { background:var(--bg-raise); color:inherit; border:1px solid #8886; border-radius:1rem; width:min(30rem,92vw); margin:auto; padding:1.4rem; }
  dialog::backdrop { background:#000a; }
  label { display:inline-block; padding:.5rem; }
  footer { justify-content:flex-end; margin-top:1rem; }
</style>
