<script lang="ts">
  import ListTile from './ListTile.svelte';
  import { artistNames, type Album } from './music';
  import { posterUrl } from './types';

  let { albums, years = false }: { albums: Album[]; years?: boolean } = $props();
</script>

<div class="grid">
  {#each albums as a (a.id)}
    <ListTile
      href={`/album/${a.id}`}
      name={a.title}
      sub={years ? String(a.year ?? '') : artistNames(a.artists)}
      covers={a.has_cover ? [posterUrl(a.id)] : []}
    />
  {/each}
</div>
