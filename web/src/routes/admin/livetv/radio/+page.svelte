<script lang="ts">
  // Server → Live TV → Radio stations (LTV10): a radio library's station
  // list. An admin adds a station by its stream's address (the server
  // reads it once, so a web page or a playlist file is said at once), or
  // finds one on radio-browser.info and adds it from the results (the
  // server reads its address from the directory, so it never passes
  // through this page, and then the stream once). The list shows each
  // station's host only.
  // Renaming, numbering and hiding a station are on Edit stations (the
  // channels page); an M3U playlist of stations is a source on Live TV.
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { formatDateTime, type AdminStation, type RadioDirectoryResult, type Library } from '$lib/types';

  let libraries = $state<Library[]>([]);
  let loaded = $state(false);
  let stations = $state<AdminStation[] | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let form = $state({ name: '', url: '', group: '' });
  let search = $state({ query: '', country: '', tag: '' });
  let results = $state<RadioDirectoryResult[] | null>(null);
  let searching = $state(false);

  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);

  onMount(async () => {
    const { data, error: err } = await api<Library[]>('/api/v1/admin/libraries');
    if (err) error = err;
    libraries = (data ?? []).filter((l) => l.kind === 'radio');
    loaded = true;
  });

  async function loadStations() {
    if (!libraryId) {
      stations = null;
      return;
    }
    const { data, error: err } = await api<AdminStation[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/stations`,
    );
    if (err) error = err;
    stations = data ?? [];
  }

  $effect(() => {
    void libraryId;
    results = null;
    void loadStations();
  });

  function pickLibrary(id: string) {
    void goto(`/admin/livetv/radio?library=${encodeURIComponent(id)}`, { keepFocus: true });
  }

  async function add(body: Record<string, unknown>, what: string): Promise<boolean> {
    if (!libraryId || busy) return false;
    busy = true;
    error = null;
    notice = null;
    const { data, error: err } = await api<AdminStation>(
      `/api/v1/admin/livetv/libraries/${libraryId}/stations`,
      { method: 'POST', body: JSON.stringify(body) },
    );
    busy = false;
    if (!data) {
      error = err ?? `Could not add ${what}.`;
      return false;
    }
    notice = `Added “${data.name}”.`;
    await loadStations();
    return true;
  }

  async function addByAddress(event: SubmitEvent) {
    event.preventDefault();
    const ok = await add(
      { name: form.name, url: form.url, group: form.group || null },
      'that station',
    );
    if (ok) form = { name: '', url: '', group: '' };
  }

  /** A refusal is said at the station: the results can be far down the page. */
  async function addResult(r: RadioDirectoryResult) {
    if (await add({ stationuuid: r.stationuuid }, r.name)) {
      r.added = true;
      return;
    }
    r.refused = error;
    error = null;
  }

  async function find(event: SubmitEvent) {
    event.preventDefault();
    if (!libraryId || searching) return;
    searching = true;
    error = null;
    notice = null;
    const { data, error: err } = await api<RadioDirectoryResult[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/stations/search`,
      {
        method: 'POST',
        body: JSON.stringify({
          query: search.query,
          country: search.country || null,
          tag: search.tag || null,
        }),
      },
    );
    searching = false;
    if (data) results = data;
    else error = err ?? 'The search failed.';
  }

  async function remove(s: AdminStation) {
    if (!confirm(`Remove “${s.name}”? Listeners' favourites of it go too.`)) return;
    error = null;
    notice = null;
    const { data, error: err } = await api<{ channels_removed: number }>(
      `/api/v1/admin/livetv/stations/${s.id}`,
      { method: 'DELETE' },
    );
    if (data) {
      notice = `Removed “${s.name}”.`;
      await loadStations();
    } else error = err ?? 'Could not remove that station.';
  }
</script>

<p><a class="link" href={`/admin/livetv${libraryId ? `?library=${libraryId}` : ''}`}>← Live TV</a></p>
<h2>Radio stations</h2>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

