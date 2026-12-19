<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './api';

  let { refresh }: { refresh: () => Promise<void> } = $props();
  const url = '/api/v1/recommendations/genres';
  let genres = $state<{ genre: string; selected: boolean }[]>([]);
  let busy = $state(false);
  let error = $state('');
  const picks = $derived(genres.filter((g) => g.selected).map((g) => g.genre));

  onMount(async () => {
    const result = await api<typeof genres>(url);
    genres = result.data ?? [];
  });

  async function toggle(genre: string) {
    busy = true;
    error = '';
    const next = picks.includes(genre) ? picks.filter((g) => g !== genre) : [...picks, genre];
    try {
      const result = await api(url, { method: 'PUT', body: JSON.stringify(next) });
      if (result.error) error = result.error;
      else {
        for (const g of genres) g.selected = next.includes(g.genre);
        await refresh();
      }
    } catch { error = 'Could not update recommendations. Please try again.'; }
    finally { busy = false; }
  }
</script>

{#if genres.length}
  <section aria-label="Choose genres">
    <h2>What do you like to watch?</h2>
    <p class="dim">Choose up to five genres to get started. Select again to remove.</p>
    <div>
      {#each genres as g (g.genre)}
        <button class="btn" class:primary={g.selected} aria-pressed={g.selected}
          disabled={busy || (!g.selected && picks.length >= 5)} onclick={() => toggle(g.genre)}>{g.genre}</button>
      {/each}
    </div>
    {#if error}<p role="alert" class="error">{error}</p>{/if}
  </section>
{/if}

<style>
  section { margin: 1.6rem 0; }
  h2 { font-size: 1.15rem; margin: 0; }
  p { margin: .4rem 0 .8rem; }
  div { display: flex; flex-wrap: wrap; gap: .5rem; }
  button { border-radius: 2rem; }
</style>
