// Review L10: picture-in-picture for the players, which draw their own
// buttons. The browser's own video controls offer it only in some
// browsers, and the live player has none.

/** Whether this browser can put a video in a floating window. */
export const canPip = typeof document !== 'undefined' && document.pictureInPictureEnabled === true;

/** Put `video` in a floating window, or bring it back. Never rejects:
 *  a browser that refuses (no playback yet, or a policy) leaves it be. */
export function togglePip(video: HTMLVideoElement): void {
  if (document.pictureInPictureElement) void document.exitPictureInPicture().catch(() => {});
  else void video.requestPictureInPicture().catch(() => {});
}
