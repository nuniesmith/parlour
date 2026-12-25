<script lang="ts">
  // Home's On now row (D164): the profile's channels with a programme
  // on. A tile opens the live player.
  import { programmeProgress } from './liveMode';
  import Shelf from './Shelf.svelte';
  import type { LiveChannel } from './types';

  let { channels, now }: { channels: LiveChannel[]; now: number } = $props();
</script>

{#if channels.length > 0}
  <Shelf title="On now" href="/livetv">
    {#each channels as c (c.id)}
      {@const label = `${c.number ?? ''} ${c.name}`.trim()}
      <a class="tile" href={`/watch/live/${c.id}`} aria-label={`${c.now?.title}, ${label}`}>
        <span class="frame">
          {#if c.logo_url}
            <img src={c.logo_url} alt="" loading="lazy" />
          {:else}
            <span class="initial" aria-hidden="true">{c.name.slice(0, 1)}</span>
          {/if}
          {#if c.now}
            <span class="bar"
              ><span style={`width: ${programmeProgress(c.now.starts_at, c.now.ends_at, now) * 100}%`}
              ></span></span
            >
          {/if}
        </span>
        <span class="title">{c.now?.title}</span>
        <span class="meta">{label}</span>
      </a>
    {/each}
  </Shelf>
{/if}

<style>
  .tile {
    flex: 0 0 200px;
    min-width: 0;
    scroll-snap-align: start;
    display: grid;
    gap: 0.15rem;
    color: inherit;
    text-decoration: none;
  }
  .frame {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    margin-bottom: 0.3rem;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg-card);
    border: 1px solid var(--line);
  }
  .tile:hover .frame,
  .tile:focus-visible .frame {
    border-color: var(--accent);
  }
  img {
    position: absolute;
    inset: 18%;
    width: 64%;
    height: 64%;
    object-fit: contain;
  }
  .initial {
    font-size: 2rem;
    font-weight: 700;
    color: var(--text-dim);
  }
  .bar {
    position: absolute;
    inset: auto 0 0;
    height: 4px;
    background: rgb(0 0 0 / 0.55);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .title,
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-size: 0.92rem;
  }
  @media (max-width: 640px) {
    .tile {
      flex-basis: 180px;
    }
  }
  .meta {
    font-size: 0.78rem;
    color: var(--text-dim);
  }
</style>
