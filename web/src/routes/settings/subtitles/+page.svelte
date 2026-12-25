<script lang="ts">
  // Preferences → Subtitles: when subtitles turn on, and which
  // language to prefer. Playback-info reads both.
  import { session } from '$lib/session.svelte';
  import { updateActiveProfile } from '$lib/preferences';
  import Setting from '$lib/Setting.svelte';

  const MODES = [
    ['auto', 'Auto'],
    ['always', 'Always on'],
    ['never', 'Never'],
  ];

  const p = $derived(session.me?.active_profile);
  let error = $state<string | null>(null);

  async function save(body: Record<string, unknown>) {
    const r = await updateActiveProfile(body);
    error = r.error;
    return r.ok;
  }
</script>

<h2>Subtitles</h2>
<div class="form">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div>
    <div class="choices" role="group" aria-label="Subtitles">
      {#each MODES as [id, label] (id)}
        <button type="button" aria-pressed={p?.subtitle_mode === id} onclick={() => save({ subtitle_mode: id })}
          >{label}</button
        >
      {/each}
    </div>
    <p class="hint">Auto shows forced subtitles, or those in your language.</p>
  </div>
  <div>
    <Setting
      label="Subtitle language"
      saved={p?.subtitle_lang ?? ''}
      maxlength={8}
      save={(lang) => save(lang ? { subtitle_lang: lang } : { clear_subtitle_lang: true })}
    />
    <p class="hint">Such as en. Blank prefers none.</p>
  </div>
</div>
