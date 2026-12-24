<script lang="ts">
  // What music plays, at the bottom of every page (D147). The player
  // itself is `musicPlayer.svelte.ts`.
  import Lyrics from './Lyrics.svelte';
  import { artistNames } from './music';
  import { music } from './musicPlayer.svelte';
  import { formatDurationMs, posterUrl } from './types';

  let panel = $state<'queue' | 'lyrics' | null>(null);
  let height = $state(0);

  const track = $derived(music.current?.track ?? null);
  const toggle = (which: 'queue' | 'lyrics') => (panel = panel === which ? null : which);
  const clock = (ms: number) => formatDurationMs(ms) || '0:00';
  const REPEAT = { off: 'Repeat is off', all: 'Repeating the queue', one: 'Repeating this song' };

  $effect(() => music.showOnSystem());
  $effect(() => music.showPlaceOnSystem());

  // The radio's own bar sits above this one.
  $effect(() => {
    document.documentElement.style.setProperty('--music-bar', `${height}px`);
    return () => document.documentElement.style.removeProperty('--music-bar');
  });
</script>

{#if track}
  <section class="music" aria-label="Music player" bind:offsetHeight={height}>
    {#if panel === 'lyrics'}
      <div class="lyrics" id="music-lyrics">
        <Lyrics song={track.id} position={music.position} onseek={(ms) => music.seek(ms)} />
      </div>
    {:else if panel === 'queue'}
      <div class="queue" id="music-queue">
        <div class="head">
          <h2>Queue</h2>
          <label class="level">
            <input
              type="checkbox"
              checked={music.level}
              onchange={(e) => music.setLevel(e.currentTarget.checked)}
            />
            Even volume for all songs
          </label>
        </div>
        <ol>
          {#each music.queue.entries as e, i (e.key)}
            <li class:on={i === music.queue.index} class:heard={i < music.queue.index}>
              <button
                type="button"
                class="jump"
                aria-current={i === music.queue.index ? 'true' : undefined}
                onclick={() => music.jump(e.key)}
              >
                <span class="name">{e.track.title}</span>
                <span class="dim small">{artistNames(e.track.artists)}</span>
              </button>
              {#if i !== music.queue.index}
                <button
                  type="button"
                  class="icon"
                  aria-label={`Remove ${e.track.title} from the queue`}
                  onclick={() => music.remove(e.key)}>×</button
                >
              {/if}
            </li>
          {/each}
        </ol>
      </div>
    {/if}
    <div class="seek">
      <span class="small">{clock(music.position)}</span>
      <input
        type="range"
        min="0"
        max={Math.max(1, music.duration)}
        step="1000"
        value={music.position}
        disabled={music.preparing}
        aria-label="Position in the song"
        aria-valuetext={`${clock(music.position)} of ${clock(music.duration)}`}
        onchange={(e) => music.seek(Number(e.currentTarget.value))}
      />
      <span class="small">{clock(music.duration)}</span>
    </div>
    <div class="row">
      <a class="cover" href={`/album/${track.album_id}`} aria-label={`Open ${track.album}`}>
        {#if track.has_cover}
          <img src={posterUrl(track.album_id)} alt="" />
        {:else}
          <span aria-hidden="true">♪</span>
        {/if}
      </a>
      <div class="what">
        <span class="name" data-testid="music-title">{track.title}</span>
        <span class="small dim" role="status">
          {#if music.problem}
            <span class="error">{music.problem}</span>
          {:else if music.preparing}
            Preparing this song for your browser…
          {:else}
            {#each track.artists as a, i (a.id)}{#if i},{' '}{/if}<a href={`/artist/${a.id}`}
                >{a.name}</a
              >{/each}
          {/if}
        </span>
      </div>
      <div class="controls">
        <button type="button" class="icon" aria-label="Previous song" onclick={() => music.previous()}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 5h2v14H6zM20 5v14L9 12z" /></svg>
        </button>
        <button
          type="button"
          class="icon main"
          aria-label={music.playing ? 'Pause' : 'Play'}
          onclick={() => music.toggle()}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            {#if music.playing}<path d="M6 5h4v14H6zM14 5h4v14h-4z" />{:else}<path
                d="M7 4v16l13-8z"
              />{/if}
          </svg>
        </button>
        <button type="button" class="icon" aria-label="Next song" onclick={() => music.next()}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M16 5h2v14h-2zM4 5v14l11-7z" /></svg>
        </button>
      </div>
      <div class="extra">
        <button
          type="button"
          class="icon wide"
          aria-label={`Like ${track.title}`}
          aria-pressed={music.liked(track)}
          onclick={() => void music.toggleLike(track)}>{music.liked(track) ? '♥' : '♡'}</button
        >
        <button
          type="button"
          class="icon"
          aria-label="Shuffle"
          title="Shuffle"
          aria-pressed={music.shuffled}
          onclick={() => music.toggleShuffle()}
        >
          <svg class="line" viewBox="0 0 24 24" aria-hidden="true"
            ><path d="M3 7h4l10 10h4M3 17h4l3-3M14 10l3-3h4M18 4l3 3-3 3M18 14l3 3-3 3" /></svg
          >
        </button>
        <button
          type="button"
          class="icon"
          aria-label={REPEAT[music.repeat]}
          title={REPEAT[music.repeat]}
          aria-pressed={music.repeat !== 'off'}
          onclick={() => music.cycleRepeat()}
        >
          <svg class="line" viewBox="0 0 24 24" aria-hidden="true"
            ><path d="M4 11V7h16M17 4l3 3-3 3M20 13v4H4M7 14l-3 3 3 3" /></svg
          >{#if music.repeat === 'one'}<span class="one">1</span>{/if}
        </button>
        <button
          type="button"
          class="icon"
          aria-label="Lyrics"
          title="Lyrics"
          aria-expanded={panel === 'lyrics'}
          aria-controls="music-lyrics"
          aria-pressed={panel === 'lyrics'}
          onclick={() => toggle('lyrics')}
        >
          <svg class="line" viewBox="0 0 24 24" aria-hidden="true"
            ><path d="M4 5h16v11h-8l-4 4v-4H4zM8 9h8M8 12h5" /></svg
          >
        </button>
        <button
          type="button"
          class="icon"
          aria-label="Queue"
          title="Queue"
          aria-expanded={panel === 'queue'}
          aria-controls="music-queue"
          aria-pressed={panel === 'queue'}
          onclick={() => toggle('queue')}
        >
          <svg class="line" viewBox="0 0 24 24" aria-hidden="true"
            ><path d="M4 6h16M4 12h16M4 18h10" /></svg
          >
        </button>
        <input
          class="volume"
          type="range"
          min="0"
          max="1"
          step="0.05"
          value={music.volume}
          aria-label="Volume"
          oninput={(e) => music.setVolume(Number(e.currentTarget.value))}
        />
        <button
          type="button"
          class="icon"
          aria-label="Stop the music"
          title="Stop"
          onclick={() => {
            panel = null;
            music.close();
          }}>×</button
        >
      </div>
    </div>
  </section>
{/if}

<style>
  .music {
    position: sticky;
    bottom: 0;
    z-index: 9;
    padding: 0.4rem 1.4rem 0.6rem;
    background: var(--bg-raise);
    border-top: 1px solid var(--line);
  }
  .seek {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
  .seek input {
    flex: 1;
    min-width: 0;
  }
  input[type='range'] {
    accent-color: var(--accent);
  }
  .row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 0.8rem;
  }
  .cover {
    width: 3rem;
    height: 3rem;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: 0.4rem;
    background: var(--bg);
    color: var(--text-dim);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .what,
  .jump {
    display: grid;
    min-width: 0;
  }
  .what > *,
  .jump > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 600;
  }
  .small {
    font-size: 0.85rem;
  }
  .what a:hover {
    color: var(--text);
  }
  .controls,
  .extra {
    display: flex;
    align-items: center;
    gap: 0.2rem;
  }
  .extra {
    justify-content: end;
  }
  .icon {
    position: relative;
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    display: grid;
    place-items: center;
    padding: 0;
    background: none;
    border: 0;
    border-radius: 50%;
    color: var(--text-dim);
    font-size: 1.25rem;
    cursor: pointer;
  }
  .icon:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  .icon[aria-pressed='true'] {
    color: var(--accent);
  }
  .main,
  .main:hover {
    background: var(--accent);
    color: var(--accent-ink);
  }
  svg {
    width: 1.3rem;
    height: 1.3rem;
    fill: currentColor;
  }
  svg.line {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .one {
    position: absolute;
    right: 0.3rem;
    top: 0.2rem;
    font-size: 0.7rem;
    font-weight: 700;
  }
  .volume {
    width: 6rem;
  }
  .queue {
    max-height: min(24rem, 50vh);
    overflow-y: auto;
    margin-bottom: 0.5rem;
  }
  .lyrics {
    margin-bottom: 0.5rem;
  }
  h2 {
    margin: 0.4rem 0;
    font-size: 1rem;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }
  .head,
  .level {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .head {
    justify-content: space-between;
  }
  .level {
    padding: 0.4rem 0.5rem;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .jump {
    flex: 1;
    padding: 0.45rem 0.5rem;
    background: none;
    border: 0;
    text-align: left;
    cursor: pointer;
  }
  .jump:hover {
    background: var(--bg-card);
  }
  .on .name {
    color: var(--accent);
  }
  .heard .name {
    color: var(--text-dim);
    font-weight: 400;
  }
  @media (max-width: 900px) {
    .music {
      padding: 0.3rem 0.7rem 0.5rem;
    }
    .row {
      grid-template-columns: auto minmax(0, 1fr) auto;
      gap: 0.3rem 0.7rem;
    }
    .extra {
      grid-column: 1 / -1;
      justify-content: space-between;
    }
    .volume {
      display: none;
    }
  }
</style>
