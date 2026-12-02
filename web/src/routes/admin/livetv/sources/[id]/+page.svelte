<script lang="ts">
  // Server → Live TV → a source (LTV4). Its settings (the address is
  // write-only: blank keeps it), "refresh now", a playlist upload, and,
  // in "chosen" mode, ticking: by stream, a whole group, or ordered
  // include/exclude filters (a regular expression on the group, name or
  // URL; the first that matches a stream decides it). Filters are a way
  // to tick, not a stored rule: new entries still arrive unticked.
  // Stream URLs never reach this page.
  //
  // LTV8: a tuner (HDHomeRun) source shows its DeviceID and tuner count
  // (its limit, read from the tuner, so not editable) and takes no file.
  // Its copy-protected (DRM) channels are listed, marked, and can't be
  // ticked; its favourites are marked and can be ticked together.
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import {
    formatDateTime,
    sourceState,
    type FilterAction,
    type FilterField,
    type Job,
    type LiveTvFilter,
    type LiveTvSourceDetail,
    type LiveTvStream,
    type SelectionMode,
    type SelectionReport,
  } from '$lib/types';

  const id = $derived(page.params.id);
  let detail = $state<LiveTvSourceDetail | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let edit = $state({
    name: '',
    address: '',
    mode: 'chosen' as SelectionMode,
    userAgent: '',
    maxStreams: 0,
    schedule: '',
  });
  let search = $state('');
  let picked = $state<Record<string, boolean>>({});
  let numbering = $state<'provider' | 'next_free' | 'none'>('provider');
  let numberFrom = $state(1);
  let filters = $state<LiveTvFilter[]>([]);
  let preview = $state<Set<string> | null>(null);
  let uploadInput = $state<HTMLInputElement | null>(null);

  const source = $derived(detail?.source ?? null);
  const chosen = $derived(source?.selection_mode === 'chosen');
  const tuner = $derived(source?.kind === 'hdhomerun');
  const favourites = $derived(
    (detail?.streams ?? [])
      .filter((s) => s.favorite && s.available && !s.drm && !s.channel_ids.length)
      .map((s) => s.id),
  );
  const visible = $derived(
    (detail?.streams ?? []).filter(
      (s) => !search || s.name.toLowerCase().includes(search.toLowerCase()),
    ),
  );
  const grouped = $derived.by(() => {
    const out = new Map<string, LiveTvStream[]>();
    for (const s of visible) {
      const key = s.group ?? '';
      if (!out.has(key)) out.set(key, []);
      out.get(key)!.push(s);
    }
    return [...out.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  });
  const pickedIds = $derived(Object.keys(picked).filter((k) => picked[k]));

  async function load() {
    const { data, error: err } = await api<LiveTvSourceDetail>(`/api/v1/admin/livetv/sources/${id}`);
    if (err) error = err;
    detail = data;
    if (data) {
      edit = {
        name: data.source.name,
        address: '',
        mode: data.source.selection_mode,
        userAgent: data.source.user_agent ?? '',
        maxStreams: data.source.max_streams,
        schedule: data.source.refresh_schedule,
      };
    }
  }

  $effect(() => {
    void id;
    picked = {};
    preview = null;
    void load();
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!source || busy) return;
    error = null;
    notice = null;
    const body: Record<string, unknown> = {
      name: edit.name,
      selection_mode: edit.mode,
      user_agent: edit.userAgent || null,
      refresh_schedule: edit.schedule,
    };
    // A tuner's limit is its tuner count, read from the tuner.
    if (!tuner) body.max_streams = Number(edit.maxStreams);
    if (edit.address.trim()) body.address = edit.address;
    busy = true;
    const { data, error: err } = await api<{ channels_added: number }>(
      `/api/v1/admin/livetv/sources/${id}`,
      { method: 'PUT', body: JSON.stringify(body) },
    );
    busy = false;
    if (data) {
      notice =
        data.channels_added > 0
          ? `Saved. ${data.channels_added} channels were added for streams not carried yet.`
          : 'Saved.';
      await load();
    } else error = err ?? 'Could not save the source.';
  }

  async function refresh() {
    error = null;
    notice = null;
    const { status, error: err } = await api<Job>(`/api/v1/admin/livetv/sources/${id}/refresh`, {
      method: 'POST',
    });
    if (status === 202) notice = 'A refresh is queued.';
    else error = err ?? 'Could not queue the refresh.';
  }

  async function upload(event: SubmitEvent) {
    event.preventDefault();
    const file = uploadInput?.files?.[0];
    if (!file || busy) return;
    error = null;
    notice = null;
    busy = true;
    const res = await fetch(`/api/v1/admin/livetv/sources/${id}/playlist`, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/octet-stream' },
      body: file,
    });
    busy = false;
    const body = await res.json().catch(() => null);
    if (res.ok) {
      notice = `Applied the file: ${body?.entries ?? 0} streams, ${body?.new ?? 0} new.`;
      await load();
    } else error = body?.error?.message ?? `HTTP ${res.status}`;
  }

  function numberingBody() {
    if (numbering === 'next_free') return { mode: 'next_free', from: Number(numberFrom) };
    return { mode: numbering };
  }

  async function select(
    action: 'tick' | 'untick' | 'preview',
    what: { stream_ids?: string[]; groups?: (string | null)[]; filters?: LiveTvFilter[] },
  ) {
    if (busy) return;
    error = null;
    notice = null;
    busy = true;
    const { data, error: err } = await api<SelectionReport>(
      `/api/v1/admin/livetv/sources/${id}/selection`,
      {
        method: 'POST',
        body: JSON.stringify({ action, ...what, numbering: numberingBody() }),
      },
    );
    busy = false;
    if (!data) {
      error = err ?? 'That selection failed.';
      return;
    }
    if (action === 'preview') {
      preview = new Set(data.matched);
      notice = `The filters match ${data.matched.length} streams (marked below).`;
      return;
    }
    notice =
      action === 'tick'
        ? `Ticked ${data.ticked}: ${data.channels_added} channels added` +
          (data.unchanged ? `, ${data.unchanged} already carried` : '') +
          (data.unavailable ? `, ${data.unavailable} unavailable left alone` : '') +
          (data.drm ? `, ${data.drm} copy-protected left alone` : '') +
          '.'
        : `Unticked ${data.unticked}: ${data.channels_removed} channels removed.`;
    picked = {};
    await load();
  }

  function addFilter() {
    filters = [...filters, { action: 'include', field: 'group', pattern: '' }];
  }

  function moveFilter(i: number, by: number) {
    const j = i + by;
    if (j < 0 || j >= filters.length) return;
    const next = [...filters];
    [next[i], next[j]] = [next[j], next[i]];
    filters = next;
  }

  function removeFilter(i: number) {
    filters = filters.filter((_, k) => k !== i);
  }

  function carried(s: LiveTvStream): string {
    if (s.channel_ids.length > 1) return `on ${s.channel_ids.length} channels`;
    return s.channel_ids.length ? 'carried' : 'not carried';
  }

  const FIELDS: FilterField[] = ['group', 'name', 'url'];
  const ACTIONS: FilterAction[] = ['include', 'exclude'];
