<script lang="ts">
  import { onMount, tick } from 'svelte';
  import type { Snapshot } from '@sveltejs/kit';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import '../app.css';
  import { navigateRemote, tv } from '$lib/tv';
  import Sidebar from '$lib/Sidebar.svelte';
  import RequestAlerts from '$lib/RequestAlerts.svelte';
  import Icon from '$lib/Icon.svelte';
  import MusicBar from '$lib/MusicBar.svelte';
  import TvBar from '$lib/TvBar.svelte';
  import { remote } from '$lib/remote.svelte';
  import { music } from '$lib/musicPlayer.svelte';
  import { loadSession, session, signOut } from '$lib/session.svelte';
  import { viewKey } from '$lib/viewKey.svelte';

  let { children } = $props();

  const bare = $derived(
    page.url.pathname === '/login' ||
      page.url.pathname === '/profiles' ||
      page.url.pathname.startsWith('/invite'),
  );

  const ADMIN_TITLES: Record<string, string> = {
    '/admin': 'Dashboard',
    '/admin/general': 'General',
    '/admin/users': 'Users',
    '/admin/library': 'Library',
    '/admin/library/emby-import': 'Emby import',
    '/admin/podcasts': 'Podcasts',
    '/admin/livetv': 'Live TV',
    '/admin/metadata': 'Metadata',
    '/admin/streaming': 'Streaming',
    '/admin/integrations': 'Integrations',
    '/admin/sessions': 'Sessions',
    '/admin/jobs': 'Jobs',
    '/admin/activity': 'Activity',
    '/admin/import-export': 'Import / Export',
  };

  const SETTINGS_TITLES: Record<string, string> = {
    '/settings/display': 'Display',
    '/settings/home': 'Home Screen',
    '/settings/playback': 'Playback',
    '/settings/subtitles': 'Subtitles',
    '/settings/listening': 'Your listening',
    '/settings/profile': 'Profile',
    '/settings/account': 'Account',
    '/settings/devices': 'Devices',
  };

  // Top-bar title. Item and player pages carry their own heading
  // in the page body, so the bar stays quiet there.
  const title = $derived.by(() => {
    const path = page.url.pathname;
    if (path === '/') return 'Home';
    if (path === '/search') return 'Search';
    if (path === '/requests') return 'Requests';
    if (path === '/discover') return 'Discover';
    if (path === '/settings' || path.startsWith('/settings/')) {
      return SETTINGS_TITLES[path] ?? 'Preferences';
    }
    if (path === '/web-settings') return 'Web Settings';
    if (path === '/remote') return remote.tv?.name ?? 'Play on a TV';
    if (path === '/admin' || path.startsWith('/admin/')) {
      // A sub-page (`/admin/livetv/guide`, `/admin/podcasts/{id}`) is
      // titled by its section.
      return ADMIN_TITLES[path] ?? ADMIN_TITLES[path.split('/').slice(0, 3).join('/')] ?? 'Server';
    }
    if (path.startsWith('/library/')) {
      return session.libraries.find((l) => l.id === page.params.id)?.name ?? 'Library';
    }
    return null;
  });

  // Under 1024 px the sidebar is a drawer.
  let drawerOpen = $state(false);
  let menuButton = $state<HTMLButtonElement | null>(null);
  let searchInput = $state<HTMLInputElement | null>(null);
  let canGoBack = $state(false);

  async function openDrawer() {
    drawerOpen = true;
    await tick();
    // On a phone this would raise the keyboard over the menu.
    if (!window.matchMedia('(pointer: coarse)').matches) searchInput?.focus();
  }

  function closeDrawer(restoreFocus = true) {
    if (!drawerOpen) return;
    drawerOpen = false;
    if (restoreFocus) menuButton?.focus();
  }

  // UI9: `/` focuses search from anywhere in the shell — the Search
  // page's own field when on /search, otherwise the sidebar box
  // (opening the drawer first on small screens). Ignored while
  // typing in a field, with a modifier held, or if a page already
  // handled the key.
  function isTyping(target: EventTarget | null): boolean {
    return (
      target instanceof HTMLElement &&
      (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))
    );
  }

  async function focusSearch() {
    const pageField = document.getElementById('q');
    if (page.url.pathname === '/search' && pageField instanceof HTMLInputElement) {
      pageField.focus();
      pageField.select();
      return;
    }
    if (window.matchMedia('(max-width: 1023.98px)').matches) {
      await openDrawer();
    } else {
      searchInput?.focus();
    }
  }

  // Back goes to where one was, but before the page has loaded what was
  // there. So go again as the page grows, until someone moves it (R25-71).
  let stopReturning = () => {};
  export const snapshot: Snapshot<number> = {
    capture: () => window.scrollY,
    restore: (y) => {
      stopReturning();
      const grown = new ResizeObserver(() => {
        window.scrollTo(0, y);
        if (window.scrollY >= Math.floor(y)) stopReturning();
      });
      const enough = setTimeout(() => stopReturning(), 10_000);
      stopReturning = () => {
        grown.disconnect();
        clearTimeout(enough);
      };
      grown.observe(document.body);
    },
  };
  beforeNavigate((nav) => {
    stopReturning();
    // What is played goes to the TV that was chosen (D190), but not what
    // follows in a player that is open here.
    const pressed = nav.type === 'link' || nav.type === 'goto';
    if (!pressed || page.url.pathname.startsWith('/watch/')) return;
    const { to } = nav;
    if (to && remote.opens(to.route.id, to.params?.id, to.url.searchParams)) nav.cancel();
  });

  const following = $derived(page.url.pathname === '/remote' || remote.tv !== null);
  $effect(() => {
    if (following) return remote.follow();
  });

  function onKey(event: KeyboardEvent) {
    stopReturning();
    navigateRemote(event, drawerOpen);
    if (event.key === 'Escape') {
      closeDrawer();
      return;
    }
    if (
      event.key === '/' &&
      !bare &&
      !event.defaultPrevented &&
      !event.isComposing &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !isTyping(event.target)
    ) {
      // Also stops the browser's own quick-find on `/`.
      event.preventDefault();
      void focusSearch();
    }
  }

  afterNavigate((nav) => {
    closeDrawer(false);
    // Only offer Back when this tab has somewhere in-app to go back to.
    if (nav.from) canGoBack = true;
  });

  // Music plays on from page to page, and a TV stays chosen, but not into another profile.
  let listener: string | null = null;
  $effect(() => {
    const now = session.me?.active_profile?.id ?? null;
    if (listener && listener !== now) {
      music.forget();
      remote.forget();
    }
    listener = now;
  });

  let away = $state(false);
  let problem = $state<string | null>(null);

  async function logout() {
    problem = await signOut();
  }

  onMount(async () => {
    document.documentElement.classList.toggle('tv', tv);
    if (bare) return;
    const state = await loadSession();
    if (state === 'anon') await goto('/login');
    else if (state === 'pick-profile') await goto('/profiles');
    away = state === 'away';
  });
