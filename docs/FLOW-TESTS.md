# Running the database flow tests

The `#[ignore]`d tests in `crates/server/tests/` are Parlour's
end-to-end **flows**. Each one runs a real server in-process against a
real Postgres, with every outside service (TMDB, feeds, tuners, radio
stations) played by a local stub. Pull-request CI runs only the router
walk; the **Nightly checks** workflow (`.github/workflows/nightly.yml`)
runs every flow with this script once a day and on demand, and keeps
the logs as an artifact. A PR's own flows are still local evidence.

Each flow needs **its own freshly created database**: flows seed fixed
names and would collide if two shared one.

`scripts/run-flows.sh` is the route (added in the review/fix loop,
2026-12-02). It runs the flows one at a time, each on a new database in
a throwaway Postgres container that you start and remove yourself.

## 1. Start a throwaway Postgres 17

Bind it to loopback only, give it a port nothing else uses (on oryx,
`5432` belongs to another stack), and keep its data on tmpfs so
removing it leaves nothing behind:

```sh
docker run -d --name parlour-flows-pg \
  -e POSTGRES_USER=parlour -e POSTGRES_HOST_AUTH_METHOD=trust \
  -p 127.0.0.1:55432:5432 --tmpfs /var/lib/postgresql/data postgres:17
```

Wait until the log says `ready to accept connections` **twice**,
because the image restarts the server once after init:

```sh
docker logs parlour-flows-pg 2>&1 | grep -c 'ready to accept connections'
```

A Postgres 17 of your own does too, if it sorts text as the image does:
`psql -l` must show `en_US.utf8` or `en_US.UTF-8` under Collate. One made
with `C.UTF-8` sorts by character code, so titles come in another order.

## 2. Run the flows

```sh
PG_CONTAINER=parlour-flows-pg PG_PORT=55432 scripts/run-flows.sh
```

This runs every flow. Name flows to run only those:

```sh
PG_CONTAINER=parlour-flows-pg PG_PORT=55432 scripts/run-flows.sh format_v2_flow max_rating_flow
```

How the script works:
- **Build once.** It builds the test binaries first.
- **One database per flow.** For each flow it creates a new database
  (`flow_<name>_<UTC stamp>`) with `docker exec <container> psql …
  CREATE DATABASE`, since `psql` isn't installed on the host. It then
  runs `cargo test -p parlour-server --test <name> -- --ignored`
  against `postgres://parlour@127.0.0.1:<port>/<database>`.
- **Output.** It prints `PASS` or `FAIL` per flow, with a summary at the
  end, and exits non-zero if any flow failed. Each flow's output is in
  `target/flow-logs/<name>.log`.
- **Request delivery.** `metadata_flow` uses local Prowlarr and qBittorrent
  stubs and waits for the next one-minute poll after retry. The runner
  generates a disposable key with OpenSSL. For a direct invocation, prefix
  the test command with `PARLOUR_INTEGRATION_KEY="$(openssl rand -base64 32)"`.
  Never supply a live integration key.
- **ffmpeg.** Most flows need `ffmpeg` and `ffprobe` on the `PATH`.
  `audio_transcode_flow` also makes DTS and TrueHD files with ffmpeg's
  own encoders (`dca`, `truehd`), which default builds include. Both
  are marked experimental, so the flow passes `-strict -2`.
  T3 extends that flow with a 60 s 1080p MPEG-2 film. It checks both
  H.264 variants with ffprobe. T13 then drops the ladder's last three
  segments and plays it again: FFmpeg must restart at segment 7, and
  the restarted fragments must match the original init. It also checks
  a `Range` request, that two viewers at one point share a run, and
  four sign-ins competing for two FFmpegs. Allow space for the source
  and both rungs. No host needs an NVIDIA card: `fixtures/card-ffmpeg.sh`
  stands in for one that works, there and in `tonemap_flow` (D191).
  `device_report_flow` makes VP8, VP9 and 10-bit HDR10 HEVC video and
  AC-3, E-AC-3, MP3, Opus and Vorbis sound. It needs the `libvpx`,
  `libvpx-vp9`, `libx265`, `ac3`, `eac3`, `libmp3lame`, `libopus` and
  `libvorbis` encoders. Ubuntu's FFmpeg 6.1 has them all; a minimal
  build may not. `qoe_flow` makes one short H.264 and AAC film, so it
  needs only `libx264` and FFmpeg's own `aac`. `transcode_probe_flow`
  runs the software test encode with the real FFmpeg, so it needs the
  same two. `video_facts_flow` runs no FFmpeg or ffprobe: a stand-in
  ffprobe (`PARLOUR_FFPROBE`) prints the fixtures in
  `crates/catalog/tests/fixtures/ffprobe`, and one probe that hangs is
  stopped after 3 s, so the flow takes about 5 s.

What it deliberately doesn't do:
- start, stop or remove a container;
- drop a database;
- fetch anything from the network;
- read `.env`;
- touch the live test instance. It refuses a container whose name looks
  like a live instance's database (`parlour-work-db-1`).

`crates/metadata/tests/live.rs` is not part of the batch. It wants a
real TMDB key, and it must never be run with the live one.

## 3. Against the image's FFmpeg (optional)

The flows use the host's `ffmpeg` and `ffprobe`. The image ships
Debian 13's FFmpeg 7.1 (D66), which can behave differently: T25 found
a fixture that 7.1 makes differently (`device_report_flow`'s HDR10 file).
To run a flow with the image's FFmpeg, build the image, make the flow
a new database, and run its test binary (built by step 2) inside the
image:

```sh
docker build -t parlour:local .
docker exec parlour-flows-pg psql -U parlour -d postgres -c 'CREATE DATABASE flow_image_qoe'
bin=$(ls -t target/debug/deps/qoe_flow-* | grep -v '\.d$' | head -1)
docker run --rm --network host -v "$PWD:$PWD" -w "$PWD/crates/server" \
  -e PARLOUR_TEST_DATABASE_URL=postgres://parlour@127.0.0.1:55432/flow_image_qoe \
  --entrypoint "$PWD/$bin" parlour:local --ignored
```

The binary is the host's, so the host's glibc must be no newer than
Debian 13's (2.41). Ubuntu 24.04's 2.39 is fine.

## 4. Remove the container

```sh
docker rm -f parlour-flows-pg
```

Every database it held goes with it.
