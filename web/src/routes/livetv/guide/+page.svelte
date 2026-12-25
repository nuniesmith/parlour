<script lang="ts">
  // Live TV → Guide (LTV7): channels down, time across. A day picker
  // (today, and each later day the guide reaches), "now" marked by a
  // line across the grid, and a programme's detail on a click. Today
  // starts half an hour before now and scrolls to it; a later day shows
  // midnight to midnight. A channel's cell opens the live player.
  // `?library=` picks the Live TV library when there are several.
  import { onDestroy, tick } from 'svelte';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import { daySpan, guideDays, placeInSpan, type GuideDay } from '$lib/liveMode';
  import ProgrammeDialog from '$lib/ProgrammeDialog.svelte';
  import { session } from '$lib/session.svelte';
  import {
    clockTime,
    timeRange,
    type GuideGrid,
    type GuideRow,
    type LiveProgramme,
  } from '$lib/types';

  /** Width of one hour on the time line. */
  const HOUR_PX = 280;
  const HALF_HOUR = 30 * 60 * 1000;

  const libraries = $derived(session.libraries.filter((l) => l.kind === 'livetv'));
  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);

  let grid = $state<GuideGrid | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let now = $state(Date.now());
  let lastEnd = $state<number | null>(null);
  let dayKey = $state<string | null>(null);
  let open = $state<{ programme: LiveProgramme; channel: GuideRow } | null>(null);
  let scroller = $state<HTMLDivElement | null>(null);

  const days = $derived(guideDays(now, lastEnd));
  const day = $derived<GuideDay | undefined>(days.find((d) => d.key === dayKey) ?? days[0]);
  const span = $derived(day ? daySpan(day, now) : null);
  const width = $derived(span ? ((span.to - span.from) / 3_600_000) * HOUR_PX : 0);
  const ticks = $derived.by(() => {
    if (!span) return [];
    const out: number[] = [];
    for (let t = Math.ceil(span.from / HALF_HOUR) * HALF_HOUR; t < span.to; t += HALF_HOUR) out.push(t);
    return out;
  });
  const nowLeft = $derived(
    span && now >= span.from && now < span.to ? ((now - span.from) / (span.to - span.from)) * 100 : null,
  );

  function dayLabel(d: GuideDay, i: number): string {
    if (i === 0) return 'Today';
    if (i === 1) return 'Tomorrow';
    return new Date(d.start).toLocaleDateString([], { weekday: 'short', day: 'numeric', month: 'short' });
  }

  // Today's grid scrolls to now when it first shows (and when Today is
  // picked again), not each time it reloads.
  let scrollPending = true;

  async function load() {
    if (!libraryId || !span) return;
    loading = true;
    const q = new URLSearchParams({
      library: libraryId,
      from: new Date(span.from).toISOString(),
      to: new Date(span.to).toISOString(),
    });
    const { data, error: err } = await api<GuideGrid>(`/api/v1/livetv/guide?${q}`);
    loading = false;
    error = err;
    if (!data) return;
    grid = data;
    lastEnd = data.last_end ? Date.parse(data.last_end) : null;
    if (scrollPending) {
      await tick();
      if (nowLeft === null || !scroller) return;
      scrollPending = false;
      // Leave a little of what has passed in view.
      scroller.scrollLeft = Math.max(0, (nowLeft / 100) * width - HOUR_PX / 4);
    }
  }

  // A new library or day loads its grid.
  let loadedFor = '';
  let loadedLibrary: string | null = null;
  $effect(() => {
    const key = `${libraryId}|${span?.from}|${span?.to}`;
    if (key === loadedFor) return;
    if (libraryId !== loadedLibrary) scrollPending = true;
    loadedLibrary = libraryId;
    loadedFor = key;
    void load();
  });

  function pickDay(d: GuideDay, i: number) {
    dayKey = d.key;
    scrollPending = i === 0;
    if (scroller) scroller.scrollLeft = 0;
  }

  // "Now" moves along; the grid itself reloads every five minutes.
  const clock = setInterval(() => (now = Date.now()), 30_000);
  const refresh = setInterval(() => void load(), 5 * 60_000);
  onDestroy(() => {
    clearInterval(clock);
    clearInterval(refresh);
  });

  function place(p: LiveProgramme) {
    return span ? placeInSpan(p.starts_at, p.ends_at, span.from, span.to) : null;
  }
</script>

<svelte:head><title>{library ? `${library.name} · Guide` : 'Guide'} · Parlour</title></svelte:head>

