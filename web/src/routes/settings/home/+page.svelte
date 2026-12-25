<script lang="ts">
  // Preferences → Home Screen: which rails Home shows, and in
  // what order. Saved on the profile, so every device signed in
  // to it sees the same Home.
  import { session } from '$lib/session.svelte';
  import { ALWAYS_SHOWN_RAILS, RAIL_LABELS, updateActiveProfile } from '$lib/preferences';
  import type { HomeRail } from '$lib/types';

  let rails = $state.raw<HomeRail[]>(session.me?.active_profile?.home_rails ?? []);
  let error = $state<string | null>(null);
  let last: Promise<unknown> = Promise.resolve();

  /** Shown at once. Saved one after another, so the last one made is the one kept. */
  function arrange(next: HomeRail[]) {
    rails = next;
    last = last.then(async () => {
      const r = await updateActiveProfile({ home_rails: next });
      error = r.error;
      if (!r.ok) rails = session.me?.active_profile?.home_rails ?? rails;
    });
  }

  function move(index: number, by: -1 | 1) {
    const next = [...rails];
    [next[index], next[index + by]] = [next[index + by], next[index]];
    arrange(next);
  }
</script>

<h2>Home Screen</h2>
<p class="dim">
  The rows on Home and their order. The audiobook rows also order an audiobooks library.
</p>

<div class="form">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <ol>
    {#each rails as rail, i (rail.id)}
      {@const name = RAIL_LABELS[rail.id] ?? rail.id}
      {@const always = ALWAYS_SHOWN_RAILS.includes(rail.id)}
      <li>
        <label>
          <input
            type="checkbox"
            role="switch"
            class="switch"
            checked={rail.visible}
            disabled={always}
            onchange={(e) =>
              arrange(rails.map((r) => (r.id === rail.id ? { ...r, visible: e.currentTarget.checked } : r)))}
          />
          {name}{always ? ' (always shown)' : ''}
        </label>
        <button type="button" disabled={i === 0} aria-label={`Move ${name} up`} onclick={() => move(i, -1)}>↑</button>
        <button
          type="button"
          disabled={i === rails.length - 1}
          aria-label={`Move ${name} down`}
          onclick={() => move(i, 1)}>↓</button
        >
      </li>
    {/each}
  </ol>
  <p>
    <button
      class="btn"
      type="button"
      onclick={() => arrange(Object.keys(RAIL_LABELS).map((id) => ({ id, visible: true })))}
      >Reset Home to default</button
    >
  </p>
</div>

<style>
  ol {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 0.3rem;
  }
  li {
    display: flex;
    align-items: center;
  }
  li label {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 0.8rem;
    min-height: 2.75rem;
    cursor: pointer;
  }
  li button {
    flex: none;
    width: 2.75rem;
    height: 2.75rem;
    border: 0;
    border-radius: 50%;
    background: none;
    color: var(--accent);
    font-size: 1.1rem;
    cursor: pointer;
  }
  li button:hover {
    background: var(--bg-raise);
  }
  li button:disabled {
    background: none;
    color: var(--line);
    cursor: default;
  }
</style>
