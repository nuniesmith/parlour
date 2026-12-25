<script lang="ts">
  // Preferences → Playback: audio language, what the player does
  // with intros, recaps and credits (SEG5, D22), and whether the
  // next episode plays after a countdown (SEG6, D23). playback-info
  // hands the player this profile's two Phase 9 choices with every
  // playback. There is no quality or bitrate choice (D46).
  import { session } from '$lib/session.svelte';
  import { updateActiveProfile } from '$lib/preferences';
  import Setting from '$lib/Setting.svelte';

  const SKIPS = [
    ['button', 'Show a Skip button'],
    ['auto', 'Skip automatically'],
    ['off', "Don't offer to skip"],
  ];

  const p = $derived(session.me?.active_profile);
  let error = $state<string | null>(null);

  async function save(body: Record<string, unknown>) {
    const r = await updateActiveProfile(body);
    error = r.error;
    return r.ok;
  }

  async function countdown(event: Event & { currentTarget: HTMLInputElement }) {
    const box = event.currentTarget;
    if (!(await save({ autoplay_next: box.checked }))) box.checked = !box.checked;
  }
</script>

<h2>Playback</h2>
<div class="form">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div>
    <p id="skips">Intros, recaps and credits</p>
    <div class="choices" role="group" aria-labelledby="skips">
      {#each SKIPS as [id, label] (id)}
        <button type="button" aria-pressed={p?.segment_skip === id} onclick={() => save({ segment_skip: id })}
          >{label}</button
        >
      {/each}
    </div>
    <p class="hint">
      Each one is skipped once: go back into it and it plays. Skipping credits that run to the end
      finishes the episode.
    </p>
  </div>
  <div>
    <label class="toggle">
      Play the next episode after a countdown
      <input type="checkbox" role="switch" class="switch" checked={p?.autoplay_next} onchange={countdown} />
    </label>
    <p class="hint">
      It counts down 10 seconds from the credits, or from the end. After three episodes in a row
      with nobody touching anything, it asks if you are still watching.
    </p>
  </div>
  <div>
    <Setting
      label="Audio language"
      saved={p?.audio_lang ?? ''}
      maxlength={8}
      save={(lang) => save(lang ? { audio_lang: lang } : { clear_audio_lang: true })}
    />
    <p class="hint">Such as en. Blank plays the file's default.</p>
  </div>
</div>
