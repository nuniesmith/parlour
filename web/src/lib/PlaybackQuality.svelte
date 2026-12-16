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
  // R6: the cursor is the last row's end and session together.
  let nextBefore = $state<{ at: string; session: string | null } | null>(null);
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
      nextBefore = data.next_before
        ? { at: data.next_before, session: data.next_before_session }
        : null;
      error = null;
    } else {
      error = err ?? 'Could not load playback quality.';
    }
  }

  async function more() {
    if (!nextBefore) return;
    loadingMore = true;
    const { data, error: err } = await api<PlaybackQualityPage>(
      `/api/v1/admin/playback/quality?limit=25&before=${encodeURIComponent(nextBefore.at)}` +
        (nextBefore.session ? `&before_session=${nextBefore.session}` : ''),
    );
    loadingMore = false;
    if (data) {
      sessions = [...(sessions ?? []), ...data.sessions];
      nextBefore = data.next_before
        ? { at: data.next_before, session: data.next_before_session }
        : null;
    } else {
      error = err ?? 'Could not load older playbacks.';
    }
  }

  onMount(() => {
    void load();
  });

  /** Who watched, and on what: the user (and profile, when it isn't
   *  theirs by name), then the client and device. */
  function who(s: PlaybackQuality): string {
    const person = s.profile_name === s.username ? s.username : `${s.username} (${s.profile_name})`;
    return [person, s.client_name, s.device_name].filter(Boolean).join(' · ');
  }

  /** How it ended: the error that stopped it, the recoveries it needed,
   *  or fine. */
  function outcome(s: PlaybackQuality): string {
    const n = s.recoveries;
    if (s.error) {
      const after = n === 0 ? '' : n === 1 ? ', after a recovery' : `, after ${n} recoveries`;
      return `Stopped: ${s.error}${after}`;
    }
    if (n === 0) return 'Fine';
    return n === 1 ? 'Recovered once' : `Recovered ${n} times`;
  }
</script>

<h2 class="head">Playback quality</h2>
<p class="dim intro">
  What each finished video playback measured: how long it took to start, how often and how long
  it stalled, the frames it dropped, its bitrate and the link speed the player measured, and
  whether it had to recover. Kept for 90 days.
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
          <th scope="col">Title</th>
          <th scope="col">Ended</th>
          <th scope="col">Stream</th>
          <th scope="col">Startup</th>
          <th scope="col">Stalls</th>
          <th scope="col">Dropped</th>
          <th scope="col">Bitrate</th>
          <th scope="col">Outcome</th>
        </tr>
      </thead>
      <tbody>
        {#each sessions as s (s.session_id)}
          <tr>
            <td class="wide">
              <a href={`/item/${s.item_id}`}>{s.title}</a>
              <span class="sub">{who(s)}</span>
            </td>
            <td>
              {formatDateTime(s.ended_at)}
              <span class="sub">watched {formatListened(s.played_ms)}</span>
            </td>
            <td>
              {deliveryLabel(s.delivery, s.action)}
              <span class="sub">{NETWORK[s.network] ?? s.network}</span>
            </td>
            <td>{secondsLabel(s.startup_ms)}</td>
            <td class:bad={s.rebuffer_count > 0}>{stallsLabel(s.rebuffer_count, s.rebuffer_ms)}</td>
            <td>{droppedLabel(s.dropped_frames, s.total_frames)}</td>
            <td>
              {rateLabel(s.avg_bitrate_kbps)}
              {#if s.bandwidth_kbps !== null}<span class="sub">link {rateLabel(s.bandwidth_kbps)}</span>{/if}
              {#if s.switch_count > 0}<span class="sub"
                  >{s.switch_count === 1 ? '1 rung change' : `${s.switch_count} rung changes`}</span
                >{/if}
            </td>
            <td class="wide" class:bad={s.error !== null}>{outcome(s)}</td>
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
    vertical-align: top;
    padding: 0.45rem 0.55rem;
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
  }
  /* The title and the outcome wrap, so the numbers stay in view. */
  td.wide {
    white-space: normal;
    min-width: 10rem;
    max-width: 18rem;
  }
  .sub {
    display: block;
    color: var(--text-dim);
    font-size: 0.8rem;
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