</script>

<svelte:window
  onkeydown={onKey}
  onpointerdown={() => stopReturning()}
  onwheel={() => stopReturning()}
/>

{#snippet account()}
  {#if session.me?.active_profile}<a class="action" href="/profiles">Switch</a>{/if}
  {#if session.me}
    <button type="button" class="action" onclick={logout}>Sign out</button>
  {/if}
{/snippet}

{#if bare}
  {@render children()}
{:else}
  <div class="shell">
    <aside id="sidebar" class="sidebar" class:open={drawerOpen}>
      <Sidebar bind:searchInput />
      <div class="account">{@render account()}</div>
    </aside>
    {#if drawerOpen}
      <button
        type="button"
        class="scrim"
        aria-label="Close menu"
        tabindex="-1"
        onclick={() => closeDrawer()}
      ></button>
    {/if}
    <div class="content">
      <header class="topbar">
        <button
          type="button"
          class="icon-btn menu"
          aria-label="Menu"
          aria-controls="sidebar"
          aria-expanded={drawerOpen}
          bind:this={menuButton}
          onclick={() => (drawerOpen ? closeDrawer() : openDrawer())}
        >
          <span class="bars" aria-hidden="true"></span>
        </button>
        {#if canGoBack && page.url.pathname !== '/'}
          <button type="button" class="icon-btn" aria-label="Back" onclick={() => history.back()}>
            <span class="arrow" aria-hidden="true"></span>
          </button>
        {/if}
        {#if title}<h1 class="title">{title}</h1>{/if}
        <div class="who">
          {#if session.me?.active_profile}
            {#if !tv}
              {@const label = remote.tv ? `Remote for ${remote.tv.name}` : 'Play on a TV'}
              <a class="icon-btn screen" class:on={remote.tv} href="/remote" aria-label={label} title={label}>
                <Icon name="screen" />
              </a>
            {/if}
            <a class="chip-profile" href="/settings" title="Preferences">
              <span
                class="avatar"
                style={`background: ${session.me.active_profile.avatar_color ?? '#7c5cbf'}`}
                >{session.me.active_profile.initial}</span
              >
              <span class="who-name">{session.me.active_profile.name}</span>
            </a>
          {/if}
          <span class="actions">{@render account()}</span>
        </div>
      </header>
      <main>
        {#if session.ended}
          <p class="note" role="alert">
            Your sign-in has ended. <a class="btn small" href="/login">Sign in again</a>
          </p>
        {:else if problem}
          <p class="note" role="alert">{problem}</p>
        {/if}
        <!-- A fresh page per path, except where the player carried its
             page along to the next episode (SEG6, `$lib/viewKey`). -->
        {#key viewKey(page.url.pathname)}
          <RequestAlerts />
          {#if away}
            <p class="error" role="alert">Parlour can't be reached.</p>
            <button type="button" class="btn" onclick={() => location.reload()}>Try again</button>
          {:else if page.url.pathname === '/' && !session.me?.active_profile}
            <p class="dim">Loading…</p>
          {:else}
            {@render children()}
          {/if}
        {/key}
      </main>
      {#if !page.url.pathname.startsWith('/watch/')}
        {#if page.url.pathname !== '/remote'}<TvBar />{/if}
        <MusicBar />
      {/if}
    </div>
  </div>
{/if}

<style>
  .shell {
    --sidebar-w: 15.5rem;
    display: grid;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
    min-height: 100vh;
  }
  .sidebar {
    position: sticky;
    top: 0;
    height: 100vh;
    height: 100dvh;
    overflow-y: auto;
    padding: 0.9rem 0.6rem 1.5rem;
    background: var(--bg-raise);
    border-right: 1px solid var(--line);
  }
  .content {
    min-width: 0;
    min-height: 100vh;
    display: flex;
    flex-direction: column;
  }
  .topbar {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    min-height: 3.5rem;
    padding: 0.5rem 1.4rem;
    border-bottom: 1px solid var(--line);
    position: sticky;
    top: 0;
    background: rgba(11, 14, 20, 0.92);
    backdrop-filter: blur(6px);
    z-index: 10;
  }
  .title {
    margin: 0;
    font-size: 1.15rem;
    font-weight: 600;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon-btn {
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    display: grid;
    place-items: center;
    background: none;
    border: 1px solid transparent;
    border-radius: 50%;
    cursor: pointer;
    color: var(--text-dim);
  }
  .icon-btn:hover {
    color: var(--text);
    border-color: var(--line);
  }
  .icon-btn.on {
    color: var(--accent);
  }
  .menu {
    display: none;
  }
  .bars,
  .bars::before,
  .bars::after {
    display: block;
    width: 1.15rem;
    height: 2px;
    background: currentColor;
    border-radius: 1px;
  }
  .bars {
    position: relative;
  }
  .bars::before,
  .bars::after {
    content: '';
    position: absolute;
    left: 0;
  }
  .bars::before {
    top: -6px;
  }
  .bars::after {
    top: 6px;
  }
  .arrow {
    width: 0.65rem;
    height: 0.65rem;
    border-left: 2px solid currentColor;
    border-bottom: 2px solid currentColor;
    transform: translateX(2px) rotate(45deg);
  }
  .who {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 0.9rem;
    flex: none;
  }
  .actions {
    display: contents;
  }
  .account {
    display: none;
    gap: 1.4rem;
    margin-top: 1rem;
    padding: 0.9rem 0.75rem 0;
    border-top: 1px solid var(--line);
  }
  .chip-profile {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
  }
  .avatar {
    width: 1.9rem;
    height: 1.9rem;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: #fff;
    font-size: 0.95rem;
    font-weight: 600;
  }
  .action {
    background: none;
    border: 0;
    padding: 0.3rem 0.1rem;
    cursor: pointer;
    color: var(--text-dim);
    font-size: 0.9rem;
  }
  .action:hover {
    color: var(--text);
  }
  main {
    /* Rows of tiles run past this margin, to the page's edges. */
    --side: 1.4rem;
    flex: 1;
    width: 100%;
    max-width: 1400px;
    margin: 0 auto;
    padding: 1.2rem var(--side) 3rem;
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem 1rem;
    padding: 0.8rem 1rem;
    background: var(--bg-raise);
    border-left: 3px solid var(--accent);
    border-radius: 0.5rem;
  }
  /* UI11: every page starts the same distance below the top bar —
     the first block (and the first block inside a section layout
     such as Server or Preferences) brings no top margin of its own. */
  main > :global(:first-child),
  main > :global(:first-child) > :global(:first-child) {
    margin-top: 0;
  }
  .scrim {
    display: none;
  }

  @media (max-width: 1023.98px) {
    .shell {
      display: block;
    }
    .menu {
      display: grid;
    }
    .sidebar {
      position: fixed;
      inset: 0 auto 0 0;
      width: min(var(--sidebar-w), 86vw);
      z-index: 30;
      transform: translateX(-100%);
      /* Hidden from tab order and assistive tech while closed. */
      visibility: hidden;
      transition:
        transform 160ms ease,
        visibility 0s linear 160ms;
    }
    .sidebar.open {
      transform: none;
      visibility: visible;
      transition: transform 160ms ease;
      box-shadow: 0 0 2.5rem rgba(0, 0, 0, 0.6);
    }
    .scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 20;
      border: 0;
      padding: 0;
      background: rgba(0, 0, 0, 0.55);
      cursor: default;
    }
  }
  @media (max-width: 640px) {
    main {
      --side: 1.1rem;
      padding: 1rem var(--side) 2.4rem;
    }
    .topbar {
      padding: 0.4rem 0.6rem;
      gap: 0.3rem;
    }
    .who {
      gap: 0.7rem;
    }
    .who-name,
    .actions {
      display: none;
    }
    .account {
      display: flex;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .sidebar,
    .sidebar.open {
      transition: none;
    }
  }
</style>
