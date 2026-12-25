<script lang="ts">
  // A text setting, saved with its own button, as in the apps (D168).
  let {
    label,
    saved = '',
    maxlength,
    required = false,
    pin = false,
    save,
  }: {
    label: string;
    saved?: string;
    maxlength?: number;
    required?: boolean;
    /** Typed unseen, and never shown again. */
    pin?: boolean;
    /** Whether it was saved. */
    save: (value: string) => Promise<boolean>;
  } = $props();

  const id = $props.id();
  let typed = $derived(saved);
  const value = $derived(typed.trim());
  const ready = $derived(value !== saved && !(required && !value));

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (ready && (await save(value))) typed = saved;
  }
</script>

<form onsubmit={submit}>
  <label for={id}>{label}</label>
  <input
    {id}
    class="find"
    type={pin ? 'password' : 'text'}
    inputmode={pin ? 'numeric' : undefined}
    autocomplete="off"
    {maxlength}
    bind:value={typed}
  />
  <button class="btn small" disabled={!ready} aria-label={`Save ${label.toLowerCase()}`}>Save</button>
</form>

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.3rem 0.6rem;
    align-items: center;
  }
  input {
    width: 100%;
  }
  label {
    grid-column: 1 / -1;
    color: var(--text-dim);
    font-size: 0.85rem;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