{#if !loaded}
  <p class="dim">Loading…</p>
{:else if libraries.length === 0}
  <p class="dim">
    There is no radio library yet. On <a class="link" href="/admin/library">Server → Library</a>,
    add a library of kind Radio (it has no folders), and grant it to the profiles that should
    listen.
  </p>
{:else}
  {#if libraries.length > 1}
    <div class="row">
      <label for="radio-library">Library</label>
      <select
        id="radio-library"
        value={libraryId}
        onchange={(e) => pickLibrary((e.currentTarget as HTMLSelectElement).value)}
      >
        {#each libraries as lib (lib.id)}
          <option value={lib.id}>{lib.name}</option>
        {/each}
      </select>
    </div>
  {/if}

  {#if library}
    <p class="actions">
      <a class="btn" href={`/admin/livetv/channels?library=${library.id}`}>Edit stations</a>
      <a class="btn" href={`/admin/livetv?library=${library.id}`}>Playlists of stations</a>
    </p>

    <h3>The station list</h3>
    {#if stations === null}
      <p class="dim">Loading…</p>
    {:else if stations.length === 0}
      <p class="dim">No stations added by hand yet. Add one by its address, or find one below.</p>
    {:else}
      <div class="table-wrap">
        <table data-testid="station-list">
          <thead>
            <tr><th>Station</th><th>Group</th><th>From</th><th>Added</th><th>Actions</th></tr>
          </thead>
          <tbody>
            {#each stations as s (s.id)}
              <tr>
                <td>
                  {s.name}
                  <div class="dim small">
                    {s.host ?? 'unreadable address'}{#if s.credentials}
                      · credentials present{/if}{#if !s.available} · unavailable{/if}
                  </div>
                </td>
                <td>{s.group ?? '—'}</td>
                <td>{s.stationuuid ? 'radio-browser.info' : 'its address'}</td>
                <td>{formatDateTime(s.created_at)}</td>
                <td>
                  <button class="btn small danger" onclick={() => void remove(s)}>Remove</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    <form class="form" onsubmit={addByAddress}>
      <h3>Add a station by its address</h3>
      <div class="field">
        <label for="st-name">Name</label>
        <input id="st-name" type="text" maxlength="200" bind:value={form.name} required />
      </div>
      <div class="field">
        <label for="st-url">Stream address (Icecast / Shoutcast MP3 or AAC, or an HLS .m3u8)</label>
        <input
          id="st-url"
          type="text"
          inputmode="url"
          autocomplete="off"
          spellcheck="false"
          placeholder="https://…"
          bind:value={form.url}
          required
        />
      </div>
      <div class="field">
        <label for="st-group">Group (optional, such as News or Jazz)</label>
        <input id="st-group" type="text" maxlength="200" bind:value={form.group} />
      </div>
      <p class="dim small">
        Parlour reads the address once now: a web page or a playlist file (.pls, .m3u) is refused,
        so give the stream's own address. It is kept by the server and never shown again, only its
        host.
      </p>
      <button class="btn primary" type="submit" disabled={busy}>{busy ? 'Adding…' : 'Add station'}</button>
    </form>

    <form class="form" onsubmit={find}>
      <h3>Find a station on radio-browser.info</h3>
      <div class="row wrap">
        <div class="field grow">
          <label for="rb-q">Name</label>
          <input id="rb-q" type="search" maxlength="200" bind:value={search.query} required />
        </div>
        <div class="field">
          <label for="rb-c">Country (two letters)</label>
          <input id="rb-c" type="text" maxlength="2" size="3" bind:value={search.country} />
        </div>
        <div class="field">
          <label for="rb-t">Tag</label>
          <input id="rb-t" type="text" maxlength="100" bind:value={search.tag} />
        </div>
      </div>
      <p class="dim small">
        The search is sent from the server to radio-browser.info, a free public directory of
        stations. Working stations only, the most played first.
      </p>
      <button class="btn" type="submit" disabled={searching}>{searching ? 'Searching…' : 'Search'}</button>
    </form>

    {#if results !== null}
      {#if results.length === 0}
        <p class="dim">No station matched.</p>
      {:else}
        <div class="table-wrap">
          <table data-testid="results">
            <thead>
              <tr><th>Station</th><th>Stream</th><th>Country</th><th>Tags</th><th></th></tr>
            </thead>
            <tbody>
              {#each results as r (r.stationuuid)}
                <tr>
                  <td>
                    {r.name}
                    <div class="dim small">{r.host ?? 'no stream address'}</div>
                  </td>
                  <td>
                    {r.hls ? 'HLS' : (r.codec ?? '?')}{r.bitrate ? ` · ${r.bitrate} kbps` : ''}
                    {#if !r.playable}
                      <div class="dim small warn">the web player can't play this</div>
                    {/if}
                  </td>
                  <td>{r.countrycode ?? '—'}{r.language ? ` · ${r.language}` : ''}</td>
                  <td class="small">{r.tags.join(', ')}</td>
                  <td>
                    {#if r.added}
                      <span class="dim">Added</span>
                    {:else}
                      <button
                        class="btn small"
                        type="button"
                        disabled={busy || !r.host}
                        onclick={() => void addResult(r)}>Add</button
                      >
                      {#if r.refused}<div class="small warn refused" role="alert">{r.refused}</div>{/if}
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    {/if}
  {/if}
{/if}

<style>
  .link {
    color: var(--accent);
  }
  .small {
    font-size: 0.85rem;
  }
  .warn {
    color: var(--danger);
  }
  .refused {
    min-width: 10rem;
  }
  .wrap {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem;
  }
  .grow {
    flex: 1;
    min-width: 12rem;
  }
  h3 {
    margin-top: 1.4rem;
  }
</style>
