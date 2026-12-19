<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  type Saved = { service: string; endpoint: string; root_path: string; quality_id: number };
  type Options = { version: string; roots?: string[]; profiles?: { id: number; name: string }[] };
  const base = '/api/v1/admin/integrations';
  const services = ['Radarr', 'Sonarr', 'qBittorrent', 'Prowlarr'];
  let saved = $state<Saved[]>([]);
  let service = $state('radarr');
  let current = $derived(saved.find(s => s.service === service));
  let endpoint = $state(''), username = $state(''), secret = $state('');
  let root = $state(''), quality = $state(0);
  let options = $state<Options | null>(null);
  let message = $state(''), error = $state(''), busy = $state(false);
  function select(id: string) {
    service = id;
    endpoint = current?.endpoint ?? '';
    username = secret = message = error = '';
    options = null;
  }
  onMount(() => { void run('load'); });
  async function run(action: 'load' | 'test' | 'save' | 'check' | 'remove') {
    busy = true;
    error = message = '';
    try {
      if (action === 'load') {
        const result = await api<Saved[]>(base);
        if (!result.data) { error = result.error ?? 'Could not load connections.'; return; }
        saved = result.data;
        select(service);
        return;
      }
      const method = { test: 'POST', save: 'PUT', check: 'GET', remove: 'DELETE' }[action];
      const body = JSON.stringify({ endpoint, username, secret, root_path: root, quality_id: quality });
      const result = await api<Options>(`${base}/${service}${action === 'test' ? '/test' : ''}`,
        { method, body: action === 'test' || action === 'save' ? body : undefined });
      if (result.error) { error = result.error; return; }
      if (result.data) {
        message = `Connected · ${result.data.version}`;
        if (action === 'test') {
          options = result.data;
          root = options.roots?.find(r => r === current?.root_path) ?? options.roots?.[0] ?? '';
          quality = options.profiles?.find(p => p.id === current?.quality_id)?.id ?? options.profiles?.[0]?.id ?? 0;
        }
      } else {
        saved = saved.filter(s => s.service !== service);
        if (action === 'save') saved.push({ service, endpoint, root_path: root, quality_id: quality });
        select(service);
        message = action === 'save' ? 'Connection saved.' : 'Connection removed.';
      }
    } catch { error = 'Could not reach Parlour.'; } finally { busy = false; }
  }
</script>

<section>
  <h2>Connections</h2>
  <p class="dim">Choose where to send requests. Prowlarr and qBittorrent only report connection health.</p>
  <fieldset disabled={busy}>
    <label>Service<select value={service} onchange={e => select(e.currentTarget.value)}>
      {#each services as name}<option value={name.toLowerCase()}>{name}</option>{/each}
    </select></label>
    {#if current}
      <p>Saved: {current.endpoint} {current.root_path || ''}</p>
      <button class="btn small" onclick={() => run('check')}>Check saved connection</button>
      <button class="btn small" onclick={() => { if (confirm('Remove this connection?')) void run('remove'); }}>Remove</button>
    {/if}
    <label>Server address<input type="url" placeholder="https://media.example.org" bind:value={endpoint} oninput={() => options = null} /></label>
    {#if service === 'qbittorrent'}<label>Username<input bind:value={username} oninput={() => options = null} /></label>{/if}
    <label>{service === 'qbittorrent' ? 'Password' : 'API key'}<input type="password" autocomplete="new-password" bind:value={secret} oninput={() => options = null} /></label>
    <button class="btn" disabled={!endpoint || !secret} onclick={() => run('test')}>Test connection</button>
    {#if options?.roots && options.profiles}
      <label>Root folder<select bind:value={root}>{#each options.roots as r}<option>{r}</option>{/each}</select></label>
      <label>Quality profile<select bind:value={quality}>{#each options.profiles as p}<option value={p.id}>{p.name}</option>{/each}</select></label>
      {#if !root || !quality}<p>Configure a root folder and quality profile on the service first.</p>{/if}
    {/if}
    {#if options}<button class="btn primary" disabled={!!options.roots && (!root || !quality)} onclick={() => run('save')}>Save connection</button>{/if}
  </fieldset>
  <p role="status">{busy ? 'Working…' : message}</p>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>
<style>
  section { max-width: 36rem; }
  fieldset { border: none; margin: 0; padding: 0; min-width: 0; }
  label { display: grid; gap: .4rem; margin: 1rem 0; }
  input, select { width: 100%; min-width: 0; padding: .65rem; background: var(--bg-raise); color: inherit; border: 1px solid #8886; border-radius: .5rem; }
  button { margin: 0 .5rem .5rem 0; }
  p { overflow-wrap: anywhere; }
</style>
