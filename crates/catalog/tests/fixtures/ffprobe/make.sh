#!/bin/bash
# Make T29's probe clips, one second each, in a temporary folder, and
# write their ffprobe JSON here. See README.md. Needs ffmpeg and ffprobe
# with libx264 and libx265 (8- and 10-bit), and python3.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
cd "$out"

ff() { ffmpeg -nostdin -v error -y "$@"; }
pic() { echo "testsrc2=size=320x180:rate=$1"; }
tone='sine=frequency=440:sample_rate=48000'
pq='setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc'
hlg='setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc'
x265_quiet='log-level=error'

# A film: 8-bit H.264 at 23.976 fps, AAC stereo, in Matroska.
ff -f lavfi -i "$(pic 24000/1001)" -f lavfi -i "$tone" -t 1 \
   -c:v libx264 -pix_fmt yuv420p -c:a aac -ac 2 h264-8bit-23.976.mkv

# An anime encode: 10-bit H.264 (High 10), SDR.
ff -f lavfi -i "$(pic 24000/1001)" -f lavfi -i "$tone" -t 1 \
   -c:v libx264 -pix_fmt yuv420p10le -profile:v high10 -c:a aac -ac 2 h264-10bit.mkv

# HEVC Main 10 in HDR10, with mastering metadata.
ff -f lavfi -i "$(pic 24000/1001)" -f lavfi -i "$tone" -t 1 -vf "$pq" \
   -c:v libx265 -pix_fmt yuv420p10le \
   -x265-params "$x265_quiet:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:hdr10=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400" \
   -c:a aac -ac 2 hevc-hdr10.mkv

# HEVC Main 10 in HLG.
ff -f lavfi -i "$(pic 50)" -f lavfi -i "$tone" -t 1 -vf "$hlg" \
   -c:v libx265 -pix_fmt yuv420p10le \
   -x265-params "$x265_quiet:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc" \
   -c:a aac -ac 2 hevc-hlg.mkv

# Dolby Vision: plain HEVC Main 10 in MP4, then the configuration box.
# Profile 5's base isn't HDR10, so it carries no PQ marking.
ff -f lavfi -i "$(pic 24000/1001)" -t 1 -c:v libx265 -pix_fmt yuv420p10le \
   -x265-params "$x265_quiet" -tag:v hvc1 dv-base-plain.mp4
ff -f lavfi -i "$(pic 24000/1001)" -t 1 -vf "$pq" -c:v libx265 -pix_fmt yuv420p10le \
   -x265-params "$x265_quiet:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc" \
   -tag:v hvc1 dv-base-pq.mp4
python3 -I "$here/add_dovi_box.py" dv-base-plain.mp4 dv-profile5.mp4 5 6 0 0 dvh1
python3 -I "$here/add_dovi_box.py" dv-base-pq.mp4 dv-profile7.mp4 7 6 1 6
python3 -I "$here/add_dovi_box.py" dv-base-pq.mp4 dv-profile8.1.mp4 8 6 0 1
rm dv-base-plain.mp4 dv-base-pq.mp4

# A phone clip: H.264 at 59.94 fps, AAC, in MP4, held upright (90°).
ff -f lavfi -i "$(pic 60000/1001)" -f lavfi -i "$tone" -t 1 \
   -c:v libx264 -pix_fmt yuv420p -c:a aac -ac 2 phone.tmp.mp4
ff -display_rotation 90 -i phone.tmp.mp4 -c copy phone-rotated-59.94.mp4
rm phone.tmp.mp4

for f in *.mkv *.mp4; do
  ffprobe -v error -print_format json -show_format -show_streams "$f" > "$here/${f%.*}.json"
done
ls -l "$here"
