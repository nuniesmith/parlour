// The film and Live TV players take keys from the whole page (R25-74).

/** Whether a key is the player's. A shortcut of the browser's own isn't, nor
 *  is typing, nor Space on a focused button, which presses it. */
export function isPlayerKey(event: KeyboardEvent): boolean {
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  const on = event.target;
  if (!(on instanceof HTMLElement)) return true;
  if (on.isContentEditable || (on.matches('input, textarea, select') && !on.closest('.player-wrap'))) return false;
  return event.code !== 'Space' || !on.closest('button');
}

/** A click on one of the player's buttons leaves the focus where it is, so
 *  that Space pauses after a click on Full screen. */
export function keepFocus(event: MouseEvent) {
  if (event.target instanceof Element && event.target.closest('.player-wrap button')) event.preventDefault();
}
