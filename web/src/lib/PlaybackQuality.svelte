<script lang="ts">
  // Server → Sessions, below Now Playing (T24, D65): what each finished
  // video playback measured, newest first, from
  // GET /api/v1/admin/playback/quality. The player sends the numbers
  // with its stopped report; they stay on the server for 90 days.
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import {
    deliveryLabel,
    droppedLabel,
    rateLabel,
    secondsLabel,
    stallsLabel,
  } from '$lib/qoe';
  import {
    formatDateTime,
    formatListened,
    type PlaybackQuality,
    type PlaybackQualityPage,
  } from '$lib/types';

  let sessions = $state<PlaybackQuality[] | null>(null);
  let nextBefore = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loadingMore = $state(false);

  const NETWORK: Record<string, string> = {
    lan: 'Home network',
    tailnet: 'Tailnet',
    public: 'Internet',
  };

  async function load() {
    const { data, error: err } = await api<PlaybackQualityPage>(
      '/api/v1/admin/playback/quality?limit=25',
    );
    if (data) {
      sessions = data.sessions;
      nextBefore = data.next_before;
      error = null;
    } else {
      error = err ?? 'Could not load playback quality.';
    }
  }

  async function more() {
    if (!nextBefore) return;
    loadingMore = true;
    const { data, error: err } = await api<PlaybackQualityPage>(
      `/api/v1/admin/playback/quality?limit=25&before=${encodeURIComponent(nextBefore)}`,
    );
    loadingMore = false;
    if (data) {
      sessions = [...(sessions ?? []), ...data.sessions];
      nextBefore = data.next_before;
    } else {
      error = err ?? 'Could not load older playbacks.';
    }
  }

  onMount(() => {
    void load();
  });

  /** How it ended: the error that stopped it, the recoveries it needed,
   *  or fine. */
  function outcome(s: PlaybackQuality): string {
    const recovered = s.recoveries > 0 ? `Recovered ${s.recoveries}×` : '';
    if (s.error) return recovered ? `Stopped (${s.error}) after: ${recovered}` : `Stopped: ${s.error}`;
    return recovered || 'Fine';
  }
</script>

<h2 class="head">Playback quality</h2>
<p class="dim intro">
  What each finished video playback measured: how long it took to start, how often it stalled,
  how many rung changes and dropped frames, its bitrate, and the bandwidth the player measured.
  Kept for 90 days.
</p>
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if sessions === null}
  {#if !error}<p class="dim">Loading…</p>{/if}
{:else if sessions.length === 0}
  <p class="dim quiet">No video playback has finished since this was added.</p>
{:else}
  <div class="wrap">
    <table>
      <thead>
        <tr>
          <th scope="col">Ended</th>
          <th scope="col">Who</th>
          <th scope="col">Title</th>
          <th scope="col">Client</th>
          <th scope="col">Stream</th>
          <th scope="col">Watched</th>
          <th scope="col">Startup</th>
          <th scope="col">Stalls</th>
          <th scope="col">Switches</th>
          <th scope="col">Dropped</th>
          <th scope="col">Bitrate</th>
          <th scope="col">Bandwidth</th>
          <th scope="col">Outcome</th>
        </tr>
      </thead>
      <tbody>
        {#each sessions as s (s.session_id)}
          <tr>
            <td>{formatDateTime(s.ended_at)}</td>
            <td>
              {s.username}{#if s.profile_name !== s.username}<span class="dim">
                  · {s.profile_name}</span
                >{/if}
            </td>
            <td><a href={`/item/${s.item_id}`}>{s.title}</a></td>
            <td class="dim">
              {[s.client_name, s.device_name, NETWORK[s.network] ?? s.network]
                .filter(Boolean)
                .join(' · ')}
            </td>
            <td>{deliveryLabel(s.delivery, s.action)}</td>
            <td>{formatListened(s.played_ms)}</td>
            <td>{secondsLabel(s.startup_ms)}</td>
            <td class:bad={s.rebuffer_count > 0}>{stallsLabel(s.rebuffer_count, s.rebuffer_ms)}</td>
            <td>{s.switch_count}</td>
            <td>{droppedLabel(s.dropped_frames, s.total_frames)}</td>
            <td>{rateLabel(s.avg_bitrate_kbps)}</td>
            <td>{rateLabel(s.bandwidth_kbps)}</td>
            <td class:bad={s.error !== null}>{outcome(s)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if nextBefore}
    <p><button class="btn" disabled={loadingMore} onclick={more}>Load older</button></p>
  {/if}
{/if}

<style>
  .head {
    margin: 2rem 0 0.4rem;
  }
  .intro {
    margin: 0 0 0.7rem;
    max-width: 52rem;
  }
  .quiet {
    margin: 0;
  }
  .wrap {
    overflow-x: auto;
    max-width: 90rem;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font-size: 0.88rem;
  }
  th,
  td {
    text-align: left;
    padding: 0.4rem 0.6rem;
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
  }
  th {
    color: var(--text-dim);
    font-weight: 600;
  }
  td a {
    color: inherit;
  }
  .bad {
    color: var(--accent);
  }
</style>
