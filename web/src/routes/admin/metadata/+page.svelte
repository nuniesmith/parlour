<script lang="ts">
  // Server → Metadata: items the matcher was not sure about,
  // with its candidates and a manual search.
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import ItemMatch from '$lib/ItemMatch.svelte';
  import type { ReviewItem } from '$lib/types';

  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let review = $state<ReviewItem[]>([]);

  async function loadReview() {
    const { data, error: err } = await api<ReviewItem[]>('/api/v1/admin/metadata/review-queue');
    review = data ?? [];
    if (err) error = err;
  }

  onMount(loadReview);

  function applied(item: ReviewItem) {
    notice = `Match applied to ${item.title}.`;
    void loadReview();
  }
</script>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

<h2>{review.length ? `Needs review (${review.length})` : 'Needs review'}</h2>
{#if review.length === 0}
  <p class="dim">Nothing waiting. The matcher only parks items here when it isn't sure.</p>
{/if}
<p class="dim">
  Was a film or show taken for another one? Open its page and press <strong>Fix match…</strong>
</p>
{#each review as item (item.id)}
  <div class="review-item">
    <h3>{item.year ? `${item.title} (${item.year})` : item.title} <span class="chip">{item.kind}</span></h3>
    <ItemMatch {item} candidates={item.candidates} ask="Search for another…" onapplied={() => applied(item)} />
  </div>
{/each}

<style>
  .review-item {
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 1rem 1.1rem;
    margin-bottom: 1rem;
    background: var(--bg-raise);
  }
  h3 {
    margin: 0;
  }
</style>
