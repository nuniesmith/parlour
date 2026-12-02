<script lang="ts">
  // Server → Live TV → Guide (LTV5, D43). A Live TV library's XMLTV
  // guide sources and how its channels are matched to them. A guide
  // source feeds the guide only, never channels. A playlist's own guide
  // address (url-tvg) is offered as a suggestion and added only when
  // the admin picks it. Addresses can hold the account's credentials:
  // after a guide is added the page only shows its host. Channels are
  // matched by tvg-id, then by name (case, punctuation and HD/FHD-style
  // suffixes ignored); a link set by hand is never changed by matching.
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import {
    formatDateTime,
    GUIDE_MATCH_LABELS,
    sourceState,
    type ChannelGuide,
    type GuideChannelOption,
    type GuideMatchCounts,
    type GuideOverview,
    type GuideSuggestion,
    type GuideSuggestions,
    type Job,
    type Library,
    type LiveTvGuideSource,
  } from '$lib/types';

  const DEFAULT_SCHEDULE = '30 9 * * *';

  let libraries = $state<Library[]>([]);
  let loaded = $state(false);
  let overview = $state<GuideOverview | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let form = $state({
    name: '',
    address: '',
    userAgent: '',
    priority: 0,
    schedule: DEFAULT_SCHEDULE,
  });
  let suggestion = $state<GuideSuggestion | null>(null);
  let suggestions = $state<GuideSuggestions | null>(null);
  let suggesting = $state(false);
  let editing = $state<string | null>(null);
  let edit = $state({ name: '', address: '', userAgent: '', priority: 0, schedule: '' });
  let uploadInput = $state<HTMLInputElement | null>(null);
  let show = $state<'all' | 'unmatched' | 'manual'>('all');
  let search = $state('');
  let linking = $state<string | null>(null);
  let pickerQuery = $state('');
  let options = $state<GuideChannelOption[] | null>(null);

  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);
  const counts = $derived<GuideMatchCounts | null>(overview?.counts ?? null);
  const visible = $derived(
    (overview?.channels ?? []).filter((c) => {
      if (show === 'unmatched' && (c.guide_match === 'manual' || c.guide)) return false;
      if (show === 'manual' && c.guide_match !== 'manual') return false;
      return !search || c.name.toLowerCase().includes(search.toLowerCase());
    }),
  );

  onMount(async () => {
    const { data, error: err } = await api<Library[]>('/api/v1/admin/libraries');
    if (err) error = err;
    libraries = (data ?? []).filter((l) => l.kind === 'livetv');
    loaded = true;
  });

  async function load() {
    if (!libraryId) {
      overview = null;
      return;
    }
    const { data, error: err } = await api<GuideOverview>(
      `/api/v1/admin/livetv/libraries/${libraryId}/guide`,
    );
    if (err) error = err;
    overview = data;
  }

  $effect(() => {
    void libraryId;
    suggestions = null;
    suggestion = null;
    void load();
  });

  function pickLibrary(id: string) {
    void goto(`/admin/livetv/guide?library=${encodeURIComponent(id)}`, { keepFocus: true });
  }

  function clearMessages() {
    error = null;
    notice = null;
  }

  async function suggest() {
    if (!libraryId || suggesting) return;
    clearMessages();
    suggesting = true;
    const { data, error: err } = await api<GuideSuggestions>(
      `/api/v1/admin/livetv/libraries/${libraryId}/guide-suggestions`,
    );
    suggesting = false;
    if (data) suggestions = data;
    else error = err ?? 'Could not read the playlists.';
  }

  function useSuggestion(s: GuideSuggestion) {
    suggestion = s;
    form.address = '';
    if (!form.name) form.name = `${s.source} guide`;
  }

  async function addSource(event: SubmitEvent) {
    event.preventDefault();
    if (!libraryId || busy) return;
    clearMessages();
    const body: Record<string, unknown> = {
      name: form.name,
      user_agent: form.userAgent || null,
      priority: Number(form.priority),
      refresh_schedule: form.schedule,
    };
    if (suggestion) body.suggestion = { source_id: suggestion.source_id, key: suggestion.key };
    else body.address = form.address;
    busy = true;
    const { data, error: err } = await api<LiveTvGuideSource>(
      `/api/v1/admin/livetv/libraries/${libraryId}/guide-sources`,
      { method: 'POST', body: JSON.stringify(body) },
    );
    busy = false;
    if (data) {
      notice = `Added “${data.name}”. Its first refresh is queued; channels are matched when it lands.`;
      form = { name: '', address: '', userAgent: '', priority: 0, schedule: DEFAULT_SCHEDULE };
      suggestion = null;
      suggestions = null;
      await load();
    } else error = err ?? 'Could not add that guide.';
  }

  async function refresh(s: LiveTvGuideSource) {
    clearMessages();
    const { status, error: err } = await api<Job>(
      `/api/v1/admin/livetv/guide-sources/${s.id}/refresh`,
      { method: 'POST' },
    );
    if (status === 202) notice = `A refresh of “${s.name}” is queued.`;
    else error = err ?? 'Could not queue the refresh.';
  }

  function startEdit(s: LiveTvGuideSource) {
    editing = s.id;
    edit = {
      name: s.name,
      address: '',
      userAgent: s.user_agent ?? '',
      priority: s.priority,
      schedule: s.refresh_schedule,
    };
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!editing || busy) return;
    clearMessages();
    const body: Record<string, unknown> = {
      name: edit.name,
      user_agent: edit.userAgent || null,
      priority: Number(edit.priority),
      refresh_schedule: edit.schedule,
    };
    if (edit.address.trim()) body.address = edit.address;
    busy = true;
    const { data, error: err } = await api<{ matching: GuideMatchCounts | null }>(
      `/api/v1/admin/livetv/guide-sources/${editing}`,
      { method: 'PUT', body: JSON.stringify(body) },
    );
    busy = false;
    if (data) {
      notice = data.matching
        ? `Saved. Channels were matched again (${data.matching.changed} changed).`
        : 'Saved.';
      editing = null;
      await load();
    } else error = err ?? 'Could not save the guide.';
  }

  async function upload(event: SubmitEvent) {
    event.preventDefault();
    const file = uploadInput?.files?.[0];
    if (!editing || !file || busy) return;
    clearMessages();
    busy = true;
    const res = await fetch(`/api/v1/admin/livetv/guide-sources/${editing}/guide`, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/octet-stream' },
      body: file,
    });
    busy = false;
    const body = await res.json().catch(() => null);
    if (res.ok) {
      notice = `Applied the file: ${body?.channels ?? 0} channels, ${body?.programmes ?? 0} programmes.`;
      if (uploadInput) uploadInput.value = '';
      await load();
    } else error = body?.error?.message ?? `HTTP ${res.status}`;
  }

  async function remove(s: LiveTvGuideSource) {
    if (
      !confirm(
        `Remove “${s.name}”? Its guide goes, and the channels linked to it are matched again without it.`,
      )
    )
      return;
    clearMessages();
    const { data, error: err } = await api<{ channels_removed: number; programmes_removed: number }>(
      `/api/v1/admin/livetv/guide-sources/${s.id}`,
      { method: 'DELETE' },
    );
    if (data) {
      notice = `Removed “${s.name}”: ${data.channels_removed} guide channels and ${data.programmes_removed} programmes.`;
      if (editing === s.id) editing = null;
      await load();
    } else error = err ?? 'Could not remove that guide.';
  }

  async function matchAgain() {
    if (!libraryId) return;
    clearMessages();
    const { data, error: err } = await api<GuideMatchCounts>(
      `/api/v1/admin/livetv/libraries/${libraryId}/guide/match`,
      { method: 'POST' },
    );
    if (data) {
      notice = `Matched again: ${data.changed} link${data.changed === 1 ? '' : 's'} changed.`;
      await load();
    } else error = err ?? 'Could not match the channels.';
  }

  async function openPicker(c: ChannelGuide) {
    linking = c.id;
    pickerQuery = c.name;
    await findOptions();
  }

  async function findOptions() {
    if (!libraryId) return;
    const q = encodeURIComponent(pickerQuery.trim());
    const { data, error: err } = await api<GuideChannelOption[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/guide-channels?q=${q}`,
    );
    if (err) error = err;
    options = data ?? [];
  }

  async function setLink(c: ChannelGuide, body: Record<string, unknown>) {
    clearMessages();
    const { data, error: err } = await api<{ guide_match: string | null }>(
      `/api/v1/admin/livetv/channels/${c.id}/guide`,
      { method: 'PUT', body: JSON.stringify(body) },
    );
    if (data) {
      linking = null;
      options = null;
      await load();
    } else error = err ?? 'Could not change the guide link.';
  }

  function timeOf(iso: string): string {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }
</script>

<h2>Live TV guide</h2>
<p class="dim">
  <a class="link" href={libraryId ? `/admin/livetv?library=${libraryId}` : '/admin/livetv'}
    >← Live TV sources</a
  >
</p>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}
  <p class="notice" role="status">{notice} <a class="link" href="/admin/jobs">Open Jobs</a></p>
{/if}

{#if !loaded}
  <p class="dim">Loading…</p>
{:else if libraries.length === 0}
  <p class="dim">
    There is no Live TV library yet. On <a class="link" href="/admin/library">Server → Library</a>,
    add a library of kind Live TV first.
  </p>
{:else}
  {#if libraries.length > 1}
    <div class="row">
      <label for="guide-library">Library</label>
      <select
        id="guide-library"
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
    <h3>Guide sources</h3>
    {#if overview === null}
      <p class="dim">Loading…</p>
    {:else if overview.sources.length === 0}
      <p class="dim">No guide yet. Add an XMLTV guide below, or take one a playlist suggests.</p>
    {:else}
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Guide</th>
              <th>Priority</th>
              <th>Channels</th>
              <th>Programmes</th>
              <th>Last refresh</th>
              <th>Status</th>
              <th>Next refresh</th>
              <th>Actions</th>
            </tr>
          </thead>
          <tbody>
            {#each overview.sources as s (s.id)}
              {@const st = sourceState(s)}
              <tr>
                <td>
                  {s.name}
                  <div class="dim small">
                    {s.host ?? 'unreadable address'}{#if s.credentials}
                      · credentials present{/if}
                  </div>
                </td>
                <td>{s.priority}</td>
                <td>
                  {s.available_channels} of {s.channels} listed
                  <div class="dim small">{s.linked_channels} linked</div>
                </td>
                <td>
                  {s.programmes}
                  {#if s.guide_until}<div class="dim small">
                      until {formatDateTime(s.guide_until)}
                    </div>{/if}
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
                    <button class="btn small" onclick={() => refresh(s)}>Refresh now</button>
                    <button class="btn small" onclick={() => startEdit(s)}>Edit</button>
                    <button class="btn small danger" onclick={() => remove(s)}>Remove</button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="dim small">
        When several guides list a channel, the lower priority number comes first. A tvg-id match
        in any guide still beats a name match.
      </p>
    {/if}

    {#if editing}
      <form class="form" onsubmit={save}>
        <h3>Edit guide</h3>
        <div class="field">
          <label for="ed-name">Name</label>
          <input id="ed-name" type="text" maxlength="200" bind:value={edit.name} required />
        </div>
        <div class="field">
          <label for="ed-address">New address (blank keeps the current one)</label>
          <input
            id="ed-address"
            type="text"
            inputmode="url"
            autocomplete="off"
            spellcheck="false"
            bind:value={edit.address}
          />
        </div>
        <div class="field">
          <label for="ed-ua">User-Agent (blank: Parlour's own)</label>
          <input id="ed-ua" type="text" maxlength="500" bind:value={edit.userAgent} />
        </div>
        <div class="field">
          <label for="ed-priority">Priority (0–1000, lower first)</label>
          <input id="ed-priority" type="number" min="0" max="1000" bind:value={edit.priority} />
        </div>
        <div class="field">
          <label for="ed-schedule">Refresh schedule (cron, UTC)</label>
          <input id="ed-schedule" class="mono" type="text" bind:value={edit.schedule} required />
        </div>
        <div class="actions">
          <button class="btn primary" type="submit" disabled={busy}>Save</button>
          <button class="btn" type="button" onclick={() => (editing = null)}>Cancel</button>
        </div>
      </form>
      <form class="form" onsubmit={upload}>
        <h3>Upload a guide file</h3>
        <p class="dim small">
          An XMLTV file (.xml or .xml.gz) is applied now, by the same rules as a refresh. A file
          that isn't a guide changes nothing.
        </p>
        <div class="field">
          <input type="file" accept=".xml,.gz,application/xml,text/xml" bind:this={uploadInput} />
        </div>
        <button class="btn" type="submit" disabled={busy}>Upload</button>
      </form>
    {/if}

    <form class="form" onsubmit={addSource}>
      <h3>Add an XMLTV guide</h3>
      <div class="field">
        <label for="g-name">Name</label>
        <input id="g-name" type="text" maxlength="200" bind:value={form.name} required />
      </div>
      {#if suggestion}
        <p>
          Using the guide playlist “{suggestion.source}” names, at {suggestion.host ??
            'an unreadable address'}{#if suggestion.credentials}
            (credentials present){/if}.
          <button class="btn small" type="button" onclick={() => (suggestion = null)}
            >Type an address instead</button
          >
        </p>
      {:else}
        <div class="field">
          <label for="g-address">Guide address (.xml or .xml.gz)</label>
          <input
            id="g-address"
            type="text"
            inputmode="url"
            autocomplete="off"
            spellcheck="false"
            placeholder="https://…"
            bind:value={form.address}
            required
          />
        </div>
        <p>
          <button class="btn small" type="button" onclick={suggest} disabled={suggesting}
            >{suggesting ? 'Reading the playlists…' : 'Suggest from my playlists'}</button
          >
        </p>
        {#if suggestions}
          {#if suggestions.suggestions.length === 0}
            <p class="dim small">The playlists name no guide.</p>
          {:else}
            <ul class="plain">
              {#each suggestions.suggestions as s (s.key)}
                <li>
                  {s.host ?? 'unreadable address'}{#if s.credentials}
                    · credentials present{/if}
                  <span class="dim small">from “{s.source}”</span>
                  {#if s.added}
                    <span class="dim small">· already added</span>
                  {:else}
                    <button class="btn small" type="button" onclick={() => useSuggestion(s)}
                      >Use this</button
                    >
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#each suggestions.errors as e (e.source_id)}
            <p class="dim small">“{e.source}” couldn't be read: {e.error}.</p>
          {/each}
        {/if}
      {/if}
      <div class="field">
        <label for="g-ua">User-Agent (blank: Parlour's own)</label>
        <input id="g-ua" type="text" maxlength="500" bind:value={form.userAgent} />
      </div>
      <div class="field">
        <label for="g-priority">Priority (0–1000, lower first)</label>
        <input id="g-priority" type="number" min="0" max="1000" bind:value={form.priority} />
      </div>
      <div class="field">
        <label for="g-schedule">Refresh schedule (cron, UTC; daily at 09:30 by default)</label>
        <input id="g-schedule" class="mono" type="text" bind:value={form.schedule} required />
      </div>
      <p class="dim small">
        The address is kept by the server and never shown again, only its host. The first refresh
        runs as soon as the guide is added. A guide feeds the guide only; it never adds channels.
      </p>
      <button class="btn primary" type="submit" disabled={busy}
        >{busy ? 'Adding…' : 'Add guide'}</button
      >
    </form>

    <h3>Channels and their guide</h3>
    {#if overview && counts}
      <p>
        {counts.channels} channels: {counts.by_tvg_id} matched by tvg-id, {counts.by_name} by name,
        {counts.manual} by hand,
        <span class:bad={counts.unmatched > 0}>{counts.unmatched} unmatched</span>.
      </p>
      <div class="row">
        <label for="guide-show">Show</label>
        <select id="guide-show" bind:value={show}>
          <option value="all">All channels</option>
          <option value="unmatched">Unmatched only</option>
          <option value="manual">Set by hand</option>
        </select>
        <input type="search" placeholder="Find a channel" bind:value={search} />
        <button class="btn small" type="button" onclick={matchAgain}>Match again</button>
      </div>
      {#if visible.length === 0}
        <p class="dim">No channels to show.</p>
      {:else}
        <div class="table-wrap">
          <table>
            <thead>
              <tr>
                <th>No.</th>
                <th>Channel</th>
                <th>Guide channel</th>
                <th>Matched</th>
                <th>On now</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each visible as c (c.id)}
                <tr class:muted={c.hidden}>
                  <td>{c.number ?? '—'}</td>
                  <td>
                    {c.name}
                    {#if c.tvg_ids.length}<div class="dim small mono">
                        {c.tvg_ids.join(', ')}
                      </div>{/if}
                  </td>
                  <td>
                    {#if c.guide}
                      {c.guide.display_name ?? c.guide.xmltv_id}
                      <div class="dim small">
                        <span class="mono">{c.guide.xmltv_id}</span> · {c.guide.source}
                        {#if !c.guide.available}<span class="bad">
                            · no longer listed (link kept)</span
                          >{/if}
                      </div>
                    {:else if c.guide_match === 'manual'}
                      <span class="dim">No guide (by hand)</span>
                    {:else}
                      <span class="bad">Unmatched</span>
                    {/if}
                  </td>
                  <td>{c.guide_match ? GUIDE_MATCH_LABELS[c.guide_match] : '—'}</td>
                  <td>
                    {#if c.now}
                      {c.now.title}
                      <div class="dim small">{timeOf(c.now.starts_at)}–{timeOf(c.now.ends_at)}</div>
                    {:else}—{/if}
                  </td>
                  <td>
                    <div class="actions">
                      <button class="btn small" type="button" onclick={() => openPicker(c)}
                        >Link…</button
                      >
                      {#if c.guide_match !== 'manual' || c.guide}
                        <button
                          class="btn small"
                          type="button"
                          onclick={() => setLink(c, { link: 'none' })}>No guide</button
                        >
                      {/if}
                      {#if c.guide_match === 'manual'}
                        <button
                          class="btn small"
                          type="button"
                          onclick={() => setLink(c, { link: 'auto' })}>Automatic</button
                        >
                      {/if}
                    </div>
                    {#if linking === c.id}
                      <div class="picker">
                        <div class="row">
                          <input
                            type="search"
                            placeholder="Guide channel id or name"
                            bind:value={pickerQuery}
                            onkeydown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault();
                                void findOptions();
                              }
                            }}
                          />
                          <button class="btn small" type="button" onclick={findOptions}
                            >Search</button
                          >
                          <button
                            class="btn small"
                            type="button"
                            onclick={() => {
                              linking = null;
                              options = null;
                            }}>Close</button
                          >
                        </div>
                        {#if options && options.length === 0}
                          <p class="dim small">No guide channel matches.</p>
                        {:else if options}
                          <ul class="plain">
                            {#each options as o (o.id)}
                              <li>
                                <button
                                  class="btn small"
                                  type="button"
                                  onclick={() =>
                                    setLink(c, { link: 'manual', guide_channel_id: o.id })}
                                  >Use</button
                                >
                                {o.display_names[0] ?? o.xmltv_id}
                                <span class="dim small"
                                  ><span class="mono">{o.xmltv_id}</span> · {o.source} · {o.programmes}
                                  programmes{#if !o.available}
                                    · no longer listed{/if}</span
                                >
                              </li>
                            {/each}
                          </ul>
                        {/if}
                      </div>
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
  .bad {
    color: var(--danger);
  }
  .muted {
    opacity: 0.6;
  }
  h3 {
    margin-top: 1.4rem;
  }
  .plain {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0;
  }
  .plain li {
    margin: 0.3rem 0;
  }
  .picker {
    margin-top: 0.5rem;
  }
</style>
