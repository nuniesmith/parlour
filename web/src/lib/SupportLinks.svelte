<script lang="ts">
  // P2.0-3 (D51, D52): where the feed says a listener can support the
  // show. The words are the publisher's, so each link also names the
  // site it opens. Nothing is asked of that site until it is pressed.
  import type { FundingLink } from '$lib/types';

  let { links }: { links: FundingLink[] } = $props();
</script>

{#if links.length}
  <div class="support" data-testid="support-links">
    <p id="support-heading">Support this show</p>
    <ul aria-labelledby="support-heading">
      {#each links as link}
        {@const site = new URL(link.url).host.replace(/^www\./, '')}
        <li>
          <a href={link.url} target="_blank" rel="noopener noreferrer nofollow">{link.text ?? site}</a>
          {#if link.text}<span class="dim">{site}</span>{/if}
        </li>
      {/each}
    </ul>
  </div>
{/if}

<style>
  .support {
    margin: 0.8rem 0;
    max-width: 65ch;
    font-size: 0.95rem;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0 0 0.2rem;
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    padding: 0.15rem 0;
  }
  a {
    color: var(--accent);
    margin-right: 0.4rem;
  }
  .dim {
    font-size: 0.85rem;
  }
</style>
