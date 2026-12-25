<script lang="ts">
  // Preferences → Profile: the active profile's name, avatar
  // colour and PIN. Adding or deleting profiles stays on the
  // Who's watching screen.
  import { session } from '$lib/session.svelte';
  import { PROFILE_COLORS, updateActiveProfile } from '$lib/preferences';
  import Setting from '$lib/Setting.svelte';

  const p = $derived(session.me?.active_profile);
  let error = $state<string | null>(null);

  async function save(body: Record<string, unknown>) {
    const r = await updateActiveProfile(body);
    error = r.error;
    return r.ok;
  }
</script>

<h2>Profile</h2>
<div class="form">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <Setting label="Profile name" saved={p?.name} maxlength={40} required save={(name) => save({ name })} />
  <div class="colors" role="group" aria-label="Colour">
    {#each PROFILE_COLORS as [c, name] (c)}
      <button
        type="button"
        class="swatch"
        style={`background: ${c}`}
        aria-label={name}
        aria-pressed={p?.avatar_color === c}
        onclick={() => save({ avatar_color: c })}
      ></button>
    {/each}
  </div>
  <div>
    <Setting label={p?.has_pin ? 'New PIN' : 'PIN (optional)'} pin save={(pin) => save({ pin })} />
    {#if p?.has_pin}
      <p><button class="btn small danger" type="button" onclick={() => save({ clear_pin: true })}>Remove the PIN</button></p>
    {/if}
  </div>
</div>

<p class="dim">
  To add or delete profiles, use <a class="link" href="/profiles">Who's watching → Manage profiles</a>.
</p>

<style>
  .link {
    color: var(--accent);
  }
  .colors {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .swatch {
    width: 2.4rem;
    height: 2.4rem;
    border-radius: 50%;
    border: 3px solid transparent;
    cursor: pointer;
  }
  .swatch[aria-pressed='true'] {
    border-color: #fff;
  }
</style>
