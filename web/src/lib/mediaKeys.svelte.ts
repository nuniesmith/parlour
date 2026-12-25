// Who the media keys and the lock screen belong to: the player that last
// started. A paused book's page and the music bar can both be open, and
// only one of them may answer a key.

const ACTIONS: MediaSessionAction[] = [
  'play',
  'pause',
  'seekbackward',
  'seekforward',
  'seekto',
  'previoustrack',
  'nexttrack',
];

const held = $state<{ by: symbol | null }>({ by: null });

function clear() {
  if (!('mediaSession' in navigator)) return;
  const media = navigator.mediaSession;
  for (const action of ACTIONS) media.setActionHandler(action, null);
  media.metadata = null;
  media.playbackState = 'none';
}

export function takeMediaKeys(who: symbol): void {
  if (held.by === who) return;
  clear();
  held.by = who;
}

export const hasMediaKeys = (who: symbol): boolean => held.by === who;

export function dropMediaKeys(who: symbol): void {
  if (held.by !== who) return;
  held.by = null;
  clear();
}
