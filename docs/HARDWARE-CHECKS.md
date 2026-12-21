# Private and hardware checks

This file records checks on real machines: the private route, the
providers Parlour calls, the encoders in Sullivan's image, and devices.
Automated fixtures are in [FLOW-TESTS](FLOW-TESTS.md) and never count as
evidence here. A check stays **untested** until a dated result below
shows it ran. Missing or failed hardware is not a pass. R21-11 closes
only with evidence for each row or the owner's written deferral of it.

Collect evidence with `scripts/private-checks.sh` from a machine on the
tailnet. It sends only GET requests and prints Markdown without
credentials, signed links, command lines or file paths. Set
`PARLOUR_SESSION` to an admin's `parlour_session` cookie value from your
secret store; never paste it into a thread. Paste the output under
**Results** with the date, the build (Server → About, or the image
digest) and what you did.

| Mode | When | Shows |
|---|---|---|
| no option | Any time | Route and headers, the encoders' last test, Now Playing, cache, off-peak jobs, recent playback quality |
| `--providers` | With approval to call TMDB and the saved request connections | Whether each one answers |
| `--sample N` | While a forced conversion plays | Backend, fallback and speed every 10 s for N minutes |
| `--outside` | With Tailscale off | Whether the server answers off the tailnet; it must not |

## Status

| Check | Host | Status | Evidence |
|---|---|---|---|
| Private route over Tailscale through Princess | Sullivan | Untested | |
| No answer off the tailnet | Sullivan | Untested | |
| Sessions show the client's own address | Sullivan | Untested | |
| TMDB answers from the server | Sullivan | Untested | |
| Saved request connections answer | Sullivan | Untested | |
| NVENC (GeForce) | | Untested | |
| VA-API (Intel) | | Untested | |
| QSV (Intel, Tiger Lake or newer) | | Untested | |
| VA-API (AMD) | | Untested | |
| Fallback to the next backend | | Untested | |
| Off-peak conversion reused during playback | Sullivan | Untested | |

## Private route and providers · R21-11

- [ ] On a tailnet device run the script with no option. The address must
  be a tailnet one (100.64.0.0/10 or fd7a:115c:a1e0::/48) and `/healthz`
  must answer 200.
- [ ] Disconnect Tailscale on the same device, or use a phone on cellular
  without it, and run `--outside`. It must report **no answer**.
- [ ] Play something over Tailscale and check its card under Server →
  Sessions. It shows your device's address, not Princess's, with no "as
  reported by proxy" note. Otherwise `PARLOUR_TRUSTED_PROXIES` is wrong
  ([CUTOVER](CUTOVER.md) step 1).
- [ ] With approval, run `--providers`. Each configured provider must
  answer. Record any that is not configured as untested.

## Encoders, one host at a time · R21-11, T1, T26, T27, T3, T11

Check NVENC on the GeForce first (D48), then QSV and VA-API separately on
Intel, then VA-API on AMD. For each host, record:

- **Host and driver:** the card and driver from the script's encoder
  table, and FFmpeg's version. Press **Test again** on Server → Streaming
  first if the card or driver changed since the server started.
- **Selected backend:** the script's "Selected for new conversions" line.
- **Actual playback:** play a high-resolution source the client cannot
  play directly, such as HEVC in a browser without HEVC, so Server →
  Sessions shows a conversion. Then run `--sample 10`.
  Confirm the backend in the samples and the GPU's load on the host
  (`nvidia-smi`, `intel_gpu_top` or `radeontop`), not only that video
  played. Repeat with an HDR source and check highlights, colour and
  subtitle placement.
- **Fallback:** on an isolated test host, make the preferred backend fail
  (for NVENC, exceed `PARLOUR_NVENC_SESSIONS`). The sample's Fallback
  column must name the reason and the next backend must convert.
- **Sustained throughput:** the sample's minimum and median speed over
  ten minutes (1.00 is real time). Add conversions up to the configured
  budget and note what the next viewer receives. Record measured capacity
  separately from the driver limit, and leave an unobserved limit
  unknown. Stop playback and check Now Playing empties.

## Off-peak cache reuse · R21-11, T14, D89

- [ ] With `PARLOUR_PRETRANSCODE_UTC` set, run the script after a window.
  A `pretranscode` job must show `completed` above zero.
- [ ] In the web player, play one of the prepared titles while nothing
  else converts, and run the script during playback. A fully prepared
  title starts no FFmpeg run, so its Now Playing speed must stay `-`.
  After stopping, its quality row's startup should be about 1 s. Compare
  with an unprepared title, which shows a speed and a slower start.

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

## Parked truck · T7

- [ ] Use the web client over Tailscale on cellular or a hotspot.
  Start an uncached conversion, then replay warm. Measure Play to first
  picture (cold under 5 s, warm about 1 s). Leave quality on automatic.
- [ ] Note initial quality, time to a higher rung, stalls and recovery as
  bandwidth improves. Compare with the matching playback QoE rows.

## Results

None recorded yet.
