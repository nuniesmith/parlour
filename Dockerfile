# Parlour server image.
# Stage 1 builds the SvelteKit web UI; stage 2 copies that build
# over crates/server/assets (which the binary embeds) and compiles
# the server; the runtime image carries ffmpeg/ffprobe, which the
# transcode and catalog crates drive as subprocesses.
#
# Every stage is Debian 13 ("trixie") since T25 (D47, D66). The runtime
# has Debian's FFmpeg 7.1 and what it needs to use a GPU:
# - Intel: the current VA-API driver in its full build (Debian's
#   non-free component), the older chips' i965 driver, and the oneVPL
#   runtime that Quick Sync uses;
# - AMD: Mesa's VA-API driver;
# - NVIDIA: nothing in the image. The NVIDIA Container Toolkit on the
#   host mounts the driver in at run time (docker-compose.nvidia.yml);
# - vainfo, to see what a VA-API device offers.
# Without a GPU none of it is used, and FFmpeg works on the CPU.

FROM node:22-trixie-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates ./crates
COPY migrations ./migrations
COPY --from=web /src/web/build ./crates/server/assets
ARG PARLOUR_FEATURES=""
RUN cargo build --release -p parlour-server --features "$PARLOUR_FEATURES"

FROM debian:trixie-slim
RUN sed -i 's/^Components: main$/Components: main non-free/' \
      /etc/apt/sources.list.d/debian.sources \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates \
      curl \
      ffmpeg \
      i965-va-driver \
      intel-media-va-driver-non-free \
      libmfx-gen1.2 \
      libvpl2 \
      mesa-va-drivers \
      vainfo \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/parlour /usr/local/bin/parlour
# What the NVIDIA Container Toolkit hands over when a GPU is given to
# the container: video (NVENC and NVDEC), compute (CUDA filters) and
# utility (nvidia-smi). Without a GPU it does nothing.
ENV NVIDIA_DRIVER_CAPABILITIES=video,compute,utility
ENV PARLOUR_PORT=8585
EXPOSE 8585
# Review L9: /healthz answers 200 only when the database does. Docker
# marks the container unhealthy after three misses; it does not restart
# it. Assumes the default PARLOUR_BIND (0.0.0.0) or a loopback address.
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 \
  CMD curl -fsS -o /dev/null "http://127.0.0.1:${PARLOUR_PORT}/healthz" || exit 1
ENTRYPOINT ["parlour"]
