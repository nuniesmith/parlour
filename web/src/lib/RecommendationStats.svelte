<script lang="ts">
  import { api } from './api';
  import { onMount } from 'svelte';

  const path = '/api/v1/admin/recommendations';
  const labels: Record<string, string> = {
    top: 'Top picks', popular: 'Top rated', trending: 'Trending', genres: 'Your genres',
    similar: 'More like this', because: 'Because you watched',
  };
  type Row = { rail: string; served: number; opens: number; plays: number };
  let rows = $state<Row[] | null>(null);
  let trials = $state<[number, number, number][] | null>(null);
  let busy = $state(false);
  let runFailed = $state(false);
  let failed = $state(false);
  onMount(() => {
    void api<Row[]>(path).then(({ data }) => { rows = data; failed = !data; })
      .catch(() => { failed = true; });
  });
  async function evaluate() {
    busy = true;
    runFailed = false;
    trials = null;
    try {
      const { data } = await api<[number, number, number][]>(path, { method: 'POST' });
      trials = data;
      runFailed = !data;
    } catch {
      runFailed = true;
    } finally { busy = false; }
  }
</script>

<section>
  <h2>Recommendations</h2>
  <p class="dim">Last 30 days · Plays count within an hour of opening a title.</p>
  {#if failed}<p role="alert">Could not load recommendation activity.</p>
  {:else if !rows}<p>Loading activity…</p>
  {:else if !rows.length}<p>No recommendations served yet.</p>
  {:else}
    <table>
      <thead><tr><th>Row</th><th>Served</th><th>Opens</th><th>Plays</th></tr></thead>
      <tbody>{#each rows as row}
        <tr><th>{labels[row.rail] ?? row.rail}</th><td>{row.served}</td><td>{row.opens}</td><td>{row.plays}</td></tr>
      {/each}</tbody>
    </table>
  {/if}
  <h3>Top 20 accuracy</h3>
  <p class="dim">Hide each profile’s last five completed titles and count how many return in the top 20. This won’t change live rankings.</p>
  <button class="btn small" disabled={busy} onclick={evaluate}>{busy ? 'Checking…' : 'Run evaluation'}</button>
  <div aria-live="polite">
    {#if runFailed}<p role="alert">Evaluation failed. Try again.</p>{/if}
    {#if trials?.[0]?.[2]}
      {#each trials as [weight, hits, total]}
        <p>Quality weight {weight}{weight === 0.5 ? ' (live)' : ''}: <strong>{hits} of {total} · {Math.round(100 * hits / total)}%</strong></p>
      {/each}
    {:else if trials}<p>No profile has five eligible completed titles yet.</p>{/if}
  </div>
</section>

<style>
  table { width: 100%; border-collapse: collapse; }
  th, td { text-align: right; padding: .5rem .25rem; border-bottom: 1px solid #8884; }
  th:first-child { text-align: left; }
  tbody th { font-weight: normal; }
  h3 { margin-top: 1.5rem; }
  p { margin: .6rem 0; }
</style>
