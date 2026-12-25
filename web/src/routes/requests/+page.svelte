<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import { session } from '$lib/session.svelte';

  type Result = { provider_id: number; title: string; year: number | null };
  type Search = { results: Result[]; owned: number[] };
  type RequestRow = { id: string; title: string; username: string; season: number; status: string; reason: string | null; blocked: boolean; book_kind: string | null };
  type Choices = { paths: { id: string; path: string }[]; releases: { title: string; hash: string; seeders: number | null; size: number | null }[] };
  let choices = $state<Choices | null>(null), reviewing = $state(''), destination = $state('');
  type Limit = { user_id: string; username: string; movies: number; seasons: number; days: number; auto_approve: boolean };
  const base = '/api/v1/requests';
  const moderation = '/api/v1/admin/requests';
  const admin = $derived(session.me?.user.is_admin);
  let rows = $state<RequestRow[]>([]), limits = $state<Limit[]>([]);
  const KINDS = [['movie', 'Movies'], ['series', 'TV shows'], ['ebooks', 'Ebooks'], ['audiobooks', 'Audiobooks']];
  let kind = $state('movie'), q = $state('');
  const book = $derived(kind === 'ebooks' || kind === 'audiobooks');
  let results = $state<Search | null>(null);
  let show = $state<number | null>(null), seasons = $state<number[]>([]), selected = $state<number[]>([]);
  let busy = $state(false), error = $state(''), notice = $state('');
  function reset() { results = null; show = null; selected = []; }
  async function run(task: () => Promise<void>) {
    if (busy) return;
    busy = true;
    notice = error = '';
    try { await task(); } catch { error = 'Could not reach Parlour. Refresh before trying again.'; }
    finally { busy = false; }
  }
  async function refresh() {
    const r = await api<RequestRow[]>(base);
    if (r.data) rows = r.data; else error = r.error ?? 'Unable to load requests.';
  }
  $effect(() => {
    if (!session.loaded || !session.me?.active_profile) return;
    untrack(() => run(async () => {
      await refresh();
      if (admin) {
        const r = await api<Limit[]>(`${moderation}/limits`);
        if (r.data) limits = r.data; else error = r.error ?? 'Unable to load limits.';
      }
    }));
  });
  async function search() {
    reset();
    if (book) {
      await change(`${base}/books`, { kind, title: q.trim() });
      if (!error) { q = ''; notice = 'Book submitted for administrator review.'; }
      return;
    }
    const r = await api<Search>(`${base}/search?kind=${kind}&q=${encodeURIComponent(q.trim())}`);
    results = r.data;
    error = r.error ?? '';
  }
  async function choose(id: number) {
    selected = [];
    const r = await api<number[]>(`${base}/seasons/${id}`);
    show = id;
    seasons = r.data ?? [];
    error = r.error ?? '';
  }
  async function change(url: string, body?: unknown, method = 'POST') {
    const r = await api(url, { method, body: JSON.stringify(body) });
    if (r.error) { error = r.error; return; }
    if (url === base) reset();
    notice = url === base ? 'Request submitted.' : method === 'PUT' ? 'Limits saved.' : 'Request updated.';
    await refresh();
  }
  function submit(id: number) {
    void run(() => change(base, { kind, tmdb_id: id, seasons: selected }));
  }
  async function review(id: string) {
    reviewing = id;
    choices = null;
    const r = await api<Choices>(`${moderation}/books/${id}`);
    choices = r.data;
    destination = choices?.paths[0]?.id ?? '';
    error = r.error ?? '';
  }
</script>

