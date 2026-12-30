<script lang="ts">
  // Chooses the TV that what is played goes to, and holds its buttons (D190).
  import Icon from '$lib/Icon.svelte';
  import { remote } from '$lib/remote.svelte';
  import { session } from '$lib/session.svelte';
  import { artworkUrl, formatDurationMs } from '$lib/types';

  const playing = $derived(remote.tv?.playing ?? null);
  const wrong = $derived(remote.problem ?? playing?.problem ?? null);
  const line = $derived(
    [playing?.line, playing?.loading ? 'Starting…' : playing?.paused ? 'Paused' : null]
      .filter(Boolean)
      .join(' · '),
  );

  // Its place moves on between two answers.
  let dragged = $state<number | null>(null);
  let tick = $state(0);
  $effect(() => {
    const timer = setInterval(() => tick++, 500);
    return () => clearInterval(timer);
  });
  const place = $derived.by(() => {
    void tick;
    return dragged ?? remote.place();
  });
  const clock = (ms: number) => formatDurationMs(ms) || '0:00';
</script>

{#if wrong}<p class="error" role="alert">{wrong}</p>{/if}

{#if remote.tv}
  <div class="remote">
    {#if playing}
      <section class="card" aria-label="What plays">
        <div class="picture">
          {#if playing.artwork}<img src={artworkUrl(playing.artwork)} alt="" />
          {:else}<Icon name="screen" />{/if}
        </div>
        <h2>{playing.title}</h2>
        {#if line}<p class="dim">{line}</p>{/if}
        {#if playing.duration_ms}
          <input
            type="range"
            min="0"
            max={playing.duration_ms}
            step="1000"
            value={place}
            aria-label="Position"
            aria-valuetext={`${clock(place)} of ${clock(playing.duration_ms)}`}
            oninput={(e) => (dragged = Number(e.currentTarget.value))}
            onchange={(e) => {
              remote.seek(Number(e.currentTarget.value));
              dragged = null;
            }}
          />
          <p class="times"><span>{clock(place)}</span><span>−{clock(playing.duration_ms - place)}</span></p>
        {/if}
        <p class="buttons">
          {#if playing.duration_ms}
            <button type="button" class="btn" aria-label="Back 10 seconds" onclick={() => remote.skip(-10)}
              >−10 s</button
            >
          {/if}
          <button type="button" class="btn primary" onclick={() => remote.toggle()}
            >{playing.paused ? 'Play' : 'Pause'}</button
          >
          {#if playing.duration_ms}
            <button type="button" class="btn" aria-label="Forward 30 seconds" onclick={() => remote.skip(30)}
              >+30 s</button
            >
          {/if}
        </p>
        <p class="buttons">
          {#if playing.next}<button type="button" class="btn" onclick={() => remote.next()}>Next</button>{/if}
          <button type="button" class="btn" onclick={() => remote.stop()}>Stop</button>
        </p>
      </section>
    {:else}
      <p>Nothing is playing. Press Play on a film, an episode or a channel, and it starts there.</p>
    {/if}
    <button type="button" class="btn leave" onclick={() => remote.leave()}>Disconnect</button>
  </div>
{:else if remote.tvs?.length}
  <p>What you play goes to the TV you choose. This page is its remote.</p>
  <ul>
    {#each remote.tvs as tv (tv.id)}
      <li>
        <button type="button" class="tv" onclick={() => remote.take(tv)}>
          <Icon name="screen" />
          <span class="what">
            <span class="name">{tv.name}</span>
            <span class="dim small">{tv.playing ? `Playing ${tv.playing.title}` : 'Ready'}</span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
{:else if remote.tvs}
  <p>
    No TV is on. Open Parlour on your TV and choose {session.me?.active_profile?.name} there. It shows
    up here by itself.
  </p>
{:else}
  <p class="dim">Looking for TVs…</p>
{/if}

<style>
  .remote,
  ul {
    max-width: 30rem;
  }
  .card {
    display: grid;
    gap: 0.6rem;
    padding: 1.2rem;
    text-align: center;
    background: var(--bg-card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .card > * {
    margin: 0;
  }
  .picture {
    height: 14rem;
    display: grid;
    place-items: center;
    color: var(--accent);
    font-size: 2.5rem;
  }
  .picture img {
    height: 14rem;
    max-width: 100%;
    object-fit: contain;
  }
  .times,
  .buttons {
    display: flex;
  }
  .times {
    justify-content: space-between;
    color: var(--text-dim);
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }
  .buttons {
    justify-content: center;
    gap: 0.6rem;
  }
  .leave {
    width: 100%;
    justify-content: center;
    margin-top: 0.9rem;
  }
  ul {
    display: grid;
    gap: 0.6rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .tv {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 0.9rem;
    padding: 0.8rem 1rem;
    color: var(--accent);
    text-align: left;
    background: var(--bg-card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    cursor: pointer;
  }
  .tv:hover {
    border-color: var(--accent);
  }
  .what {
    display: grid;
    min-width: 0;
    color: var(--text);
  }
  .small {
    font-size: 0.85rem;
  }
</style>
