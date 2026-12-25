<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '$lib/api';
  import AudioShelf from '$lib/AudioShelf.svelte';
  import LibraryTiles from '$lib/LibraryTiles.svelte';
  import OnNowRail from '$lib/OnNowRail.svelte';
  import Rail from '$lib/Rail.svelte';
  import GenrePicks from '$lib/GenrePicks.svelte';
  import type { RecommendationRow } from '$lib/types';
  import { session } from '$lib/session.svelte';
  import {
    AUDIO_RAILS,
    isAudioRail,
    type AudioShelves,
    type ContinueItem,
    type HomeData,
    type Item,
    type LiveChannel,
  } from '$lib/types';

  // Rails in the active profile's order, minus the ones it hid
  // (Preferences → Home Screen). Before a profile loads, or for a
  // rail id this build doesn't know, fall back to the defaults.
  // AB8: the audiobook shelves (D29) are rails too, filled from
  // /api/v1/audiobooks/home across the profile's audiobooks libraries.
  const DEFAULT_RAILS = [
    'libraries',
    'continue_watching',
    'next_up',
    'on_now',
    'recommendations',
    'recently_added',
    'latest',
    ...AUDIO_RAILS,
  ];
  const rails = $derived(
    (
      session.me?.active_profile?.home_rails ??
      DEFAULT_RAILS.map((id) => ({ id, visible: true }))
    )
      .filter((r) => r.visible)
      .map((r) => r.id),
  );

  let home = $state<HomeData | null>(null);
  let rows = $state<RecommendationRow[]>([]);
  async function loadRows() {
    const { data } = await api<RecommendationRow[]>('/api/v1/recommendations');
    if (data) rows = data;
    else shelvesFailed = true;
  }
  function heading(row: RecommendationRow) {
    switch (row.kind) {
      case 'top': return `Top picks based on ${row.seed}`;
      case 'because': return `Because you watched ${row.seed}`;
      case 'genres': return `Your genres: ${row.seed}`;
      case 'trending': return 'Trending worldwide';
      default: return 'Top rated in your library';
    }
  }
  let shelves = $state<AudioShelves | null>(null);
  let error = $state<string | null>(null);
  let loadingShelves = $state(true);
  let shelvesFailed = $state(false);

  async function loadShelves() {
    const { data } = await api<AudioShelves>('/api/v1/audiobooks/home');
    if (data) shelves = data;
    else shelvesFailed = true;
  }

  // D164: what is on changes as programmes end, so ask every minute.
  let onNow = $state<LiveChannel[]>([]);
  let now = $state(Date.now());
  async function loadOnNow() {
    if (!rails.includes('on_now') || !home?.libraries.some((l) => l.kind === 'livetv')) return;
    const { data } = await api<LiveChannel[]>('/api/v1/livetv/on-now');
    if (data) onNow = data;
    now = Date.now();
  }
  const timer = setInterval(() => void loadOnNow(), 60_000);
  onDestroy(() => clearInterval(timer));

  onMount(() => {
    void Promise.allSettled([
      rails.includes('recommendations') && loadRows(),
      rails.some(isAudioRail) && loadShelves(),
    ]).then((results) => {
      if (results.some((r) => r.status === 'rejected')) shelvesFailed = true;
      loadingShelves = false;
    });
    void api<HomeData>('/api/v1/home').then(({ data, error: err }) => {
      if (data) {
        home = data;
        void loadOnNow();
      }
      else error = err ?? 'Could not load Home.';
    }).catch(() => { error = 'Could not load Home. Check your connection and reload.'; });
  });

  function shelfHas(id: string): boolean {
    if (!shelves) return false;
    switch (id) {
      case 'continue_listening':
        return shelves.continue_listening.length > 0;
      case 'continue_series':
        return shelves.continue_series.length > 0;
      case 'recently_added_books':
        return shelves.recently_added.length > 0;
      case 'recent_series':
        return shelves.recent_series.length > 0;
      case 'discover_books':
        return shelves.discover.length > 0;
      case 'listen_again':
        return shelves.listen_again.length > 0;
      case 'newest_authors':
        return shelves.newest_authors.length > 0;
      default:
        return false;
    }
  }

  // UI11: a profile can have libraries and audio shelves but no videos.
  const anyRailShown = $derived(
    !!home &&
      rails.some((id) => {
        if (id === 'libraries') return home!.libraries.length > 0;
        if (id === 'continue_watching') return home!.continue_watching.length > 0;
        if (id === 'next_up') return home!.next_up.length > 0;
        if (id === 'on_now') return onNow.length > 0;
        if (id === 'recommendations') return rows.length > 0;
        if (id === 'recently_added') return home!.recently_added.length > 0;
        if (id === 'latest') return home!.latest.length > 0;
        return shelfHas(id);
      }),
  );

  function progressFor(item: Item): number | null {
    const c = home?.continue_watching.find((x) => x.id === item.id);
    if (!c || !c.duration_ms) return null;
    return Math.min(1, c.position_ms / c.duration_ms);
  }
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !home}
  <p class="dim">Loading…</p>
{:else}
  {#if !anyRailShown}
    {#if loadingShelves}
      <p class="dim">Loading…</p>
    {:else if shelvesFailed}
      <p class="error" role="alert">Could not load all Home rows. Reload to try again.</p>
    {:else if !home.libraries.length}
      <h2>Welcome to Parlour</h2>
      {#if session.me?.user.is_admin}
        <p class="dim">Add a library or give this profile access to an existing one.</p>
        <p><a class="btn primary" href="/admin/library">Manage libraries</a></p>
      {:else}
        <p class="dim">Ask an administrator to share a library with this profile.</p>
      {/if}
    {:else}
      <h2>Nothing to show on Home</h2>
      <p class="dim">
        Choose which rows to show in <a class="link" href="/settings/home">Preferences → Home Screen</a>.
      </p>
    {/if}
  {/if}
  {#each rails as id (id)}
    {#if id === 'continue_watching'}
      <Rail
        title="Continue watching"
        items={home.continue_watching as ContinueItem[]}
        {progressFor}
        wide
      />
    {:else if id === 'next_up'}
      <Rail title="Next up" items={home.next_up} />
    {:else if id === 'on_now'}
      <OnNowRail channels={onNow} {now} />
    {:else if id === 'recommendations'}
      {#if rows.some((r) => r.kind === 'popular')}<GenrePicks refresh={loadRows} />{/if}
      {#each rows as row (`${row.kind}:${row.seed_id}`)}
        <Rail title={heading(row)} items={row.items} recommendations />
      {/each}
    {:else if id === 'recently_added'}
      <Rail title="Recently added" items={home.recently_added} />
    {:else if id === 'libraries'}
      <LibraryTiles libraries={home.libraries} />
    {:else if id === 'latest'}
      {#each home.latest as rail (rail.library_id)}
        <Rail
          title={`Latest in ${rail.library_name}`}
          href={`/library/${rail.library_id}`}
          items={rail.items}
        />
      {/each}
    {:else if shelves && isAudioRail(id)}
      <AudioShelf {id} {shelves} onchanged={loadShelves} />
    {/if}
  {/each}
{/if}

<style>
  .link {
    color: var(--accent);
  }
</style>
