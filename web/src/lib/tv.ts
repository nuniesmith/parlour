// TV browsers don't consistently identify themselves. Bookmark /?tv=1.
function enabled() {
  const flag = new URLSearchParams(location.search).get('tv');
  try {
    if (flag === '1' || flag === '0') localStorage.setItem('parlour.tv', flag);
    return localStorage.getItem('parlour.tv') === '1';
  } catch {
    return flag === '1';
  }
}

export const tv = enabled();

export function navigateRemote(event: KeyboardEvent, drawer: boolean) {
  const { key } = event;
  if (!tv || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey ||
      event.shiftKey || event.isComposing || !/^Arrow(Left|Right|Up|Down)$/.test(key)) return;
  const current = document.activeElement;
  const horizontal = key === 'ArrowLeft' || key === 'ArrowRight';
  if (document.fullscreenElement || current?.matches('textarea,[contenteditable=true]') ||
      (horizontal && current?.matches('input,video,select,[role=slider]'))) return;

  const root = document.querySelector('dialog[open],[aria-modal=true]') ??
    (drawer ? document.querySelector('#sidebar') : document.body);
  if (!root) return;
  const from = current && current !== document.body && root.contains(current)
    ? current.getBoundingClientRect() : null;
  const sign = key === 'ArrowLeft' || key === 'ArrowUp' ? -1 : 1;
  let best: HTMLElement | undefined;
  let score = Infinity;
  for (const item of root.querySelectorAll<HTMLElement>('a[href],button,input,select,textarea,video[controls],summary,[tabindex]')) {
    if (item === current || item.tabIndex < 0 || item.matches(':disabled') ||
        item.closest('[inert],[aria-hidden=true]')) continue;
    const rect = item.getBoundingClientRect();
    if (!rect.width || !rect.height || getComputedStyle(item).visibility !== 'visible') continue;
    // A scrolled shelf can come back into view. A closed drawer cannot.
    if (!drawer && item.closest('#sidebar')?.getBoundingClientRect().right === 0) continue;
    if (!from) {
      if (rect.bottom <= 0 || rect.top >= innerHeight || rect.right <= 0 || rect.left >= innerWidth) continue;
      best = item;
      break;
    }
    const dx = rect.left + rect.width / 2 - from.left - from.width / 2;
    const dy = rect.top + rect.height / 2 - from.top - from.height / 2;
    const forward = sign * (horizontal ? dx : dy);
    if (forward <= 1) continue;
    // Prefer a neighbour in the same row/column over a closer diagonal.
    const across = horizontal ? Math.max(rect.top - from.bottom, from.top - rect.bottom, 0)
      : Math.max(rect.left - from.right, from.left - rect.right, 0);
    const distance = forward + 4 * across + Math.abs(horizontal ? dy : dx) / 2;
    if (distance < score) {
      score = distance;
      best = item;
    }
  }
  if (!best) return;
  event.preventDefault();
  best.focus({ preventScroll: true });
  best.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}
