<script lang="ts">
  // Sidebar navigation tree (UI1, D13): brand, search box, then
  // collapsible sections — Libraries, Live TV (LTV7: for a profile
  // with a grant to a Live TV library), Web Settings, "<profile>
  // Preferences", and Server (admins only). The Server entries
  // are pages under /admin (UI6); the Preferences entries are
  // pages under /settings (UI7).
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Icon from '$lib/Icon.svelte';
  import type { IconName } from '$lib/icons';
  import { kindLook } from '$lib/libraryKinds';
  import { loadRecent, recent, recordSearch } from '$lib/recentSearches.svelte';
  import { session } from '$lib/session.svelte';

  interface NavItem {
    href: string;
    label: string;
    icon: IconName;
    active: boolean;
  }
  interface NavSection {
    id: string;
    title: string;
    items: NavItem[];
    empty?: string;
  }

  let { searchInput = $bindable(null) }: { searchInput?: HTMLInputElement | null } = $props();

  const STORAGE_KEY = 'parlour.sidebar.collapsed';

  function readCollapsed(): string[] {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed.filter((x) => typeof x === 'string') : [];
    } catch {
      return [];
    }
  }

  let collapsed = $state<string[]>(readCollapsed());

  function toggle(id: string) {
    collapsed = collapsed.includes(id) ? collapsed.filter((x) => x !== id) : [...collapsed, id];
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(collapsed));
    } catch {
      // Private mode / blocked storage: the choice just won't persist.
    }
  }

  const path = $derived(page.url.pathname);

  function navItem(href: string, label: string, icon: IconName): NavItem {
    return { href, label, icon, active: path === href };
  }

  // Server pages: Dashboard is exactly /admin; every other
  // entry also owns the pages beneath it (Library → Emby import).
  function adminItem(href: string, label: string, icon: IconName): NavItem {
    const active = href === '/admin' ? path === '/admin' : path === href || path.startsWith(`${href}/`);
    return { href, label, icon, active };
  }

  // LTV7: Live TV libraries have their own section — Channels and Guide
  // — rather than a library page. With several, each gets its pair.
  const liveLibraries = $derived(session.libraries.filter((lib) => lib.kind === 'livetv'));
  const libraryParam = $derived(page.url.searchParams.get('library'));

  function liveItems(): NavItem[] {
    const several = liveLibraries.length > 1;
    return liveLibraries.flatMap((lib, i) => {
      // The page's own library, or the first when the URL names none.
      const mine = libraryParam === lib.id || (!libraryParam && i === 0);
      const q = several ? `?library=${lib.id}` : '';
      return [
        {
          href: `/livetv${q}`,
          label: several ? lib.name : 'Channels',
          icon: 'signal',
          active: path === '/livetv' && mine,
        },
        {
          href: `/livetv/guide${q}`,
          label: several ? `${lib.name} · Guide` : 'Guide',
          icon: 'guide',
          active: path === '/livetv/guide' && mine,
        },
      ];
    });
  }

  // LTV10: radio libraries have a section of their own too — their
  // stations — and leave Libraries, as Live TV's do.
  const radioLibraries = $derived(session.libraries.filter((lib) => lib.kind === 'radio'));

  function radioItems(): NavItem[] {
    const several = radioLibraries.length > 1;
    return radioLibraries.map((lib, i) => {
      const mine = libraryParam === lib.id || (!libraryParam && i === 0);
      return {
        href: `/radio${several ? `?library=${lib.id}` : ''}`,
        label: several ? lib.name : 'Stations',
        icon: 'radio',
        active: path === '/radio' && mine,
      };
    });
  }

  const sections = $derived.by((): NavSection[] => {
    const out: NavSection[] = [
      {
        id: 'libraries',
        title: 'Libraries',
        items: session.libraries
          .filter((lib) => lib.kind !== 'livetv' && lib.kind !== 'radio')
          .map((lib) => ({
            href: `/library/${lib.id}`,
            label: lib.name,
            icon: kindLook(lib.kind).icon,
            active: path === `/library/${lib.id}`,
          })),
        empty: session.loaded ? 'No libraries yet.' : undefined,
      },
    ];
    if (liveLibraries.length > 0) {
      out.push({ id: 'livetv', title: 'Live TV', items: liveItems() });
    }
    if (radioLibraries.length > 0) {
      out.push({ id: 'radio', title: 'Radio', items: radioItems() });
    }
    out.push(
      {
        id: 'web',
        title: 'Web Settings',
        items: [
          navItem('/web-settings', 'Keyboard', 'keyboard'),
        ],
      },
    );
    const profile = session.me?.active_profile;
    if (profile) {
      out.push({
        id: 'preferences',
        title: `${profile.name} Preferences`,
        items: [
          navItem('/settings/display', 'Display', 'tv'),
          navItem('/settings/home', 'Home Screen', 'home'),
          navItem('/settings/playback', 'Playback', 'play'),
          navItem('/settings/subtitles', 'Subtitles', 'captions'),
          navItem('/settings/listening', 'Your listening', 'chart'),
          navItem('/settings/profile', 'Profile', 'person'),
          navItem('/settings/account', 'Account', 'key'),
          navItem('/settings/devices', 'Devices', 'phone'),
        ],
      });
    }
    if (session.me?.user.is_admin) {
      out.push({
        id: 'server',
        title: 'Server',
        items: [
          adminItem('/admin', 'Dashboard', 'dashboard'),
          adminItem('/admin/general', 'General', 'settings'),
          adminItem('/admin/users', 'Users', 'people'),
          adminItem('/admin/library', 'Library', 'folder'),
          adminItem('/admin/podcasts', 'Podcasts', 'microphone'),
          adminItem('/admin/livetv', 'Live TV', 'tv'),
          adminItem('/admin/streaming', 'Streaming', 'signal'),
          adminItem('/admin/integrations', 'Integrations', 'link'),
          adminItem('/admin/metadata', 'Metadata', 'tag'),
          adminItem('/admin/sessions', 'Sessions', 'play'),
          adminItem('/admin/jobs', 'Jobs', 'clock'),
          adminItem('/admin/activity', 'Activity', 'chart'),
          adminItem('/admin/import-export', 'Import / Export', 'swap'),
        ],
      });
    }
    return out.filter((section) => section.id !== 'libraries' || section.items.length || !session.libraries.length);
  });

  let q = $state('');

  function submitSearch(event: SubmitEvent) {
    event.preventDefault();
    const query = q.trim();
    q = '';
    // UI9: a submitted search is a committed one — remember it.
    void recordSearch(query);
    void goto(query ? `/search?q=${encodeURIComponent(query)}` : '/search');
  }

  // Offer the profile's recent searches as suggestions; refreshed
  // each time the box gains focus (`/` or a click), so another
  // device's searches show up too.
  // Also load once the active profile is known (or changes), so a
  // `/` pressed while the page is still loading isn't left empty.
  $effect(() => {
    if (session.me?.active_profile?.id) void loadRecent();
  });
  const suggestions = $derived(
    recent.profileId === (session.me?.active_profile?.id ?? null) ? recent.items : [],
  );
