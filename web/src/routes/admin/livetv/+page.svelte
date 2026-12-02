<script lang="ts">
  // Server → Live TV (LTV4, D42/D43): a Live TV library's sources. An
  // admin adds an M3U playlist, chooses whether it carries every
  // channel ("all") or only the ones ticked ("chosen"), and sees each
  // source's refresh state and counts. A source's address can hold the
  // account's credentials, so after it is added the page only ever
  // shows its host and whether credentials are present. Channels are
  // edited on the Channels page; ticking happens on a source's page.
  //
  // LTV8 (D42): two optional inputs, both off until added here. An
  // HDHomeRun tuner is added by its address (no network scan); the
  // server reads its discover.json at once and its tuner count becomes
  // the source's limit. "Dispatcharr" is a preset: its M3U and EPG links
  // make a playlist source and a guide source in one go.
  //
  // LTV10: radio libraries are managed here too. Their sources are M3U
  // playlists of stations and the station list (stations added one by
  // one on the Radio stations page); no tuner, no Dispatcharr, no guide.
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import {
    formatDateTime,
    sourceState,
    type Job,
    type Library,
    type LiveTvGuideSource,
    type LiveTvSource,
    type SelectionMode,
  } from '$lib/types';

  type AddKind = 'm3u' | 'hdhomerun' | 'dispatcharr';
  const DEFAULT_SCHEDULE = '0 9 * * *';
  const emptyForm = () => ({
    name: '',
    address: '',
    epgAddress: '',
    mode: '' as SelectionMode | '',
    userAgent: '',
    schedule: DEFAULT_SCHEDULE,
  });

  let libraries = $state<Library[]>([]);
  let loaded = $state(false);
  let sources = $state<LiveTvSource[] | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let adding = $state(false);
  let addKind = $state<AddKind>('m3u');
  let form = $state(emptyForm());

  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);
  const radio = $derived(library?.kind === 'radio');

  // A radio library takes playlists of stations only.
  $effect(() => {
    if (radio && addKind !== 'm3u') addKind = 'm3u';
  });

  onMount(async () => {
    const { data, error: err } = await api<Library[]>('/api/v1/admin/libraries');
    if (err) error = err;
    libraries = (data ?? []).filter((l) => l.kind === 'livetv' || l.kind === 'radio');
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
    const carries =
      form.mode === 'all'
        ? 'every channel it lists will be carried.'
        : 'tick the channels to carry on its page.';
    if (addKind === 'dispatcharr') {
      const { data, error: err } = await api<{
        source: LiveTvSource;
        guide_source: LiveTvGuideSource;
      }>(`/api/v1/admin/livetv/libraries/${libraryId}/dispatcharr`, {
        method: 'POST',
        body: JSON.stringify({
          name: form.name || null,
          m3u_address: form.address,
          epg_address: form.epgAddress,
          selection_mode: form.mode,
          user_agent: form.userAgent || null,
        }),
      });
      adding = false;
      if (data) {
        notice = `Added Dispatcharr as the playlist “${data.source.name}” and the guide “${data.guide_source.name}”. Both first refreshes are queued; ${carries}`;
        form = emptyForm();
        await loadSources();
      } else error = err ?? 'Could not add Dispatcharr.';
      return;
    }
    const { data, error: err } = await api<LiveTvSource>(
      `/api/v1/admin/livetv/libraries/${libraryId}/sources`,
      {
        method: 'POST',
        body: JSON.stringify({
          name: form.name,
          kind: addKind,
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
        addKind === 'hdhomerun'
          ? `Added the tuner “${data.name}” (${tunerFacts(data)}). Its lineup is being read; ${carries}`
          : `Added “${data.name}”. Its first refresh is queued; ${carries}`;
      form = emptyForm();
      await loadSources();
    } else error = err ?? 'Could not add that source.';
  }

  function tunerFacts(s: LiveTvSource): string {
    const tuners = `${s.max_streams} tuner${s.max_streams === 1 ? '' : 's'}`;
    return s.device_id ? `HDHomeRun ${s.device_id}, ${tuners}` : tuners;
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
    There is no Live TV or radio library yet. On
    <a class="link" href="/admin/library">Server → Library</a>, add a library of kind Live TV or
    Radio (neither has folders). Its playlists are then added here.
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
          <option value={lib.id}>{lib.name}{lib.kind === 'radio' ? ' (radio)' : ''}</option>
        {/each}
      </select>
    </div>
  {/if}

  {#if library}
    <p class="actions">
      {#if radio}
        <a class="btn" href={`/admin/livetv/radio?library=${library.id}`}>Radio stations</a>
        <a class="btn" href={`/admin/livetv/channels?library=${library.id}`}>Edit stations</a>
      {:else}
        <a class="btn" href={`/admin/livetv/channels?library=${library.id}`}>Edit channels</a>
        <a class="btn" href={`/admin/livetv/guide?library=${library.id}`}>Guide (XMLTV)</a>
      {/if}
      <button class="btn" type="button" onclick={fetchLogos}>Fetch logos</button>
    </p>

    <h3>Sources</h3>
    {#if sources === null}
      <p class="dim">Loading…</p>
    {:else if sources.length === 0}
      <p class="dim">
        {#if radio}
          No sources yet. Add stations one by one on
          <a class="link" href={`/admin/livetv/radio?library=${library.id}`}>Radio stations</a>, or an
          M3U playlist of stations below.
        {:else}
          No sources yet. Add an M3U playlist, a tuner or Dispatcharr below.
        {/if}
      </p>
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
                  {#if s.kind === 'stations'}
                    <a class="link" href={`/admin/livetv/radio?library=${library.id}`}>{s.name}</a>
                    <div class="dim small">station list (added by hand; never refreshed)</div>
                  {:else}
                    <a class="link" href={`/admin/livetv/sources/${s.id}`}>{s.name}</a>
                    <div class="dim small">
                      {s.host ?? 'unreadable address'}{#if s.credentials}
                        · credentials present{/if}
                    </div>
                  {/if}
                  {#if s.kind === 'hdhomerun'}
                    <div class="dim small" data-testid="tuner-facts">{tunerFacts(s)}</div>
                  {/if}
                </td>
                <td>{s.selection_mode === 'all' ? 'Every channel' : 'Chosen channels'}</td>
                <td>
                  {s.available_streams} of {s.streams} available
                  <div class="dim small">{s.carried_streams} carried · {s.channels} channels</div>
                  {#if s.drm_streams > 0}
                    <div class="dim small">{s.drm_streams} copy-protected (can't be played)</div>
                  {/if}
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
                    {#if s.kind === 'stations'}
                      <a class="btn small" href={`/admin/livetv/radio?library=${library.id}`}
                        >Manage</a
                      >
                    {:else}
                      <a class="btn small" href={`/admin/livetv/sources/${s.id}`}>Manage</a>
                      <button class="btn small" onclick={() => refresh(s)}>Refresh now</button>
                    {/if}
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
      <h3>Add a source</h3>
      <fieldset class="field">
        <legend>What it is</legend>
        <label class="choice">
          <input type="radio" name="src-kind" value="m3u" bind:group={addKind} />
          {radio ? 'An M3U playlist of stations' : "An M3U playlist (an IPTV provider's link)"}
        </label>
        {#if !radio}
          <label class="choice">
            <input type="radio" name="src-kind" value="hdhomerun" bind:group={addKind} />
            An HDHomeRun tuner, by its address
          </label>
          <label class="choice">
            <input type="radio" name="src-kind" value="dispatcharr" bind:group={addKind} />
            Dispatcharr (its M3U and EPG links)
          </label>
        {/if}
      </fieldset>
      <div class="field">
        <label for="src-name"
          >Name{addKind === 'dispatcharr' ? ' (blank: “Dispatcharr”)' : ''}</label
        >
        <input
          id="src-name"
          type="text"
          maxlength="200"
          placeholder={addKind === 'hdhomerun' ? 'HDHomeRun' : ''}
          bind:value={form.name}
          required={addKind !== 'dispatcharr'}
        />
      </div>
      <div class="field">
        <label for="src-address"
          >{addKind === 'hdhomerun'
            ? 'Tuner address (IP address or host name, or an HDHR link)'
            : addKind === 'dispatcharr'
              ? 'M3U link'
              : 'Playlist address'}</label
        >
        <input
          id="src-address"
          type="text"
          inputmode="url"
          autocomplete="off"
          spellcheck="false"
          placeholder={addKind === 'hdhomerun' ? '192.168.1.50' : 'https://…'}
          bind:value={form.address}
          required
        />
      </div>
      {#if addKind === 'dispatcharr'}
        <div class="field">
          <label for="src-epg">EPG link</label>
          <input
            id="src-epg"
            type="text"
            inputmode="url"
            autocomplete="off"
            spellcheck="false"
            placeholder="https://…"
            bind:value={form.epgAddress}
            required
          />
        </div>
      {/if}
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
      {#if addKind !== 'dispatcharr'}
        <div class="field">
          <label for="src-schedule">Refresh schedule (cron, UTC; daily at 09:00 by default)</label>
          <input id="src-schedule" class="mono" type="text" bind:value={form.schedule} required />
        </div>
      {/if}
      {#if addKind === 'hdhomerun'}
        <p class="dim small" data-testid="tuner-hint">
          Parlour doesn't search the network: give the tuner's address. It reads the tuner now, and
          its tuner count becomes the most channels played at once. Copy-protected (DRM) channels are
          listed but can't be played. A tuner has no guide of its own: add an XMLTV guide on
          <a class="link" href={`/admin/livetv/guide?library=${library.id}`}>Guide (XMLTV)</a>.
          Dispatcharr's HDHR link works here too.
        </p>
      {:else if addKind === 'dispatcharr'}
        <p class="dim small" data-testid="dispatcharr-hint">
          Dispatcharr lists both links for each channel profile. This adds a playlist source and a
          guide source, both named as above, refreshed daily (09:00 and 09:30 UTC); each can be
          changed or removed on its own afterwards. To use Dispatcharr's HDHomeRun link instead, add
          it as an HDHomeRun tuner.
        </p>
      {/if}
      <p class="dim small">
        The {addKind === 'dispatcharr' ? 'links are' : 'address is'} kept by the server and never shown
        again, only {addKind === 'dispatcharr' ? 'their hosts' : 'its host'}. The first refresh runs as
        soon as the source is added.
      </p>
      <button class="btn primary" type="submit" disabled={adding}
        >{adding
          ? 'Adding…'
          : addKind === 'hdhomerun'
            ? 'Add tuner'
            : addKind === 'dispatcharr'
              ? 'Add Dispatcharr'
              : 'Add source'}</button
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