</script>

<p><a class="link" href={`/admin/livetv?library=${source?.library_id ?? ''}`}>← Live TV</a></p>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

{#if !detail || !source}
  <p class="dim">Loading…</p>
{:else}
  {@const st = sourceState(source)}
  <h2>{source.name}</h2>
  <p class="dim">
    {#if tuner}HDHomeRun tuner{#if source.device_id}&nbsp;{source.device_id}{/if} · {source.max_streams}
      tuner{source.max_streams === 1 ? '' : 's'} ·
    {/if}{source.host ?? 'unreadable address'}{#if source.credentials} · credentials present{/if}
    · {source.available_streams} of {source.streams} streams available · {source.carried_streams}
    carried on {source.channels} channels{#if source.drm_streams > 0}
      · {source.drm_streams} copy-protected{/if}
  </p>
  <p class:bad={st.bad}>
    {st.text}{#if source.last_checked_at}, last refreshed {formatDateTime(source.last_checked_at)}{/if}.
    {#if source.next_refresh_at}Next refresh {formatDateTime(source.next_refresh_at)}.{/if}
    {#if source.last_error}<span class="dim"> {source.last_error}</span>{/if}
  </p>
  <div class="actions">
    <button class="btn" type="button" onclick={refresh}>Refresh now</button>
  </div>

  {#if tuner}
    <p class="dim small">
      A tuner's lineup is read from the tuner, so there is no file to apply. Its guide comes from any
      XMLTV guide you add on <a class="link" href={`/admin/livetv/guide?library=${source.library_id}`}
        >Guide (XMLTV)</a
      >.
    </p>
  {:else}
    <form class="row" onsubmit={upload} aria-label="Upload a playlist file">
      <label for="playlist-file">Or apply a playlist file</label>
      <input id="playlist-file" type="file" accept=".m3u,.m3u8,.gz,audio/x-mpegurl" bind:this={uploadInput} required />
      <button class="btn" type="submit" disabled={busy}>Apply file</button>
    </form>
  {/if}

  <form class="form" onsubmit={save}>
    <h3>Settings</h3>
    <div class="field">
      <label for="e-name">Name</label>
      <input id="e-name" type="text" maxlength="200" bind:value={edit.name} required />
    </div>
    <div class="field">
      <label for="e-address"
        >{tuner ? 'New tuner address' : 'New playlist address'} (blank keeps the current one)</label
      >
      <input
        id="e-address"
        type="text"
        inputmode="url"
        autocomplete="off"
        spellcheck="false"
        bind:value={edit.address}
      />
    </div>
    <fieldset class="field">
      <legend>Which channels it carries</legend>
      <label class="choice">
        <input type="radio" name="e-mode" value="all" bind:group={edit.mode} />
        Every channel it lists — switching to this carries every stream not carried yet
      </label>
      <label class="choice">
        <input type="radio" name="e-mode" value="chosen" bind:group={edit.mode} />
        Only the channels I tick — switching to this keeps today's channels
      </label>
    </fieldset>
    <div class="field">
      <label for="e-ua">User-Agent (blank: Parlour's own)</label>
      <input id="e-ua" type="text" maxlength="500" bind:value={edit.userAgent} />
    </div>
    {#if tuner}
      <p class="dim small" data-testid="tuner-limit">
        Most streams at once: {source.max_streams}, the tuner's own count, read on every refresh.
      </p>
    {:else}
      <div class="field">
        <label for="e-max">Most streams at once (0 = no limit)</label>
        <input id="e-max" type="number" min="0" bind:value={edit.maxStreams} />
      </div>
    {/if}
    <div class="field">
      <label for="e-schedule">Refresh schedule (cron, UTC)</label>
      <input id="e-schedule" class="mono" type="text" bind:value={edit.schedule} required />
    </div>
    <button class="btn primary" type="submit" disabled={busy}>Save</button>
  </form>

  <h3>Streams</h3>
  {#if !chosen}
    <p class="dim">
      This source carries every channel it lists, so there is nothing to tick. Hide a channel on the
      Channels page, or switch the source to “Only the channels I tick”.
    </p>
  {/if}

  {#if chosen}
    <section class="filters" aria-label="Filters">
      <h4>Filters</h4>
      <p class="dim small">
        In order: the first filter whose pattern matches a stream decides it. With any include
        filter, streams no filter matches are left out; with only excludes, they are taken. Patterns
        are regular expressions and ignore case.
      </p>
      {#each filters as f, i (i)}
        <div class="row filter-row">
          <select bind:value={f.action} aria-label="Include or exclude">
            {#each ACTIONS as a (a)}<option value={a}>{a}</option>{/each}
          </select>
          <select bind:value={f.field} aria-label="Matched on">
            {#each FIELDS as fl (fl)}<option value={fl}>{fl === 'url' ? 'URL' : fl}</option>{/each}
          </select>
          <input class="mono pattern" type="text" bind:value={f.pattern} placeholder="pattern" aria-label="Pattern" />
          <button class="btn small" type="button" onclick={() => moveFilter(i, -1)} aria-label="Move up">↑</button>
          <button class="btn small" type="button" onclick={() => moveFilter(i, 1)} aria-label="Move down">↓</button>
          <button class="btn small" type="button" onclick={() => removeFilter(i)}>Remove</button>
        </div>
      {/each}
      <div class="actions">
        <button class="btn small" type="button" onclick={addFilter}>Add filter</button>
        {#if filters.length}
          <button class="btn small" type="button" disabled={busy} onclick={() => select('preview', { filters })}>Preview</button>
          <button class="btn small primary" type="button" disabled={busy} onclick={() => select('tick', { filters })}>Tick matches</button>
          <button class="btn small" type="button" disabled={busy} onclick={() => select('untick', { filters })}>Untick matches</button>
        {/if}
        {#if preview}
          <button class="btn small" type="button" onclick={() => (preview = null)}>Clear preview</button>
        {/if}
      </div>
    </section>

    <div class="row">
      <label for="numbering">Number new channels by</label>
      <select id="numbering" bind:value={numbering}>
        <option value="provider">the provider's number (when free)</option>
        <option value="next_free">the next free number from…</option>
        <option value="none">nothing (unnumbered)</option>
      </select>
      {#if numbering === 'next_free'}
        <input type="number" min="0" max="999999" bind:value={numberFrom} aria-label="First number" />
      {/if}
    </div>
    <div class="actions">
      <button class="btn primary" type="button" disabled={busy || !pickedIds.length}
        onclick={() => select('tick', { stream_ids: pickedIds })}>Tick selected ({pickedIds.length})</button>
      <button class="btn" type="button" disabled={busy || !pickedIds.length}
        onclick={() => select('untick', { stream_ids: pickedIds })}>Untick selected</button>
      {#if tuner && favourites.length}
        <button class="btn" type="button" disabled={busy}
          onclick={() => select('tick', { stream_ids: favourites })}
          >Tick the tuner's favourites ({favourites.length})</button
        >
      {/if}
    </div>
  {/if}

  <div class="row">
    <label for="stream-search">Find</label>
    <input id="stream-search" type="search" bind:value={search} placeholder="Stream name" />
  </div>

  {#each grouped as [group, list] (group)}
    {@const g = detail.groups.find((x) => (x.group ?? '') === group)}
    <section class="group" aria-label={group || 'No group'}>
      <div class="group-head">
        <h4>{group || 'No group'}</h4>
        <span class="dim small">{g?.carried ?? 0} of {g?.streams ?? list.length} carried</span>
        {#if chosen}
          <button class="btn small" type="button" disabled={busy}
            onclick={() => select('tick', { groups: [group || null] })}>Tick all in group</button>
          <button class="btn small" type="button" disabled={busy}
            onclick={() => select('untick', { groups: [group || null] })}>Untick all</button>
        {/if}
      </div>
      <ul class="streams">
        {#each list as s (s.id)}
          <li class:gone={!s.available} class:match={preview?.has(s.id)}>
            {#if chosen}
              <input
                type="checkbox"
                bind:checked={picked[s.id]}
                disabled={s.drm && !s.channel_ids.length}
                aria-label={`Select ${s.name}`}
              />
            {/if}
            <span class="name">{s.name}</span>
            {#if s.tvg_chno}<span class="dim small">#{s.tvg_chno}</span>{/if}
            {#if s.favorite}<span class="badge" title="Marked a favourite on the tuner">★ favourite</span>{/if}
            {#if s.drm}<span class="badge drm" title="The tuner marks this channel copy-protected"
                >DRM · can't be played</span
              >{/if}
            <span class="dim small">{carried(s)}{s.available ? '' : ' · unavailable'}</span>
            {#if preview?.has(s.id)}<span class="badge">matches</span>{/if}
          </li>
        {/each}
      </ul>
    </section>
  {/each}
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
  .choice {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    font-weight: normal;
  }
  .filters {
    margin: 1rem 0;
  }
  .pattern {
    flex: 1 1 14rem;
    min-width: 0;
  }
  .group {
    margin: 1rem 0;
  }
  .group-head {
    display: flex;
    gap: 0.6rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .group-head h4 {
    margin: 0;
  }
  .streams {
    list-style: none;
    margin: 0.4rem 0 0;
    padding: 0;
  }
  .streams li {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    padding: 0.3rem 0;
    border-bottom: 1px solid var(--line);
  }
  .streams li.gone .name {
    color: var(--text-dim);
    text-decoration: line-through;
  }
  .streams li.match {
    background: var(--bg-raise);
  }
  .badge {
    font-size: 0.7rem;
    padding: 0.05rem 0.35rem;
    border: 1px solid var(--line);
    border-radius: 0.3rem;
    color: var(--text-dim);
  }
  .badge.drm {
    color: var(--danger);
    border-color: var(--danger);
  }
  h3 {
    margin-top: 1.4rem;
  }
</style>