</script>

<a class="brand" href="/">
  <img src="/favicon-32.png" alt="" width="28" height="28" />
  <span>Parlour</span>
</a>

<form class="search" role="search" onsubmit={submitSearch}>
  <label class="sr-only" for="sidebar-search">Search titles and people</label>
  <input
    id="sidebar-search"
    type="search"
    placeholder="Search (press /)"
    autocomplete="off"
    aria-keyshortcuts="/"
    list="sidebar-recent-searches"
    bind:value={q}
    bind:this={searchInput}
    onfocus={() => void loadRecent()}
  />
  <datalist id="sidebar-recent-searches">
    {#each suggestions as s (s.id)}
      <option value={s.query}></option>
    {/each}
  </datalist>
</form>

{#snippet entry(item: NavItem)}
  <a class="item" href={item.href} aria-current={item.active ? 'page' : undefined}>
    <Icon name={item.icon} /><span class="label">{item.label}</span>
  </a>
{/snippet}

<nav aria-label="Main">
  {#each [navItem('/', 'Home', 'home'), navItem('/discover', 'Discover', 'compass'), navItem('/requests', 'Requests', 'inbox')] as item}
    {@render entry(item)}
  {/each}

  {#each sections as section (section.id)}
    {@const open = !collapsed.includes(section.id)}
    <section>
      <button
        type="button"
        class="section-toggle"
        aria-expanded={open}
        aria-controls={`nav-${section.id}`}
        onclick={() => toggle(section.id)}
      >
        <span class="section-title">{section.title}</span>
        <span class="chevron" aria-hidden="true"></span>
      </button>
      <ul id={`nav-${section.id}`} hidden={!open}>
        {#each section.items as item (item.href)}
          <li>{@render entry(item)}</li>
        {:else}
          {#if section.empty}<li class="empty">{section.empty}</li>{/if}
        {/each}
      </ul>
    </section>
  {/each}
</nav>

<style>
  .brand {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.2rem 0.6rem 0.9rem;
    font-size: 1.3rem;
    font-weight: 700;
    color: var(--accent);
    letter-spacing: 0.02em;
  }
  .brand img {
    border-radius: 6px;
  }
  .search {
    padding: 0 0.3rem 0.8rem;
  }
  .search input {
    width: 100%;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.55rem 0.8rem;
  }
  .search input::placeholder {
    color: var(--text-dim);
  }
  nav {
    display: grid;
    gap: 0.15rem;
  }
  section {
    margin-top: 0.7rem;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.15rem;
  }
  ul[hidden] {
    display: none;
  }
  .section-toggle {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    background: none;
    border: 0;
    border-radius: 0.5rem;
    padding: 0.5rem 0.75rem;
    cursor: pointer;
    color: var(--text-dim);
    font-size: 0.78rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    text-align: left;
  }
  .section-toggle:hover {
    color: var(--text);
  }
  .section-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chevron {
    flex: none;
    width: 0.5rem;
    height: 0.5rem;
    border-right: 2px solid currentColor;
    border-bottom: 2px solid currentColor;
    transform: rotate(45deg);
    transition: transform 120ms ease;
    margin-right: 0.2rem;
  }
  .section-toggle[aria-expanded='false'] .chevron {
    transform: rotate(-45deg);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-height: 2.5rem;
    padding: 0.4rem 0.9rem;
    border-radius: 999px;
    color: var(--text-dim);
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item:hover {
    color: var(--text);
    background: var(--bg-card);
  }
  .item[aria-current='page'] {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .empty {
    padding: 0.4rem 0.9rem;
    color: var(--text-dim);
    font-size: 0.9rem;
  }
  @media (prefers-reduced-motion: reduce) {
    .chevron {
      transition: none;
    }
  }
</style>
