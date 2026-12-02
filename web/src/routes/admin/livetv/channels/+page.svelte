<script lang="ts">
  // Server → Live TV → Channels (LTV4): every channel of a Live TV
  // library, by number. Rename, regroup, renumber and hide one; act on a
  // selection in bulk (hide, show, group, "next free from N", the
  // provider's numbers, clear, remove); move a channel up or down (the
  // two swap numbers); merge channels from several sources into one, and
  // set its streams' failover order. Logos come from Parlour's cache
  // only: this page never loads a provider's address.
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import type { BulkAction, BulkReport, LiveTvChannel, LiveTvChannelStream } from '$lib/types';

  const libraryId = $derived(page.url.searchParams.get('library'));
  let channels = $state<LiveTvChannel[] | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let picked = $state<Record<string, boolean>>({});
  let bulkGroup = $state('');
  let bulkFrom = $state(1);
  /** The channel being edited, with its draft. */
  let editing = $state<{
    id: string;
    number: string;
    name: string;
    group: string;
    hidden: boolean;
    streams: LiveTvChannelStream[];
  } | null>(null);
  let search = $state('');

  const pickedIds = $derived(
    (channels ?? []).filter((c) => picked[c.id]).map((c) => c.id),
  );
  const visible = $derived(
    (channels ?? []).filter(
      (c) =>
        !search ||
        c.name.toLowerCase().includes(search.toLowerCase()) ||
        (c.group ?? '').toLowerCase().includes(search.toLowerCase()) ||
        c.number === search,
    ),
  );

  async function load() {
    if (!libraryId) return;
    const { data, error: err } = await api<LiveTvChannel[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/channels`,
    );
    if (err) error = err;
    channels = data ?? [];
  }

  $effect(() => {
    void libraryId;
    picked = {};
    editing = null;
    void load();
  });

  function startEdit(c: LiveTvChannel) {
    editing = {
      id: c.id,
      number: c.number ?? '',
      name: c.name,
      group: c.group ?? '',
      hidden: c.hidden,
      streams: [...c.streams],
    };
  }

  async function saveEdit(event: SubmitEvent) {
    event.preventDefault();
    if (!editing || busy) return;
    const original = channels?.find((c) => c.id === editing!.id);
    error = null;
    notice = null;
    busy = true;
    const { error: err } = await api(`/api/v1/admin/livetv/channels/${editing.id}`, {
      method: 'PATCH',
      body: JSON.stringify({
        name: editing.name,
        group: editing.group.trim() || null,
        number: editing.number.trim() || null,
        hidden: editing.hidden,
      }),
    });
    let failed = err;
    const order = editing.streams.map((s) => s.stream_id);
    if (!failed && original && order.join() !== original.streams.map((s) => s.stream_id).join()) {
      const res = await api(`/api/v1/admin/livetv/channels/${editing.id}/streams`, {
        method: 'PUT',
        body: JSON.stringify({ stream_ids: order }),
      });
      failed = res.error;
    }
    busy = false;
    if (failed) {
      error = failed;
      return;
    }
    notice = `Saved “${editing.name}”.`;
    editing = null;
    await load();
  }

  function moveStream(i: number, by: number) {
    if (!editing) return;
    const j = i + by;
    if (j < 0 || j >= editing.streams.length) return;
    const next = [...editing.streams];
    [next[i], next[j]] = [next[j], next[i]];
    editing.streams = next;
  }

  function dropStream(i: number) {
    if (!editing || editing.streams.length < 2) return;
    editing.streams = editing.streams.filter((_, k) => k !== i);
  }

  async function bulk(action: BulkAction) {
    if (!libraryId || !pickedIds.length || busy) return;
    if (action === 'remove' && !confirm(`Remove ${pickedIds.length} channels?`)) return;
    error = null;
    notice = null;
    const body: Record<string, unknown> = { channel_ids: pickedIds, action };
    if (action === 'group') body.group = bulkGroup.trim() || null;
    if (action === 'number_from') body.from = Number(bulkFrom);
    busy = true;
    const { data, error: err } = await api<BulkReport>(
      `/api/v1/admin/livetv/libraries/${libraryId}/channels/bulk`,
      { method: 'POST', body: JSON.stringify(body) },
    );
    busy = false;
    if (!data) {
      error = err ?? 'That bulk action failed.';
      return;
    }
    notice =
      `${data.changed} of ${data.channels} channels changed` +
      (data.unnumbered && action !== 'clear_numbers' ? `; ${data.unnumbered} left unnumbered` : '') +
      '.';
    if (action === 'remove') picked = {};
    await load();
  }

  async function merge() {
    if (pickedIds.length < 2 || busy) return;
    const [into, ...rest] = pickedIds;
    const target = channels?.find((c) => c.id === into);
    if (
      !confirm(
        `Merge ${rest.length} channel(s) into “${target?.name}”? Their streams fail over after its own, and they are removed.`,
      )
    )
      return;
    error = null;
    notice = null;
    busy = true;
    const { error: err } = await api(`/api/v1/admin/livetv/channels/${into}/merge`, {
      method: 'POST',
      body: JSON.stringify({ channel_ids: rest }),
    });
    busy = false;
    if (err) {
      error = err;
      return;
    }
    notice = `Merged into “${target?.name}”.`;
    picked = {};
    await load();
  }

  async function move(c: LiveTvChannel, by: number) {
    if (!libraryId || !channels || busy) return;
    const i = channels.findIndex((x) => x.id === c.id);
    const other = channels[i + by];
    if (!other) return;
    error = null;
    busy = true;
    // The two swap their numbers: the moved one first.
    const ids = by < 0 ? [c.id, other.id] : [other.id, c.id];
    const { data, error: err } = await api<LiveTvChannel[]>(
      `/api/v1/admin/livetv/libraries/${libraryId}/channels/order`,
      { method: 'POST', body: JSON.stringify({ channel_ids: ids }) },
    );
    busy = false;
    if (data) channels = data;
    else error = err ?? 'Could not move the channel.';
  }

  function toggleAll(on: boolean) {
    const next: Record<string, boolean> = {};
    if (on) for (const c of visible) next[c.id] = true;
    picked = next;
  }
</script>

<p><a class="link" href={`/admin/livetv?library=${libraryId ?? ''}`}>← Live TV</a></p>
<h2>Channels</h2>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

{#if !libraryId}
  <p class="dim">Open this page from <a class="link" href="/admin/livetv">Live TV</a>.</p>
{:else if channels === null}
  <p class="dim">Loading…</p>
{:else if channels.length === 0}
  <p class="dim">
    No channels yet. A source that carries every channel makes them at its refresh; for one that
    carries chosen channels, tick them on its page.
  </p>
{:else}
  <div class="row">
    <label for="ch-search">Find</label>
    <input id="ch-search" type="search" bind:value={search} placeholder="Name, group or number" />
  </div>

  <section class="bulk" aria-label="Bulk actions">
    <span class="dim">{pickedIds.length} selected</span>
    <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('hide')}>Hide</button>
    <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('show')}>Show</button>
    <span class="inline">
      <input type="text" bind:value={bulkGroup} placeholder="Group" aria-label="Group for the selection" />
      <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('group')}>Set group</button>
    </span>
    <span class="inline">
      <input class="num" type="number" min="0" max="999999" bind:value={bulkFrom} aria-label="First number" />
      <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('number_from')}>Number from here</button>
    </span>
    <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('provider_numbers')}>Use provider numbers</button>
    <button class="btn small" disabled={!pickedIds.length || busy} onclick={() => bulk('clear_numbers')}>Clear numbers</button>
    <button class="btn small" disabled={pickedIds.length < 2 || busy} onclick={merge}
      title="The first selected channel keeps its name and number">Merge into first selected</button>
    <button class="btn small danger" disabled={!pickedIds.length || busy} onclick={() => bulk('remove')}>Remove</button>
  </section>

  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>
            <input type="checkbox" aria-label="Select all shown"
              checked={visible.length > 0 && visible.every((c) => picked[c.id])}
              onchange={(e) => toggleAll((e.currentTarget as HTMLInputElement).checked)} />
          </th>
          <th>No.</th>
          <th>Channel</th>
          <th>Streams (failover order)</th>
          <th>Actions</th>
        </tr>
      </thead>
      <tbody>
        {#each visible as c, i (c.id)}
          <tr class:hidden-row={c.hidden}>
            <td><input type="checkbox" bind:checked={picked[c.id]} aria-label={`Select ${c.name}`} /></td>
            <td class="mono">{c.number ?? '—'}</td>
            <td>
              <div class="chan">
                {#if c.logo_url}
                  <img class="logo" src={c.logo_url} alt="" width="32" height="32" loading="lazy" />
                {:else}
                  <span class="logo none" aria-hidden="true"></span>
                {/if}
                <div>
                  <strong>{c.name}</strong>
                  <div class="dim small">
                    {c.group ?? 'No group'}{#if c.hidden} · hidden{/if}{#if !c.available}
                      · <span class="bad">unavailable</span>{:else if c.streams.every((s) => !s.available || s.drm)}
                      · <span class="bad">copy-protected (DRM), can't be played</span>{/if}
                  </div>
                </div>
              </div>
            </td>
            <td>
              <ol class="failover">
                {#each c.streams as s (s.stream_id)}
                  <li class:gone={!s.available}>
                    {s.name} <span class="dim small"
                      >({s.source}{s.available ? '' : ', unavailable'}{s.drm ? ', DRM' : ''})</span
                    >
                  </li>
                {/each}
              </ol>
            </td>
            <td>
              <div class="actions">
                <button class="btn small" onclick={() => startEdit(c)}>Edit</button>
                <button class="btn small" disabled={busy || i === 0 || !!search} onclick={() => move(c, -1)}
                  aria-label={`Move ${c.name} up`}>↑</button>
                <button class="btn small" disabled={busy || i === visible.length - 1 || !!search}
                  onclick={() => move(c, 1)} aria-label={`Move ${c.name} down`}>↓</button>
              </div>
            </td>
          </tr>
          {#if editing?.id === c.id}
            <tr class="edit-row">
              <td colspan="5">
                <form class="form" onsubmit={saveEdit} aria-label={`Edit ${c.name}`}>
                  <div class="row">
                    <label for="e-num">Number</label>
                    <input id="e-num" class="num" type="text" bind:value={editing.number}
                      placeholder={c.provider_number ? `provider: ${c.provider_number}` : 'none'} />
                    <label for="e-name">Name</label>
                    <input id="e-name" type="text" maxlength="200" bind:value={editing.name} required />
                    <label for="e-group">Group</label>
                    <input id="e-group" type="text" maxlength="200" bind:value={editing.group} />
                    <label class="inline"><input type="checkbox" bind:checked={editing.hidden} /> Hidden</label>
                  </div>
                  <p class="dim small">
                    Streams, in the order they are tried. A stream of a source that carries every
                    channel can't be dropped from its last channel.
                  </p>
                  <ol class="failover">
                    {#each editing.streams as s, k (s.stream_id)}
                      <li>
                        {s.name} <span class="dim small">({s.source})</span>
                        <button class="btn small" type="button" onclick={() => moveStream(k, -1)} aria-label="Try earlier">↑</button>
                        <button class="btn small" type="button" onclick={() => moveStream(k, 1)} aria-label="Try later">↓</button>
                        <button class="btn small" type="button" disabled={editing.streams.length < 2}
                          onclick={() => dropStream(k)}>Drop</button>
                      </li>
                    {/each}
                  </ol>
                  <div class="actions">
                    <button class="btn primary" type="submit" disabled={busy}>Save</button>
                    <button class="btn" type="button" onclick={() => (editing = null)}>Cancel</button>
                  </div>
                </form>
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  </div>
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
  .bulk {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
    margin: 0.8rem 0;
  }
  .inline {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
  }
  .num {
    width: 6rem;
  }
  .chan {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }
  .logo {
    width: 32px;
    height: 32px;
    object-fit: contain;
    border-radius: 0.3rem;
    background: var(--bg-raise);
    flex: none;
  }
  .failover {
    margin: 0;
    padding-left: 1.2rem;
  }
  .failover li.gone {
    color: var(--text-dim);
  }
  .hidden-row {
    opacity: 0.6;
  }
  .edit-row .form {
    max-width: none;
  }
</style>