<fieldset disabled={busy}>
  <h2>Find a title</h2>
  <form onsubmit={e => { e.preventDefault(); void run(search); }}>
    <div class="choices" role="group" aria-label="Media type">
      {#each KINDS as [id, label] (id)}
        <button type="button" aria-pressed={kind === id} onclick={() => { kind = id; reset(); }}>{label}</button>
      {/each}
    </div>
    <input class="find" type="search" aria-label="Title" placeholder={book ? 'Book title and author' : 'Search TMDB'} bind:value={q} maxlength="200" oninput={reset} />
    <button class="btn primary" disabled={!q.trim()}>{book ? 'Request book' : 'Search'}</button>
  </form>
  {#if book}<p class="dim">An administrator chooses the release. Books count toward your movie and book limit.</p>{/if}
  <p role="status">{busy ? 'Working…' : notice}</p>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if results}
    {#each results.results as item}
      {@const id = item.provider_id}
      {@const owned = results.owned.includes(id)}
      <article>
        <strong>{item.title} {item.year ?? ''}</strong>
        {#if owned}<span class="dim">In your library</span>{/if}
        {#if kind === 'movie'}
          {#if !owned}<button class="btn" onclick={() => submit(id)}>Request movie</button>{/if}
        {:else if show !== id}<button class="btn" onclick={() => run(() => choose(id))}>Choose seasons</button>
        {:else}
          {#each seasons as n}<label><input type="checkbox" bind:group={selected} value={n} /> Season {n}</label>
          {:else}<span>No seasons available.</span>{/each}
          <button class="btn primary" disabled={!selected.length} onclick={() => submit(id)}>Request selected</button>
        {/if}
      </article>
    {:else}<p>No titles found.</p>{/each}
  {/if}
  <header><h2>{admin ? 'All requests' : 'My requests'}</h2><button class="btn small" onclick={() => run(refresh)}>Refresh</button></header>
  {#each rows as row (row.id)}
    <article>
      <div><strong>{row.title}{row.season ? ` · Season ${row.season}` : ''}</strong>
        {#if row.book_kind}<span class="dim"> · {row.book_kind === 'ebooks' ? 'Ebook' : 'Audiobook'}</span>{/if}
        {#if admin}<div class="dim">{row.username}</div>{/if}
        {#if row.reason}<p>{row.reason}</p>{/if}
      </div>
      <span class="status">{row.status.replace('-', ' ')}</span>
      {#if admin}
        {#if row.book_kind && ['pending','failed'].includes(row.status)}
          <button class="btn small" onclick={() => run(() => review(row.id))}>Find releases</button>
          {#if reviewing === row.id && choices}
            <section>
              {#if choices.releases.length}
                <label>Save to <select bind:value={destination}>{#each choices.paths as path}<option value={path.id}>{path.path}</option>{/each}</select></label>
              {/if}
              {#each choices.releases as release}
                <article>
                  <div><strong>{release.title}</strong><div class="dim">{release.seeders ?? 'Unknown'} seeders{release.size ? ` · ${Math.ceil(release.size / 1048576)} MiB` : ''}</div></div>
                  <button class="btn primary" disabled={!destination} onclick={() => run(() => change(`${moderation}/books/${row.id}`, { hash: release.hash, path: destination }))}>Approve and download</button>
                </article>
              {:else}<p>No compatible releases found. Try again later.</p>{/each}
              <button class="btn small" onclick={() => choices = null}>Close</button>
            </section>
          {/if}
        {/if}
        {#each row.book_kind ? (row.status === 'pending' ? ['decline'] : []) : row.status === 'pending' ? ['approve','decline'] : row.status === 'failed' ? ['retry'] : row.blocked ? ['blocklist'] : [] as action}
          <button class="btn small" onclick={() => {
            if (action !== 'blocklist' || confirm('Remove this download, blocklist the release and search again?')) void run(() => change(`${moderation}/${row.id}/${action}`));
          }}>{action === 'blocklist' ? 'Blocklist and search again' : action}</button>
        {/each}
      {/if}
    </article>
  {:else}{#if !busy}<p class="dim">No requests yet.</p>{/if}{/each}
  {#if admin && limits.length}
    <details><summary>Approval and request limits</summary>
      <p class="dim">Limits apply across an account’s profiles. Declined requests don’t count.</p>
      {#each limits as l}
        <form onsubmit={e => { e.preventDefault(); void run(() => change(`${moderation}/limits`, l, 'PUT')); }}>
          <strong>{l.username}</strong>
          <label>Movies and books <input type="number" min="0" required bind:value={l.movies} /></label>
          <label>Seasons <input type="number" min="0" required bind:value={l.seasons} /></label>
          <label>Days <input type="number" min="1" max="365" required bind:value={l.days} /></label>
          <label><input type="checkbox" bind:checked={l.auto_approve} /> Auto-approve</label>
          <button class="btn small">Save limits</button>
        </form>
      {/each}
    </details>
  {/if}
</fieldset>
<style>
  fieldset { max-width: 58rem; border: 0; padding: 0; margin: 0; min-width: 0; }
  form, header, article { display: flex; flex-wrap: wrap; align-items: center; gap: .8rem; padding: .9rem 0; }
  article, details form { border-bottom: 1px solid #8884; overflow-wrap: anywhere; }
  article > div, article > strong, .find { flex: 1 1 12rem; min-width: 0; }
  .choices { flex: 1 0 100%; }
  input:not([type=checkbox], .find), select { color: inherit; background: var(--bg-raise); padding: .6rem; border: 1px solid #8886; border-radius: .5rem; }
  input[type=number] { width: 5rem; }
  header { justify-content: space-between; margin-top: 1rem; }
  .status, article button { text-transform: capitalize; }
  .status { color: var(--accent); }
  section { order: 1; flex: 1 0 100%; min-width: 0; background: var(--bg-raise); padding: 1rem; border-radius: .6rem; }
  section select { max-width: 100%; }
  section > button { margin-top: .8rem; }
  summary { cursor: pointer; padding: 1.5rem 0 .5rem; font-weight: 600; }
</style>
