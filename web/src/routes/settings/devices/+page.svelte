<script lang="ts">
  // Settings → Devices (CL1): the device tokens Parlour's own apps sign
  // in with. They belong to the login, so — like Account — this page
  // needs no active profile. Each token acts as one of the login's
  // profiles. Its value is shown here once, right after it is made, and
  // never again: the server keeps only its hash. Revoking one signs that
  // app out at once.
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { formatDateTime } from '$lib/types';
  import { session } from '$lib/session.svelte';

  interface Device {
    id: string;
    label: string;
    profile_id: string;
    profile_name: string;
    created_at: string;
    last_used_at: string | null;
  }

  let devices = $state<Device[] | null>(null);
  let loadError = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let form = $state({ label: '', profileId: '', password: '', pin: '' });
  let formError = $state<string | null>(null);
  let saving = $state(false);

  // The one-time answer: the new token's value, held in this page's
  // memory only until it is dismissed or the page goes away.
  let fresh = $state<{ label: string; token: string } | null>(null);
  let copied = $state<'yes' | 'failed' | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  const chosen = $derived(session.profiles.find((p) => p.id === form.profileId) ?? null);

  async function load() {
    const { data, error } = await api<Device[]>('/api/v1/auth/devices');
    if (data) {
      devices = data;
      loadError = null;
    } else {
      loadError = error ?? 'Could not load your devices.';
    }
  }

  onMount(() => {
    form.profileId = session.me?.active_profile?.id ?? session.profiles[0]?.id ?? '';
    void load();
    return () => {
      if (copyTimer) clearTimeout(copyTimer);
    };
  });

  async function create(event: SubmitEvent) {
    event.preventDefault();
    formError = null;
    notice = null;
    const label = form.label.trim();
    if (!label) {
      formError = 'Give the device a name.';
      return;
    }
    if (!form.profileId) {
      formError = 'Pick a profile.';
      return;
    }
    saving = true;
    const { status, data, error } = await api<{ token: string; device: Device }>(
      '/api/v1/auth/devices',
      {
        method: 'POST',
        body: JSON.stringify({
          label,
          profile_id: form.profileId,
          password: form.password,
          pin: chosen?.has_pin ? form.pin : undefined,
        }),
      },
    );
    saving = false;
    if (status === 201 && data) {
      fresh = { label: data.device.label, token: data.token };
      copied = null;
      form = { label: '', profileId: form.profileId, password: '', pin: '' };
      await load();
    } else {
      formError = error ?? 'Could not add the device.';
    }
  }

  async function copy() {
    if (!fresh) return;
    try {
      await navigator.clipboard.writeText(fresh.token);
      copied = 'yes';
    } catch {
      // Clipboard needs a secure context; the value is still selectable.
      copied = 'failed';
    }
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => (copied = null), 2000);
  }

  function dismiss() {
    fresh = null;
    copied = null;
  }

  async function revoke(device: Device) {
    notice = null;
    const { status, error } = await api(`/api/v1/auth/devices/${device.id}`, {
      method: 'DELETE',
    });
    if (status === 204 || status === 404) {
      devices = (devices ?? []).filter((d) => d.id !== device.id);
      notice = `${device.label} is signed out.`;
    } else {
      notice = error ?? 'Could not revoke that device.';
    }
  }
</script>

<h2>Devices</h2>
<p class="dim">
  Parlour's apps sign in with a device token. Each one acts as one of your profiles, never as an
  admin, and lasts until you revoke it here, the app signs out, or your password changes.
</p>

{#if fresh}
  <div class="fresh" role="status" data-testid="new-token">
    <p>
      <strong>{fresh.label}</strong> is ready. Enter this token in the app now — it won't be shown
      again.
    </p>
    <div class="token-row">
      <input
        class="token"
        type="text"
        readonly
        value={fresh.token}
        aria-label="New device token"
        onfocus={(e) => e.currentTarget.select()}
      />
      <button class="btn small" onclick={copy}>
        {copied === 'yes' ? 'Copied' : copied === 'failed' ? 'Select and copy' : 'Copy'}
      </button>
    </div>
    <button class="btn small" onclick={dismiss}>Done</button>
  </div>
{/if}

<h3 id="add">Add a device</h3>
<form onsubmit={create} class="form">
  {#if formError}<p class="error" role="alert">{formError}</p>{/if}
  <div class="field">
    <label for="dev-label">Device name</label>
    <input
      id="dev-label"
      type="text"
      bind:value={form.label}
      maxlength="64"
      placeholder="e.g. Phone"
      required
    />
  </div>
  <div class="field">
    <label for="dev-profile">Profile</label>
    <select id="dev-profile" bind:value={form.profileId} required>
      {#each session.profiles as p (p.id)}
        <option value={p.id}>{p.name}</option>
      {/each}
    </select>
  </div>
  {#if chosen?.has_pin}
    <div class="field">
      <label for="dev-pin">{chosen.name}'s PIN</label>
      <input
        id="dev-pin"
        type="password"
        inputmode="numeric"
        autocomplete="off"
        bind:value={form.pin}
        required
      />
    </div>
  {/if}
  <div class="field">
    <label for="dev-account-pw">Your password</label>
    <input
      id="dev-account-pw"
      type="password"
      bind:value={form.password}
      autocomplete="current-password"
      required
    />
  </div>
  <button class="btn primary" type="submit" disabled={saving}>Add device</button>
  <p class="dim">A token outlives this browser session, so adding one asks for your password.</p>
</form>

<h3 id="list">Your devices</h3>
{#if notice}<p class="notice" role="status">{notice}</p>{/if}
{#if loadError}
  <p class="error" role="alert">{loadError}</p>
{:else if devices === null}
  <p class="dim">Loading…</p>
{:else if devices.length === 0}
  <p class="dim">No devices yet.</p>
{:else}
  <ul class="devices">
    {#each devices as d (d.id)}
      <li data-device={d.id}>
        <div>
          <strong>{d.label}</strong>
          <span class="dim">· {d.profile_name}</span>
          <div class="dim small">
            Added {formatDateTime(d.created_at)} · {d.last_used_at
              ? `last used ${formatDateTime(d.last_used_at)}`
              : 'never used'}
          </div>
        </div>
        <button class="btn small danger" onclick={() => revoke(d)}>Revoke</button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .fresh {
    max-width: 34rem;
    border: 1px solid var(--accent);
    border-radius: 0.6rem;
    padding: 0.8rem 1rem;
    margin-bottom: 1.4rem;
    background: var(--bg-raise);
  }
  .fresh p {
    margin-top: 0;
  }
  .token-row {
    display: flex;
    gap: 0.5rem;
    margin-bottom: 0.6rem;
  }
  .token {
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, monospace;
    font-size: 0.85rem;
  }
  .devices {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 0.5rem;
    max-width: 34rem;
  }
  .devices li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.8rem;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.5rem 0.8rem;
  }
  .small {
    font-size: 0.85rem;
  }
</style>
