<script lang="ts">
  // Server → Live TV (LTV4, D42/D43): a Live TV library's sources. An
  // admin adds an M3U playlist, chooses whether it carries every
  // channel ("all") or only the ones ticked ("chosen"), and sees each
  // source's refresh state and counts. A source's address can hold the
  // account's credentials, so after it is added the page only ever
  // shows its host and whether credentials are present. Channels are
  // edited on the Channels page; ticking happens on a source's page.
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import {
    formatDateTime,
    sourceState,
    type Job,
    type Library,
    type LiveTvSource,
    type SelectionMode,
  } from '$lib/types';

  let libraries = $state<Library[]>([]);
  let loaded = $state(false);
  let sources = $state<LiveTvSource[] | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let adding = $state(false);
  let form = $state({
    name: '',
    address: '',
    mode: '' as SelectionMode | '',
    userAgent: '',
    schedule: '0 9 * * *',
  });

  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);

  onMount(async () => {
    const { data, error: err } = await api<Library[]>('/api/v1/admin/libraries');
    if (err) error = err;
    libraries = (data ?? []).filter((l) => l.kind === 'livetv');
    loaded = true;
  });

  async function loadSources() {
    if (!libraryId) {
      sources = null;
      return;
    }
    const { data, error: err } = await api<LiveTvSource[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/sources`,
    );
    if (err) error = err;
    sources = data ?? [];
  }

  $effect(() => {
    void libraryId;
    void loadSources();
  });

  function pickLibrary(id: string) {
    void goto(`/admin/livetv?library=${encodeURIComponent(id)}`, { keepFocus: true });
  }

  async function addSource(event: SubmitEvent) {
    event.preventDefault();
    if (!libraryId || adding) return;
    error = null;
    notice = null;
    if (!form.mode) {
      error = 'Choose whether this source carries every channel or only the ones you tick.';
      return;
    }
    adding = true;
    const { data, error: err } = await api<LiveTvSource>(
      `/api/v1/admin/livetv/libraries/${libraryId}/sources`,
      {
        method: 'POST',
        body: JSON.stringify({
          name: form.name,
          address: form.address,
          selection_mode: form.mode,
          user_agent: form.userAgent || null,
          refresh_schedule: form.schedule,
        }),
      },
    );
    adding = false;
    if (data) {
      notice =
        form.mode === 'all'
          ? `Added “${data.name}”. Its first refresh is queued; every channel it lists will be carried.`
          : `Added “${data.name}”. Its first refresh is queued; tick the channels to carry on its page.`;
      form = { name: '', address: '', mode: '', userAgent: '', schedule: '0 9 * * *' };
      await loadSources();
    } else error = err ?? 'Could not add that source.';
  }

  async function refresh(s: LiveTvSource) {
    error = null;
    notice = null;
    const { status, error: err } = await api<Job>(
      `/api/v1/admin/livetv/sources/${s.id}/refresh`,
      { method: 'POST' },
    );
    if (status === 202) notice = `A refresh of “${s.name}” is queued.`;
    else error = err ?? 'Could not queue the refresh.';
  }

  async function remove(s: LiveTvSource) {
    if (
      !confirm(
        `Remove “${s.name}”? Its ${s.streams} streams go, and so does every channel left with no stream.`,
      )
    )
      return;
    error = null;
    notice = null;
    const { data, error: err } = await api<{ streams_removed: number; channels_removed: number }>(
      `/api/v1/admin/livetv/sources/${s.id}`,
      { method: 'DELETE' },
    );
    if (data) {
      notice = `Removed “${s.name}”: ${data.streams_removed} streams and ${data.channels_removed} channels.`;
      await loadSources();
    } else error = err ?? 'Could not remove that source.';
  }

  async function fetchLogos() {
    if (!libraryId) return;
    error = null;
    notice = null;
    const { status, error: err } = await api<Job>(
      `/api/v1/admin/livetv/libraries/${libraryId}/logos`,
      { method: 'POST' },
    );
    if (status === 202) notice = 'Fetching channel logos is queued.';
    else error = err ?? 'Could not queue the logos.';
  }
</script>

<h2>Live TV</h2>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}
  <p class="notice" role="status">{notice} <a class="link" href="/admin/jobs">Open Jobs</a></p>
{/if}

{#if !loaded}
  <p class="dim">Loading…</p>
{:else if libraries.length === 0}
  <p class="dim">
    There is no Live TV library yet. On <a class="link" href="/admin/library">Server → Library</a>,
    add a library of kind Live TV (it has no folders). Its playlists are then added here.
  </p>
{:else}
  {#if libraries.length > 1}
    <div class="row">
      <label for="livetv-library">Library</label>
      <select
        id="livetv-library"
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
      <a class="btn" href={`/admin/livetv/channels?library=${library.id}`}>Edit channels</a>
      <a class="btn" href={`/admin/livetv/guide?library=${library.id}`}>Guide (XMLTV)</a>
      <button class="btn" type="button" onclick={fetchLogos}>Fetch logos</button>
    </p>

    <h3>Sources</h3>
    {#if sources === null}
      <p class="dim">Loading…</p>
    {:else if sources.length === 0}
      <p class="dim">No sources yet. Add an M3U playlist below.</p>
    {:else}
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Source</th>
              <th>Carries</th>
              <th>Streams</th>
              <th>Last refresh</th>
              <th>Status</th>
              <th>Next refresh</th>
              <th>Actions</th>
            </tr>
          </thead>
          <tbody>
            {#each sources as s (s.id)}
              {@const st = sourceState(s)}
              <tr>
                <td>
                  <a class="link" href={`/admin/livetv/sources/${s.id}`}>{s.name}</a>
                  <div class="dim small">
                    {s.host ?? 'unreadable address'}{#if s.credentials}
                      · credentials present{/if}
                  </div>
                </td>
                <td>{s.selection_mode === 'all' ? 'Every channel' : 'Chosen channels'}</td>
                <td>
                  {s.available_streams} of {s.streams} available
                  <div class="dim small">{s.carried_streams} carried · {s.channels} channels</div>
                </td>
                <td>{s.last_checked_at ? formatDateTime(s.last_checked_at) : '—'}</td>
                <td class:bad={st.bad}>
                  {st.text}
                  {#if s.last_error}<div class="dim small">{s.last_error}</div>{/if}
                </td>
                <td>
                  {s.next_refresh_at ? formatDateTime(s.next_refresh_at) : '—'}
                  <div class="dim small mono">{s.refresh_schedule} UTC</div>
                </td>
                <td>
                  <div class="actions">
                    <a class="btn small" href={`/admin/livetv/sources/${s.id}`}>Manage</a>
                    <button class="btn small" onclick={() => refresh(s)}>Refresh now</button>
                    <button class="btn small danger" onclick={() => remove(s)}>Remove</button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    <form class="form" onsubmit={addSource}>
      <h3>Add an M3U playlist</h3>
      <div class="field">
        <label for="src-name">Name</label>
        <input id="src-name" type="text" maxlength="200" bind:value={form.name} required />
      </div>
      <div class="field">
        <label for="src-address">Playlist address</label>
        <input
          id="src-address"
          type="text"
          inputmode="url"
          autocomplete="off"
          spellcheck="false"
          placeholder="https://…"
          bind:value={form.address}
          required
        />
      </div>
      <fieldset class="field">
        <legend>Which channels it carries</legend>
        <label class="choice">
          <input type="radio" name="src-mode" value="all" bind:group={form.mode} />
          Every channel it lists, new ones included
        </label>
        <label class="choice">
          <input type="radio" name="src-mode" value="chosen" bind:group={form.mode} />
          Only the channels I tick (new ones wait to be ticked)
        </label>
      </fieldset>
      <div class="field">
        <label for="src-ua">User-Agent (blank: Parlour's own)</label>
        <input id="src-ua" type="text" maxlength="500" bind:value={form.userAgent} />
      </div>
      <div class="field">
        <label for="src-schedule">Refresh schedule (cron, UTC; daily at 09:00 by default)</label>
        <input id="src-schedule" class="mono" type="text" bind:value={form.schedule} required />
      </div>
      <p class="dim small">
        The address is kept by the server and never shown again, only its host. The first refresh
        runs as soon as the source is added.
      </p>
      <button class="btn primary" type="submit" disabled={adding}
        >{adding ? 'Adding…' : 'Add source'}</button
      >
    </form>
  {/if}
{/if}

<style>
  .link {
    color: var(--accent);
  }
  .small {
    font-size: 0.85rem;
  }
  .bad {
    color: var(--danger);
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0 0 0.9rem;
  }
  legend {
    margin-bottom: 0.3rem;
  }
  .choice {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    font-weight: normal;
  }
  h3 {
    margin-top: 1.4rem;
  }
</style>