<div class="head">
  <h1>{library?.name ?? 'Live TV'}</h1>
  <nav class="choices" aria-label="Live TV">
    <a href={`/livetv${libraryId ? `?library=${libraryId}` : ''}`}>Channels</a>
    <a aria-current="page" href={`/livetv/guide${libraryId ? `?library=${libraryId}` : ''}`}>Guide</a>
  </nav>
  <div class="choices" role="group" aria-label="Day">
    {#each days as d, i (d.key)}
      <button type="button" aria-pressed={d.key === day?.key} onclick={() => pickDay(d, i)}
        >{dayLabel(d, i)}</button
      >
    {/each}
  </div>
  {#if loading}<span class="dim">Loading…</span>{/if}
</div>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

{#if !libraryId}
  <p class="dim">No Live TV library is shared with this profile.</p>
{:else if grid === null}
  {#if !error}<p class="dim">Loading…</p>{/if}
{:else if grid.channels.length === 0}
  <p class="dim">No channels yet.</p>
{:else if span}
  <div class="guide" bind:this={scroller} style={`--w: ${width}px`}>
    <div class="corner"></div>
    <div class="times" aria-hidden="true">
      {#each ticks as t (t)}
        <span class="tick" style={`left: ${((t - span.from) / (span.to - span.from)) * 100}%`}
          >{clockTime(new Date(t).toISOString())}</span
        >
      {/each}
      {#if nowLeft !== null}<span class="now-flag" style={`left: ${nowLeft}%`}>Now</span>{/if}
    </div>
    {#each grid.channels as c (c.id)}
      <a class="ch" href={`/watch/live/${c.id}`} title={`Watch ${c.name}`}>
        {#if c.logo_url}<img src={c.logo_url} alt="" loading="lazy" />{/if}
        <span class="num">{c.number ?? ''}</span>
        <span class="name">{c.name}</span>
        {#if c.hidden}<span class="chip">Hidden</span>{/if}
      </a>
      <div class="row" role="group" aria-label={`${c.name} programmes`}>
        {#each c.programmes as p (p.id)}
          {@const at = place(p)}
          {#if at}
            {@const airing = Date.parse(p.starts_at) <= now && now < Date.parse(p.ends_at)}
            <button
              type="button"
              class="prog"
              class:airing
              class:cut-start={at.clippedStart}
              class:cut-end={at.clippedEnd}
              style={`left: ${at.left}%; width: ${at.width}%`}
              title={`${p.title} · ${timeRange(p)}`}
              onclick={() => (open = { programme: p, channel: c })}
            >
              <span class="t">{p.title}</span>
              <span class="w">{timeRange(p)}</span>
            </button>
          {/if}
        {:else}
          <span class="empty dim">{c.has_guide ? 'Nothing listed' : 'No guide information'}</span>
        {/each}
        {#if nowLeft !== null}<span class="now-line" style={`left: ${nowLeft}%`} aria-hidden="true"
          ></span>{/if}
      </div>
    {/each}
  </div>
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
  .guide {
    --ch: 13rem;
    display: grid;
    grid-template-columns: var(--ch) var(--w);
    grid-template-rows: 2.6rem;
    grid-auto-rows: 3.6rem;
    overflow: auto;
    max-height: 75vh;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-card);
  }
  /* A phone's channels are narrow, so more of the evening shows. */
  @media (max-width: 640px) {
    .guide {
      --ch: 5.6rem;
      grid-auto-rows: 4.6rem;
    }
    .guide .ch {
      flex-wrap: wrap;
      align-content: center;
      align-items: start;
      gap: 0.15rem 0.25rem;
      padding: 0 0.4rem;
      font-size: 0.75rem;
      line-height: 1.2;
    }
    .guide .ch img {
      width: 2rem;
      height: 1.4rem;
      margin-right: calc(100% - 2rem);
    }
    .guide .ch .num {
      min-width: 0;
    }
    .guide .ch .name {
      flex: 1;
      white-space: normal;
      display: -webkit-box;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      -webkit-box-orient: vertical;
    }
  }
  .corner,
  .times {
    position: sticky;
    top: 0;
    z-index: 3;
    height: 2.6rem;
    background: var(--bg-raise);
    border-bottom: 1px solid var(--line);
  }
  .corner {
    left: 0;
    z-index: 4;
  }
  .tick {
    position: absolute;
    top: 0.2rem;
    padding-left: 0.35rem;
    border-left: 1px solid var(--line);
    font-size: 0.8rem;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .now-flag {
    position: absolute;
    bottom: 0.15rem;
    transform: translateX(-50%);
    background: var(--accent);
    color: var(--accent-ink);
    border-radius: 999px;
    padding: 0 0.45rem;
    font-size: 0.75rem;
    font-weight: 700;
  }
  .ch {
    position: sticky;
    left: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0 0.6rem;
    background: var(--bg-raise);
    border-bottom: 1px solid var(--line);
    border-right: 1px solid var(--line);
    min-width: 0;
  }
  .ch:hover .name {
    color: var(--accent);
  }
  .ch img {
    width: 2.6rem;
    height: 1.8rem;
    object-fit: contain;
  }
  .ch .num {
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
    min-width: 2.2rem;
  }
  .ch .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row {
    position: relative;
    border-bottom: 1px solid var(--line);
  }
  .prog {
    position: absolute;
    top: 0.25rem;
    bottom: 0.25rem;
    display: grid;
    align-content: center;
    gap: 0.1rem;
    padding: 0 0.5rem;
    text-align: left;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.4rem;
    overflow: hidden;
    cursor: pointer;
    min-width: 0;
  }
  .prog:hover,
  .prog:focus-visible {
    border-color: var(--accent);
    z-index: 1;
  }
  .prog.airing {
    background: #2a2416;
    border-color: #5b4728;
  }
  .prog.cut-start {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }
  .prog.cut-end {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .t,
  .w {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .w {
    font-size: 0.75rem;
    color: var(--text-dim);
  }
  .empty {
    position: sticky;
    left: var(--ch);
    display: inline-block;
    padding: 1.1rem 0.8rem;
  }
  .now-line {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--accent);
    pointer-events: none;
    z-index: 1;
  }
</style>
