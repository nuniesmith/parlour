<script lang="ts">
  // Server → Streaming. Transcoding (T1, D67): what can encode here, as
  // the server's test at start found, with a button to test again. The
  // streaming cache (T21, D58): when a browser can't play a file as it
  // is, the server makes a copy it can play, and keeps it for next time,
  // within the size set here. There is no quality setting on this page
  // or anywhere else (D46): quality is always automatic.
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import {
    formatBytes,
    formatDateTime,
    type CacheView,
    type TranscodingView,
  } from '$lib/types';
  import {
    backendName,
    hardwareFamilies,
    reasonText,
    resultLine,
    seconds,
    speed,
    statusLabel,
  } from '$lib/transcoding';

  let view = $state<CacheView | null>(null);
  let maxGb = $state<number | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let transcoding = $state<TranscodingView | null>(null);
  let testing = $state(false);
  type Uplink = {
    total_kbps: number | null;
    tailnet_home: boolean;
    highest_measured_kbps: number | null;
    min_kbps: number;
    max_kbps: number;
  };
  let uplink = $state<Uplink>();
  let total = $state<number | undefined>();
  let home = $state(false);
  let saved = $state('');
  let uploadError = $state('');

  async function loadUpload(event?: SubmitEvent) {
    event?.preventDefault();
    saved = uploadError = '';
    if (event) busy = true;
    const { data, error: err } = await api<Uplink>('/api/v1/admin/uplink', event ? {
      method: 'PUT',
      body: JSON.stringify({ total_kbps: total ?? null, tailnet_home: home }),
    } : {});
    if (event) busy = false;
    if (!data) {
      uploadError = err ?? 'Could not reach the upload settings.';
      return;
    }
    uplink = data;
    total = data.total_kbps ?? undefined;
    home = data.tailnet_home;
    if (event) saved = total ? `Remote streams now share ${total.toLocaleString()} kb/s.` : 'Upload limit turned off.';
  }

  const KINDS: Record<string, string> = {
    remux: 'Video, repackaged',
    audio: 'Audio copies (AAC)',
    subtitle: 'Subtitles (WebVTT)',
    segments: 'Video, converted',
    trickplay: 'Scrub thumbnails',
  };

  const REASONS: Record<string, string> = {
    start: 'after the server started',
    timer: 'on the 10-minute check',
    job: 'after a copy was made',
    settings: 'after the size was saved',
    admin: 'when asked here',
    remux: 'to make room for a video',
  };

  function copies(n: number): string {
    return n === 1 ? '1 copy' : `${n} copies`;
  }

  function take(data: CacheView) {
    view = data;
    maxGb = data.max_gb;
  }

  onMount(() => {
    void loadUpload();
    let left = false;
    void (async () => {
      const { data, error: err } = await api<CacheView>('/api/v1/admin/cache');
      if (data) take(data);
      else error = err ?? 'Could not load the cache.';
    })();
    // The test at start may still be running: look again every 2 s
    // until it is done, for a minute at most.
    void (async () => {
      for (let tries = 0; tries < 30 && !left; tries++) {
        const { data, error: err } = await api<TranscodingView>('/api/v1/admin/transcoding');
        if (left) return;
        if (!data) {
          error = err ?? 'Could not load the transcoding test.';
          return;
        }
        transcoding = data;
        if (!data.probing) return;
        await new Promise((done) => setTimeout(done, 2000));
      }
    })();
    return () => {
      left = true;
    };
  });

  async function testAgain() {
    error = notice = null;
    testing = true;
    const { data, error: err } = await api<TranscodingView>('/api/v1/admin/transcoding/probe', {
      method: 'POST',
    });
    testing = false;
    if (data) {
      transcoding = data;
      if (data.last) notice = `Tested again: ${resultLine(data.last.backends)}`;
    } else error = err ?? 'Could not run the test.';
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    error = notice = null;
    busy = true;
    const { data, error: err } = await api<CacheView>('/api/v1/admin/cache', {
      method: 'PUT',
      body: JSON.stringify({ max_gb: Number(maxGb) }),
    });
    busy = false;
    if (data) {
      take(data);
      notice = `Saved. The cache keeps up to ${data.max_gb} GB.`;
    } else error = err ?? 'Could not save the cache size.';
  }

  async function cleanUp() {
    error = notice = null;
    busy = true;
    const { data, error: err } = await api<CacheView>('/api/v1/admin/cache/sweep', {
      method: 'POST',
    });
    busy = false;
    if (data) {
      take(data);
      const s = data.last_sweep;
      notice =
        s && s.evicted_entries > 0
          ? `Deleted ${copies(s.evicted_entries)} (${formatBytes(s.evicted_bytes)}).`
          : 'Nothing needed deleting.';
    } else error = err ?? 'Could not clean up the cache.';
  }
