<script lang="ts">
  import { ICONS, type IconName } from './icons';

  let { name }: { name: IconName } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true"><path d={ICONS[name]} /></svg>

<style>
  svg {
    flex: none;
    width: 1.35em;
    height: 1.35em;
    stroke: currentColor;
    stroke-width: 1.8;
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
