<script lang="ts">
  // A programme's detail (LTV7), from the channel list or the guide:
  // its title, episode, times, categories and description, its icon
  // from Parlour's cache, and a way to the channel. Opened with a
  // programme brief; the description is fetched when it opens.
  import { api } from '$lib/api';
  import {
    channelLabel,
    timeRange,
    type LiveChannel,
    type LiveProgramme,
    type LiveProgrammeDetail,
  } from '$lib/types';

  let {
    programme,
    channel,
    onclose,
  }: {
    programme: LiveProgramme;
    channel: Pick<LiveChannel, 'id' | 'number' | 'name'>;
    onclose: () => void;
  } = $props();

  let dialog = $state<HTMLDialogElement | null>(null);
  let detail = $state<LiveProgrammeDetail | null>(null);
  let error = $state<string | null>(null);
  let iconFailed = $state(false);

  const onNow = $derived.by(() => {
    const now = Date.now();
    return Date.parse(programme.starts_at) <= now && now < Date.parse(programme.ends_at);
  });
  const dayLabel = $derived(
    new Date(programme.starts_at).toLocaleDateString([], {
      weekday: 'long',
      day: 'numeric',
      month: 'long',
    }),
  );

  $effect(() => {
    dialog?.showModal();
  });

  $effect(() => {
    const id = programme.id;
    detail = null;
    error = null;
    iconFailed = false;
    void api<LiveProgrammeDetail>(`/api/v1/livetv/programmes/${id}`).then(({ data, error: err }) => {
      if (programme.id !== id) return;
      detail = data;
      // The guide moved on (a refresh replaced the programme): the brief
      // still says what it was.
      if (!data) error = err;
    });
  });

  const shown = $derived(detail ?? programme);
</script>

<dialog
  bind:this={dialog}
  class="programme"
  aria-labelledby="programme-title"
  onclose={onclose}
  onclick={(e) => {
    // A click on the backdrop (the dialog itself, outside its box) closes it.
    if (e.target === dialog) dialog?.close();
  }}
>
  <div class="box">
    <header>
      {#if shown.icon_url && !iconFailed}
        <img
          class="icon"
          src={shown.icon_url}
          alt=""
          loading="lazy"
          onerror={() => (iconFailed = true)}
        />
      {/if}
      <div>
        <h2 id="programme-title">{shown.title}</h2>
        {#if shown.subtitle || shown.episode}
          <p class="sub">
            {#if shown.episode}<span class="chip">{shown.episode}</span>{/if}
            {shown.subtitle ?? ''}
          </p>
        {/if}
        <p class="dim">
          {channelLabel(channel)} · {dayLabel} · {timeRange(shown)}
          {#if onNow}<span class="on">On now</span>{/if}
        </p>
      </div>
    </header>
    {#if shown.categories.length > 0}
      <p class="cats">
        {#each shown.categories as c (c)}<span class="chip">{c}</span>{/each}
      </p>
    {/if}
    {#if detail?.description}
      <p class="desc">{detail.description}</p>
    {:else if detail}
      <p class="dim">No description in the guide.</p>
    {:else if error}
      <p class="dim">{error}</p>
    {:else}
      <p class="dim">Loading…</p>
    {/if}
    <div class="row">
      <a class="btn primary" href={`/watch/live/${channel.id}`}
        >{onNow ? 'Watch now' : `Watch ${channel.name}`}</a
      >
      <button type="button" class="btn" onclick={() => dialog?.close()}>Close</button>
    </div>
  </div>
</dialog>

<style>
  dialog {
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-raise);
    color: var(--text);
    padding: 0;
    width: min(36rem, calc(100vw - 2rem));
  }
  dialog::backdrop {
    background: rgba(0, 0, 0, 0.6);
  }
  .box {
    padding: 1.2rem 1.3rem;
  }
  header {
    display: flex;
    gap: 1rem;
    align-items: flex-start;
  }
  .icon {
    width: 6rem;
    max-height: 6rem;
    object-fit: contain;
    border-radius: 0.4rem;
    background: var(--bg);
  }
  h2 {
    margin: 0 0 0.3rem;
    font-size: 1.3rem;
  }
  p {
    margin: 0.3rem 0;
  }
  .sub {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  .cats {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: 0.7rem;
  }
  .desc {
    margin-top: 0.8rem;
    white-space: pre-line;
  }
  .on {
    margin-left: 0.4rem;
    color: var(--accent);
    font-weight: 600;
  }
  .row {
    display: flex;
    gap: 0.7rem;
    margin-top: 1.1rem;
  }
</style>