</script>

<h2>Streaming</h2>
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

<section aria-labelledby="transcoding-h">
  <h3 id="transcoding-h">Transcoding</h3>
  <p class="dim note">
    Each time the server starts, it encodes one second of 1080p video with each encoder it knows, and
    throws the result away. Parlour converts video to H.264 for players that need it, with the first
    encoder that passes: NVIDIA NVENC, Intel Quick Sync, VA-API, then the CPU. An NVIDIA card makes
    HEVC instead for a device whose chip plays it, which is sharper on a slow connection. Encoders
    without a session limit are then timed on five seconds, and a new video is converted only at the
    sizes that speed leaves room for.
  </p>

  {#if transcoding}
    {@const last = transcoding.last}
    {#if last}
      {@const families = hardwareFamilies(last.ffmpeg.hw_encoders)}
      <p>
        FFmpeg {#if last.ffmpeg.version}<strong>{last.ffmpeg.version}</strong>{:else}(version
          unknown){/if}, run as <code>{last.ffmpeg.command}</code>.
      </p>
      {#if last.ffmpeg.error}
        <p class="warn danger" role="alert">{last.ffmpeg.error}</p>
      {/if}
      <div class="table-wrap">
        <table class="backends">
          <thead>
            <tr><th>Encoder</th><th>Result</th><th>Tested with</th><th>Time</th></tr>
          </thead>
          <tbody>
            {#each last.backends as b (b.kind)}
              <tr>
                <td>{backendName(b.kind)}</td>
                <td class={b.status}>{statusLabel(b.status)}{b.hevc ? ', also in HEVC' : ''}</td>
                <td>{b.encoders.join(', ')}{#if b.device}<br /><span class="dim">{b.device}</span>{/if}</td>
                <td>
                  {b.elapsed_ms === null ? '—' : seconds(b.elapsed_ms)}
                  {#if b.pixels_per_sec}<br /><span class="dim">{speed(b.pixels_per_sec)}</span>{/if}
                </td>
              </tr>
              <!-- FFmpeg's own error, already shown above, isn't repeated. -->
              {#if b.error && b.error !== last.ffmpeg.error}
                <tr><td colspan="4" class="why">{b.error}</td></tr>
              {/if}
            {/each}
          </tbody>
        </table>
      </div>
      {#if families.length > 0}
        <p class="dim note">
          This FFmpeg also lists hardware encoders: {families
            .map((f) => `${f.family} (${f.codecs.join(', ')})`)
            .join('; ')}. Parlour tests NVIDIA NVENC, Intel Quick Sync and VA-API; the others aren't used.
        </p>
      {:else if !last.ffmpeg.error}
        <p class="dim note">This FFmpeg lists no hardware encoders.</p>
      {/if}
      <p class="dim note">Tested {formatDateTime(last.at)}, {reasonText(last.reason)}.</p>
    {:else if transcoding.probing}
      <p class="dim">Testing…</p>
    {:else}
      <p class="dim note">No test has finished since the server started.</p>
    {/if}
    <div class="actions">
      <button
        type="button"
        class="btn small"
        disabled={testing || transcoding.probing}
        onclick={testAgain}>{testing ? 'Testing…' : last ? 'Test again' : 'Test now'}</button
      >
    </div>
  {:else if !error}
    <p class="dim">Loading…</p>
  {/if}
</section>

<section aria-labelledby="upload-h">
  <h3 id="upload-h">Remote upload</h3>
  <p class="dim note">Remote videos share this much of your home connection equally. Leave it blank for no limit.</p>
  {#if uplink}
    <form class="form" onsubmit={loadUpload}>
      <div class="field">
        <label for="upload-total">Total upload (kb/s)</label>
        <input id="upload-total" type="number" placeholder="Unlimited" min={uplink.min_kbps}
          max={uplink.max_kbps} step="1" bind:value={total} disabled={busy} />
      </div>
      <p class="dim note">
        {#if uplink.highest_measured_kbps}
          Highest speed a player reported outside the LAN: {uplink.highest_measured_kbps.toLocaleString()} kb/s.
        {:else}
          No player has reported a speed outside the LAN yet.
        {/if}
      </p>
      <label><input type="checkbox" bind:checked={home} disabled={busy} /> Count Tailscale as home</label>
      <p class="dim note">This exempts every Tailscale device, including those away from home.</p>
      <div class="actions"><button class="btn small primary" disabled={busy}>Save upload settings</button></div>
      {#if saved}<p class="notice" role="status">{saved}</p>{/if}
    </form>
  {/if}
  {#if uploadError}<p class="error" role="alert">{uploadError}</p>{/if}
</section>

<section aria-labelledby="cache-h">
  <h3 id="cache-h">Cache</h3>
  <p class="dim note">
    When a browser can't play a file as it is, the server makes a copy it can play: the video
    repackaged or converted, the audio as AAC, subtitles as WebVTT. Copies are kept and played again. Once they
    pass the size below, or the cache's disk has less than {view?.floor_percent ?? 10}% free, the
    least recently played go first. Copies of titles someone is partway through are kept, unless the
    disk is low on space with nothing else left to delete. A copy being made or played is never
    deleted.
  </p>

  {#if view}
    {#if view.last_sweep}
      {@const s = view.last_sweep}
      <p>
        Using <strong>{formatBytes(s.bytes)}</strong> of {view.max_gb} GB, in {copies(s.entries)}{s.pinned_entries >
        0
          ? `, of which ${copies(s.pinned_entries)} (${formatBytes(s.pinned_bytes)}) belong to titles someone is partway through`
          : ''}.
      </p>
      {#if s.entries > 0}
        <div class="table-wrap">
          <table>
            <thead><tr><th>Kind</th><th>Copies</th><th>Size</th></tr></thead>
            <tbody>
              {#each s.kinds as k (k.kind)}
                <tr>
                  <td>{KINDS[k.kind] ?? k.kind}</td>
                  <td>{k.entries}</td>
                  <td>{formatBytes(k.bytes)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      {#if !s.size_met}
        <p class="warn">
          Over the size: what is left is in use or belongs to titles someone is partway through, so
          it is kept for now.
        </p>
      {/if}
      {#if !s.floor_met}
        <p class="warn danger" role="alert">
          The cache's disk has less than {view.floor_percent}% free, and the cache has nothing more it
          may delete. Something else is filling that disk.
        </p>
      {/if}
      <p class="dim note">
        Last checked {formatDateTime(s.at)}, {REASONS[s.reason] ?? s.reason}{s.evicted_entries > 0
          ? `: deleted ${copies(s.evicted_entries)} (${formatBytes(s.evicted_bytes)})`
          : ''}.
      </p>
    {:else}
      <p class="dim note">
        Not checked since the server started. The first check runs half a minute after a start, or
        use Clean up now.
      </p>
    {/if}
    {#if view.disk}
      <p class="dim note">
        The cache's disk has {formatBytes(view.disk.free_bytes)} free of {formatBytes(
          view.disk.total_bytes,
        )}. Copies start to go below {formatBytes(view.disk.floor_bytes)} free ({view.floor_percent}%).
      </p>
    {:else}
      <p class="dim note">The cache's disk can't be measured here, so only the size applies.</p>
    {/if}

    <form class="form" onsubmit={save}>
      <div class="field">
        <label for="cache-size">Cache size (GB)</label>
        <input
          id="cache-size"
          type="number"
          min="1"
          max={view.max_allowed_gb}
          step="1"
          required
          bind:value={maxGb}
        />
      </div>
      <p class="dim note">
        {#if view.source === 'saved'}
          Set here{view.updated_by ? ` by ${view.updated_by}` : ''}{view.updated_at
            ? `, ${formatDateTime(view.updated_at)}`
            : ''}.
        {:else}
          Nothing saved yet, so the default applies: {view.default_gb} GB.
        {/if}
        A smaller size takes effect at once.
      </p>
      <div class="actions">
        <button class="btn small primary" disabled={busy}>Save</button>
        <button type="button" class="btn small" disabled={busy} onclick={cleanUp}>Clean up now</button>
      </div>
    </form>
  {:else if !error}
    <p class="dim">Loading…</p>
  {/if}
</section>

<style>
  .note {
    max-width: 44rem;
    font-size: 0.9rem;
  }
  section {
    margin: 1.2rem 0 2rem;
    display: grid;
    gap: 0.5rem;
    max-width: 62rem;
  }
  section > p {
    margin: 0;
  }
  h3 {
    margin: 0 0 0.2rem;
    font-size: 1.1rem;
  }
  .warn {
    color: var(--accent);
    font-size: 0.9rem;
    max-width: 44rem;
  }
  .warn.danger {
    color: var(--danger);
  }
  table {
    max-width: 30rem;
  }
  table.backends {
    max-width: 44rem;
  }
  .works {
    color: var(--ok);
  }
  .failed {
    color: var(--danger);
  }
  .missing {
    color: var(--accent);
  }
  .why {
    color: var(--text-dim);
    font-size: 0.85rem;
  }
</style>
