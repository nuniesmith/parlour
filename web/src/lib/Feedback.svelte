<script lang="ts">
  import { api } from './api';
  import Pill from './Pill.svelte';
  import { session, type Signal } from './session.svelte';
  import type { Item } from './types';

  let { item, compact = false }: { item: Item; compact?: boolean } = $props();
  const choices = [
    ['up', 'Thumbs up'], ['down', 'Thumbs down'], ['not_interested', 'Not interested'],
  ] as const;
  let failed = $state(false);
  async function toggle(signal: Signal) {
    const id = item.id;
    const feedback = session.feedback;
    const saving = session.saving;
    const clear = feedback[id] === signal;
    saving[id] = true;
    failed = false;
    try {
      const result = await api(`/api/v1/items/${id}/feedback`, clear
        ? { method: 'DELETE' }
        : { method: 'PUT', body: JSON.stringify({ signal }) });
      if (result.status !== 204) failed = true;
      else if (clear) delete feedback[id];
      else feedback[id] = signal;
    } catch { failed = true; }
    finally { delete saving[id]; }
  }
</script>

{#if item.kind === 'movie' || item.kind === 'series'}
  <div class:compact role="group" aria-label={`Feedback for ${item.title}`}>
    {#each choices as [signal, label]}
      <Pill {label} of={item.title} {compact} on={session.feedback[item.id] === signal}
        disabled={session.saving[item.id]} onclick={() => toggle(signal)}>
        {#if signal === 'not_interested'}
          <circle cx="12" cy="12" r="9"/><path d="M6 6l12 12"/>
        {:else}
          <path transform={signal === 'down' ? 'rotate(180 12 12)' : undefined}
            d="M3 10h4v11H3zM7 10l5-8c3 0 3 3 2 7h5q3 0 2 4l-2 6q-.5 2-3 2H7"/>
        {/if}
      </Pill>
    {/each}
  </div>
  {#if failed}<small role="alert">Feedback not saved. Try again.</small>{/if}
{/if}

<style>
  div { display: flex; flex-wrap: wrap; gap: .4rem; }
  .compact { gap: 0; margin: .25rem 0; max-width: 150px; }
  /* On a title's page these go on in the row of its other marks. */
  @media (max-width: 640px) {
    div:not(.compact) { display: contents; }
  }
</style>
