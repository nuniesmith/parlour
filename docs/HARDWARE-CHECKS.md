# Private and hardware checks

This file records checks on real machines: the private route, the
providers Parlour calls, the encoders in Sullivan's image, and devices.
Automated fixtures are in [FLOW-TESTS](FLOW-TESTS.md) and never count as
evidence here. A check stays **untested** until a dated result below
shows it ran. Missing or failed hardware is not a pass. R21-11 closes
only with evidence for each row or the owner's written deferral of it.
D109 defers the hardware rows until Sullivan has a card that can encode, and
the two phone checks until the owner runs them.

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
| Private route over Tailscale through Princess | Sullivan | Passed | 2026-12-21: name resolved to tailnet 100.118.181.48, `/healthz` 200, HSTS, CSP, nosniff and same-origin present. Run on Sullivan itself, not a separate client. |
| No answer off the tailnet | Sullivan | Deferred (D109) | Not run. Check from a phone: Tailscale off, the site must not load. |
| Sessions show the client's own address | Sullivan | Deferred (D109) | Not run: no session was playing during the run. |
| Sessions show the client's own address | Oryx | Owed | `PARLOUR_TRUSTED_PROXIES` was missing there until 2026-12-28. Check once Oryx runs with it ([CUTOVER](CUTOVER.md) step 1). |
| TMDB answers from the server | Sullivan | Passed | 2026-12-21: a movie search returned Big Buck Bunny (2008). |
| Saved request connections answer | Sullivan | Not applicable | 2026-12-21: none are saved. Check when one is added. |
| NVENC (GeForce) | Sullivan | Deferred (D109) | 2026-12-21: the card is a GeForce GT 710 (GK208B, Kepler) on `nouveau`. NVIDIA's last Kepler driver is 470; the offered 580–595 drivers don't support it, and the image's FFmpeg 7.1 needs a newer NVENC API than 470 provides. Needs a newer card. |
| NVENC (GeForce) | Oryx | Partly passed | 2026-12-24: RTX 3080 Laptop, driver 595.112.07. FFmpeg in Parlour's container decoded, scaled and encoded six real files on the card at 16.2 to 25.8 times playing speed ([table](OFFLINE-VIDEO.md)). Still owed: Parlour's own test encode under Server → Streaming, and a real session. |
| HEVC from the card, in five sizes (D191) | Oryx | Untested | Built with a stand-in for the card: the CPU did what the card is asked to. Server → Streaming must say "Works, also in HEVC" beside NVIDIA NVENC. |
| VA-API (Intel) | Sullivan | Deferred (D109) | 2026-12-21: no Intel GPU; `/dev/dri` belongs to the GT 710 and is not passed to the container. |
| QSV (Intel, Tiger Lake or newer) | Sullivan | Deferred (D109) | 2026-12-21: no Intel GPU. |
| VA-API (AMD) | Sullivan | Deferred (D109) | 2026-12-21: no AMD GPU. |
| Fallback to the next backend | | Deferred (D109) | Only software works on Sullivan, so there is nothing to fall back from. |
| A phone as the remote of the TV (D190) | Fire TV | Untested | Tried between simulators, unit tests and a stand-in only. |
| Off-peak conversion reused during playback | Sullivan | Untested | 2026-12-21: `PARLOUR_PRETRANSCODE_UTC` is unset; no off-peak jobs exist. |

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
- **HEVC (D191):** on an iPhone, play a film that needs converting. Now
  Playing must list five sizes "in HEVC", at a speed well above 1.00×.
  Then play one on a mobile network: 720p should hold on 3 Mb/s.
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

## A phone as the remote of a Fire TV · V5

- [ ] Open Parlour on the TV and choose the same profile on a phone. The TV
  button on the phone's Home must list the TV by the name it has in its own
  settings. Choose it and press Play on a film: it should start on the TV
  within a few seconds. From the phone pause, move, go to the next episode
  and stop. Then use the TV's own remote: the phone follows within 2 s.
- [ ] Press Home on the TV's remote: within about 10 s the phone says that the
  TV is no longer on. Leave Parlour open until the screen saver starts, and
  note whether the phone still lists the TV. Wake it: it must be back.

## Parked truck · T7

- [ ] Use the web client over Tailscale on cellular or a hotspot.
  Start an uncached conversion, then replay warm. Measure Play to first
  picture (cold under 5 s, warm about 1 s). Leave quality on automatic.
- [ ] Note initial quality, time to a higher rung, stalls and recovery as
  bandwidth improves. Compare with the matching playback QoE rows.

## Results

### 2026-12-21 · Sullivan, run on the host

Run by the owner over SSH on Sullivan with `scripts/private-checks.sh` at
`926a27a`, signed in as the bootstrap admin. Container `parlour` from
`ghcr.io/nuniesmith/parlour:main`, image ID `sha256:6946ceae…bf7c`, created
2026-12-21 02:07 UTC; `parlour-db` on `postgres:17`. Host kernel Linux
6.17.0-41-generic, FFmpeg 7.1.6-0+deb13u1 in the image.

- **Route:** reached 100.118.181.48 (tailnet), `/healthz` 200. HSTS
  (`max-age=31536000; includeSubDomains`), CSP, `nosniff` and
  `same-origin` were present. That HSTS header is Princess's own.
- **Encoders:** software works (892 ms test, 137 Mpx/s) and is selected;
  tone mapping uses zscale. NVENC fails on `libcuda.so.1`; QSV and VA-API
  fail with "No VA display found for device /dev/dri/renderD128". The host
  has `/dev/dri/card0` and `renderD128` but no `nvidia-smi`.
- **Cache:** 50 GB limit (default); 888 GB free of 1965 GB; the 19:35 sweep
  kept 7 copies, 14.9 GB.
- **Off-peak:** no `pretranscode` or `trickplay` jobs; the window is unset.
- **Playback quality:** no rows recorded.
- **Conversion sample:** nothing was converting during the 10-minute
  sample, so there is no speed or GPU-load reading.
- **Providers:** TMDB answered; no request connections are saved.
- **Off the tailnet:** not run.

**GPU follow-up, same day.** `lspci` shows one GPU: an NVIDIA GeForce GT 710
(GK208B, `10de:128b`, MSI `1462:8c93`) using `nouveau`. The container has
no devices and no `/dev/dri`. No current NVIDIA driver supports Kepler, and
`nouveau` has no video encoding, so no hardware encoder can work on Sullivan
with this card. Software encoding at 137 Mpx/s is the only path.
