<script lang="ts">
  // Live TV → Channels (LTV7): the channels this profile may watch, in
  // channel order, each with what is on now (and how far through it is)
  // and what comes next. A channel opens the live player; a programme
  // opens its detail. Kept current once a minute. `?library=` picks the
  // Live TV library when the profile has several. Logos come from
  // Parlour's cache only.
  import { onDestroy } from 'svelte';
  import type { Snapshot } from '@sveltejs/kit';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import { programmeProgress } from '$lib/liveMode';
  import Pick from '$lib/Pick.svelte';
  import ProgrammeDialog from '$lib/ProgrammeDialog.svelte';
  import { session } from '$lib/session.svelte';
  import { clockTime, timeRange, type LiveChannel, type LiveProgramme } from '$lib/types';

  const libraries = $derived(session.libraries.filter((l) => l.kind === 'livetv'));
  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);

  let channels = $state<LiveChannel[] | null>(null);
  let error = $state<string | null>(null);
  let group = $state('');
  // Back from a channel finds the same group (R25-71).
  export const snapshot: Snapshot<string> = {
    capture: () => group,
    restore: (was) => (group = was),
  };
  let now = $state(Date.now());
  let open = $state<{ programme: LiveProgramme; channel: LiveChannel } | null>(null);

  const groups = $derived(
    [...new Set((channels ?? []).map((c) => c.group).filter((g): g is string => !!g))].sort(),
  );
  const shown = $derived((channels ?? []).filter((c) => !group || c.group === group));

  async function load() {
    if (!libraryId) {
      channels = [];
      return;
    }
    const { data, error: err } = await api<LiveChannel[]>(
      `/api/v1/livetv/channels?library=${encodeURIComponent(libraryId)}`,
    );
    error = err;
    if (data) channels = data;
    now = Date.now();
  }

  $effect(() => {
    void libraryId;
    channels = null;
    group = '';
    void load();
  });

  // What's on changes as programmes end: reload every minute, and tick
  // the progress bars meanwhile.
  const timer = setInterval(() => void load(), 60_000);
  onDestroy(() => clearInterval(timer));
</script>

<svelte:head><title>{library ? `${library.name} · Channels` : 'Live TV'} · Parlour</title></svelte:head>

<div class="head">
  <h1>{library?.name ?? 'Live TV'}</h1>
  <nav class="choices" aria-label="Live TV">
    <a aria-current="page" href={`/livetv${libraryId ? `?library=${libraryId}` : ''}`}
      >Channels</a
    >
    <a href={`/livetv/guide${libraryId ? `?library=${libraryId}` : ''}`}>Guide</a>
  </nav>
  {#if groups.length > 1}
    <Pick name="All groups" all="All groups" bind:value={group} options={groups} />
  {/if}
</div>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

{#if !libraryId}
  <p class="dim">No Live TV library is shared with this profile.</p>
{:else if channels === null}
  <p class="dim">Loading…</p>
{:else if channels.length === 0}
  <p class="dim">No channels yet.</p>
{:else}
  <ul class="channels">
    {#each shown as c (c.id)}
      <li class="channel" class:hidden-ch={c.hidden}>
        <a class="tune" href={`/watch/live/${c.id}`} aria-label={`Watch ${c.number ?? ''} ${c.name}`.trim()}>
          <span class="logo">
            {#if c.logo_url}
              <img src={c.logo_url} alt="" loading="lazy" />
            {:else}
              <span class="initial" aria-hidden="true">{c.name.slice(0, 1)}</span>
            {/if}
          </span>
          <span class="num">{c.number ?? ''}</span>
          <span class="name">
            {c.name}
            {#if c.hidden}<span class="chip">Hidden</span>{/if}
          </span>
          <span class="go" aria-hidden="true">▶</span>
        </a>
        <div class="progs">
          {#if c.now}
            {@const p = c.now}
            <button type="button" class="prog now" onclick={() => (open = { programme: p, channel: c })}>
              <span class="when">{timeRange(p)}</span>
              <span class="title">{p.title}</span>
              <span
                class="bar"
                role="progressbar"
                aria-label="How far through"
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow={Math.round(programmeProgress(p.starts_at, p.ends_at, now) * 100)}
                ><span style={`width: ${programmeProgress(p.starts_at, p.ends_at, now) * 100}%`}
                ></span></span
              >
            </button>
          {:else}
            <span class="prog none dim">
              {c.has_guide ? 'Nothing listed now' : 'No guide information'}
            </span>
          {/if}
          {#if c.next}
            {@const p = c.next}
            <button type="button" class="prog next" onclick={() => (open = { programme: p, channel: c })}>
              <span class="when">Next · {clockTime(p.starts_at)}</span>
              <span class="title">{p.title}</span>
            </button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
{/if}

{#if open}
  <ProgrammeDialog programme={open.programme} channel={open.channel} onclose={() => (open = null)} />
{/if}

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem 1.2rem;
    margin-bottom: 1rem;
  }
  h1 {
    margin: 0;
  }
  .channels {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.5rem;
  }
  .channel {
    display: grid;
    grid-template-columns: minmax(14rem, 20rem) 1fr;
    gap: 0.8rem;
    align-items: stretch;
    background: var(--bg-card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 0.5rem;
  }
  .hidden-ch {
    opacity: 0.7;
  }
  .tune {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    border-radius: 0.5rem;
    padding: 0.2rem 0.4rem;
  }
  .tune:hover .name {
    color: var(--accent);
  }
  .logo {
    flex: none;
    width: 3.6rem;
    height: 2.4rem;
    display: grid;
    place-items: center;
    background: var(--bg);
    border-radius: 0.4rem;
    overflow: hidden;
  }
  .logo img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .initial {
    font-weight: 700;
    color: var(--text-dim);
  }
  .num {
    flex: none;
    min-width: 2.6rem;
    font-variant-numeric: tabular-nums;
    color: var(--text-dim);
  }
  .name {
    font-weight: 600;
    display: flex;
    gap: 0.4rem;
    align-items: center;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .progs {
    display: grid;
    grid-template-columns: 1.4fr 1fr;
    gap: 0.5rem;
    min-width: 0;
  }
  .prog {
    display: grid;
    align-content: center;
    gap: 0.15rem;
    text-align: left;
    background: var(--bg-raise);
    border: 1px solid transparent;
    border-radius: 0.5rem;
    padding: 0.35rem 0.6rem;
    min-width: 0;
    cursor: pointer;
  }
  .prog:hover {
    border-color: var(--accent);
  }
  .prog.none {
    cursor: default;
  }
  .when {
    font-size: 0.8rem;
    color: var(--text-dim);
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bar {
    display: block;
    height: 3px;
    background: var(--line);
    border-radius: 2px;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .go {
    display: none;
  }
  /* A phone's card reads as in the apps: what is on, how far through
     it is, and what is next on one line. */
  @media (max-width: 760px) {
    .channel {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.3rem;
    }
    .name {
      flex: 1;
    }
    .go {
      display: inline;
      color: var(--accent);
      font-size: 0.8rem;
    }
    .num {
      min-width: 0;
    }
    .progs {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }
    .prog {
      background: none;
      padding: 0.25rem 0.4rem;
    }
    .now .when {
      order: 1;
    }
    .now .bar {
      order: 2;
    }
    .next {
      grid-template-columns: auto minmax(0, 1fr);
      gap: 0.3rem;
      font-size: 0.8rem;
      color: var(--text-dim);
    }
    .next .title::before {
      content: '· ';
    }
  }
</style>
