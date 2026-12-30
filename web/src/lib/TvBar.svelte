<script lang="ts">
  // The TV that this browser is the remote of (D190), at the bottom of every
  // page: what plays there, or that it just went off.
  import Icon from './Icon.svelte';
  import { remote } from './remote.svelte';
  import { artworkUrl } from './types';

  const playing = $derived(remote.tv?.playing ?? null);
  const wrong = $derived(remote.problem ?? playing?.problem ?? null);
  const standing = $derived(playing?.loading ? ' · Starting…' : playing?.paused ? ' · Paused' : '');
  const shown = $derived(remote.tv !== null || wrong !== null);
  let height = $state(0);

  // The radio's own bar sits above this one. `height` keeps its last value
  // once the bar is gone.
  $effect(() => {
    document.documentElement.style.setProperty('--tv-bar', `${shown ? height : 0}px`);
    return () => document.documentElement.style.removeProperty('--tv-bar');
  });
</script>

{#if shown}
  <section aria-label="TV" bind:offsetHeight={height}>
    <a href="/remote">
      <span class="picture">
        {#if playing?.artwork}<img src={artworkUrl(playing.artwork)} alt="" />
        {:else}<Icon name="screen" />{/if}
      </span>
      <span class="what">
        {#if remote.tv}<span class="name">{playing?.title ?? remote.tv.name}</span>{/if}
        <span class="small" class:dim={!wrong} class:error={wrong} role="status">
          {wrong ?? (playing ? `On ${remote.tv?.name}${standing}` : 'What you play starts there')}
        </span>
      </span>
    </a>
    {#if playing}
      <button type="button" class="btn small" onclick={() => remote.toggle()}
        >{playing.paused ? 'Play' : 'Pause'}</button
      >
    {:else}
      <button
        type="button"
        class="close"
        aria-label={remote.tv ? `Disconnect from ${remote.tv.name}` : 'Close'}
        onclick={() => remote.leave()}>×</button
      >
    {/if}
  </section>
{/if}

<style>
  section {
    position: sticky;
    bottom: var(--music-bar, 0);
    z-index: 9;
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.5rem 1.4rem;
    background: var(--bg-raise);
    border-top: 1px solid var(--line);
  }
  a {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 0.8rem;
  }
  .picture {
    flex: none;
    width: 3rem;
    height: 3rem;
    display: grid;
    place-items: center;
    color: var(--accent);
    font-size: 1.2rem;
  }
  .picture img {
    width: 3rem;
    height: 3rem;
    object-fit: contain;
  }
  .what {
    display: grid;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }
  a:hover .name {
    color: var(--accent);
  }
  .small {
    font-size: 0.85rem;
  }
  .close {
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    background: none;
    border: 0;
    border-radius: 50%;
    color: var(--text-dim);
    font-size: 1.25rem;
    cursor: pointer;
  }
  .close:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  @media (max-width: 900px) {
    section {
      padding: 0.4rem 0.7rem;
    }
  }
</style>
