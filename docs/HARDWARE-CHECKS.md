# Playback hardware checks

All physical runs are pending. Use a test deployment containing the change.
Record date, build, device, OS, browser or driver, test title and result for
each run. Share timings and errors without signed URLs or credentials.

## Ember TV · T16

- [ ] In the built-in browser bookmark the server address ending in `/?tv=1`.
  Use only the remote. Sign in, pick a profile, cross a shelf beyond the
  screen edge, go back left, switch rows, search and open a title. Check
  focus stays visible and text is readable from the couch. Reload to check
  persistence. Open `/?tv=0` to turn it off.
- [ ] Play a known multi-quality AVC HLS conversion for 20 minutes. Record
  time to picture, stalls, audio sync, quality changes and any tab reload.
  Pause, seek both ways, change subtitles, enter and exit fullscreen and
  return to browsing. Native fullscreen excludes the web preview strip.
- [ ] If browser inspection is available, check the playing video's
  `currentSrc`: a `blob:` source with hls.js fetching playlist segments
  indicates Media Source Extensions (MSE). A native playlist URL or direct
  file alone does not establish MSE support. Record **usable**, **failed**
  or **unconfirmed** for MSE/hls.js separately from native playback. Use
  that result to decide whether to bring forward the native TV app.

## GeForce first, then Intel and AMD · T1, T26, T3, T11

- [ ] Record GPU model, driver, FFmpeg version and the admin transcoding
  screen's one-second encode result. Check NVENC on GeForce, QSV and
  VA-API separately on Intel, VA-API on AMD. Missing or failed is not a pass.
- [ ] Force conversion of a high-resolution source. Confirm the active
  encoder and GPU load, not just successful playback. Record decode path,
  output sizes, speed relative to real time and any software fallback.
  Repeat with HDR to SDR and check highlights, colour and subtitle placement.
- [ ] On an isolated test host request the full ladder, switch quality,
  seek and check sync. Count encoder sessions per rung. Add concurrent
  conversions up to the configured budget and check what the next viewer
  receives. Record measured capacity separately from the driver limit;
  leave an unobserved limit unknown. Stop playback and check sessions drain.

## Parked truck · T7

- [ ] Use the web client over the public route on cellular or a hotspot.
  Start an uncached conversion, then replay warm. Measure Play to first
  picture (cold under 5 s, warm about 1 s). Leave quality on automatic.
- [ ] Note initial quality, time to a higher rung, stalls and recovery as
  bandwidth improves. Compare with the matching playback QoE rows.
