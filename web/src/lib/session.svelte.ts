// Session store: who is signed in, their profiles, the active
// profile, and the libraries that profile can see. Loaded once
// by the app shell; pages read from here instead of refetching.

import { goto } from '$app/navigation';
import { api, askAs, onSignedOut } from './api';
import type { Library, Me, Profile } from './types';

export type Signal = 'up' | 'down' | 'not_interested';
export const session = $state<{
  feedback: Record<string, Signal>;
  saving: Record<string, boolean>;
  me: Me | null;
  profiles: Profile[];
  libraries: Library[];
  loaded: boolean;
  /** The sign-in ended while a page was open. */
  ended: boolean;
}>({
  feedback: {},
  saving: {},
  me: null,
  profiles: [],
  libraries: [],
  loaded: false,
  ended: false,
});
onSignedOut(() => (session.ended = true));

export type SessionState = 'anon' | 'away' | 'pick-profile' | 'ready';

export async function loadSession(): Promise<SessionState> {
  const mine = await api<Me>('/api/v1/auth/me');
  // Only the server can say that nobody is signed in.
  if (!mine.data && mine.status !== 401) return 'away';
  session.ended = false;
  session.feedback = {};
  session.saving = {};
  askAs(mine.data?.active_profile?.id ?? null);
  if (!mine.data) {
    session.me = null;
    session.profiles = [];
    session.libraries = [];
    session.loaded = true;
    return 'anon';
  }
  session.me = mine.data;
  const [profiles, libraries, feedback] = await Promise.all([
    api<Profile[]>('/api/v1/profiles'),
    mine.data.active_profile ? api<Library[]>('/api/v1/libraries') : null,
    mine.data.active_profile ? api<Record<string, Signal>>('/api/v1/feedback') : null,
  ]);
  if (session.me?.active_profile?.id === mine.data.active_profile?.id) {
    session.feedback = feedback?.data ?? {};
    session.libraries = libraries?.data ?? [];
  }
  session.profiles = profiles.data ?? [];
  session.loaded = true;
  return session.me.active_profile ? 'ready' : 'pick-profile';
}

export async function selectProfile(
  id: string,
  pin?: string,
): Promise<{ ok: boolean; error: string | null }> {
  const { status, error } = await api(`/api/v1/profiles/${id}/select`, {
    method: 'POST',
    body: JSON.stringify({ pin }),
  });
  if (status !== 200) return { ok: false, error: error ?? 'Could not select that profile.' };
  await loadSession();
  return { ok: true, error: null };
}

/** Signs out and goes to the sign-in page, or says why it couldn't. */
export async function signOut(): Promise<string | null> {
  const { status, error } = await api('/api/v1/auth/logout', { method: 'POST' });
  if (status !== 200 && status !== 401) return `You are still signed in. ${error ?? ''}`;
  askAs(null);
  session.ended = false;
  session.feedback = {};
  session.me = null;
  session.profiles = [];
  session.libraries = [];
  await goto('/login');
  return null;
}
