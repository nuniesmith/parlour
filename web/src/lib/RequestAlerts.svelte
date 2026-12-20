<script lang="ts">
  import { api } from './api';
  import { session } from './session.svelte';
  type Alert = { id: string; title: string; season: number };
  const path = '/api/v1/requests/notifications';
  let alerts = $state<Alert[]>([]);
  let failed = $state(false);
  let generation = 0;
  $effect(() => {
    alerts = [];
    failed = false;
    if (!session.me?.active_profile?.id) return;
    async function load() {
      const current = ++generation;
      const result = await api<Alert[]>(path).catch(() => null);
      if (current === generation && result?.data) alerts = result.data;
    }
    void load();
    const timer = setInterval(load, 60000);
    return () => { generation++; clearInterval(timer); };
  });
  async function dismiss() {
    const current = ++generation;
    const response = await api(path, {method:'DELETE', body:JSON.stringify(alerts.map(a => a.id))}).catch(() => null);
    if (current !== generation) return;
    failed = response?.status !== 204;
    if (!failed) alerts = [];
  }
</script>
{#if alerts.length}
  <aside role="status">
    <a href="/requests">Available: {alerts.map(a => a.title + (a.season ? ` · Season ${a.season}` : '')).join(', ')}</a>
    <button class="btn small" onclick={dismiss}>Dismiss</button>
    {#if failed}Could not dismiss. Try again.{/if}
  </aside>
{/if}
<style>
  aside { display:flex; align-items:center; justify-content:space-between; gap:1rem; padding:.8rem 1rem; background:var(--bg-raise); border-left:3px solid var(--accent); border-radius:.5rem; margin-bottom:1rem; }
  a { color:inherit; overflow-wrap:anywhere; }
</style>
