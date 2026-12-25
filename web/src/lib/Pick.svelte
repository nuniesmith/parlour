<script lang="ts">
  // A list's filter as a drop-down. Like the apps' it is named by what it filters
  // until something is chosen, and amber from then on (D168).
  let {
    value = $bindable(),
    name,
    all,
    options,
    onchange,
  }: {
    value: string;
    /** "Genre" */
    name: string;
    /** What takes the filter away: "All genres". */
    all: string;
    /** Each a value, or a value and what to call it. */
    options: (string | [string, string])[];
    onchange?: () => void;
  } = $props();
</script>

{#if options.length}
  <select class="pick" class:on={value !== ''} aria-label={name} bind:value {onchange}>
    <option value="">{value === '' ? name : all}</option>
    {#each options as o (o)}
      {@const [id, label] = typeof o === 'string' ? [o, o] : o}
      <option value={id}>{label}</option>
    {/each}
  </select>
{/if}
