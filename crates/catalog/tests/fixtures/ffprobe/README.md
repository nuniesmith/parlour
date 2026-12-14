# ffprobe fixtures (T29)

What ffprobe printed for eight one-second clips (`-v error
-print_format json -show_format -show_streams`), with FFmpeg 6.1.1 on
Ubuntu 24.04. `probe.rs`'s unit tests read them, as does
`video_facts_flow`, whose stand-in ffprobe prints them. The clips
themselves aren't kept.

`make.sh` makes the clips in a temporary folder and writes the JSON
here. Run again with the same FFmpeg, it gives the same bytes.

The image's ffprobe is Debian 13's 7.1 (D66). On 2026-12-14,
ffprobe 7.1.6 from Debian 13 read the same eight clips. Every field
the probe reads had the same value as in 6.1.1's output: codec, size,
transfer, `bits_per_raw_sample`, `pix_fmt`, both frame rates, the side
data's type, profile, compatibility id and rotation, the `rotate` tag,
disposition, and the format's name and duration. Its bytes differ
only because 7.1 adds fields that 6.1 doesn't print and the probe
doesn't read, such as `nb_stream_groups` and `dv_md_compression`.

| Fixture | Clip | What it checks |
|---|---|---|
| `h264-8bit-23.976` | H.264 High, 8-bit, 24000/1001 fps, AAC, Matroska | `bits_per_raw_sample` given as text ("8"); 23.976 fps |
| `h264-10bit` | H.264 High 10, 10-bit, SDR, AAC, Matroska | 10-bit video that isn't HDR, as anime encodes often are |
| `hevc-hdr10` | HEVC Main 10, PQ, BT.2020, with mastering metadata | HEVC gives no raw depth: the pixel format does (`yuv420p10le`) |
| `hevc-hlg` | HEVC Main 10, HLG, 50 fps | HLG; a whole frame rate |
| `dv-profile5` | HEVC Main 10 with a profile 5 record (`dvh1`, base layer 0) | Dolby Vision with no base layer other screens show |
| `dv-profile7` | HEVC Main 10, PQ, with a profile 7 record (base layer 6) | the Ultra HD Blu-ray profile: an HDR10 base layer |
| `dv-profile8.1` | HEVC Main 10, PQ, with a profile 8 record (base layer 1) | profile 8.1: an HDR10 base layer |
| `phone-rotated-59.94` | H.264, 60000/1001 fps, AAC, MP4, `-display_rotation 90` | the display matrix's rotation (90); 59.94 fps |

The pictures are FFmpeg's `testsrc2` at 320×180 and the sound a
440 Hz tone. The HDR clips are marked with `setparams` on the frames,
as FFmpeg 7.1 needs (AGENTS.md), and with x265's own colour options.

## The Dolby Vision clips aren't Dolby Vision

No free encoder makes Dolby Vision. Each of these clips is plain HEVC
in MP4, to which `add_dovi_box.py` adds the 24-byte Dolby Vision
configuration record (`dvcC` up to profile 7, `dvvC` from profile 8)
in the video's sample entry. ffprobe reads that record as it reads a
real file's: the `DOVI configuration record` side data, with
`dv_profile`, `dv_level`, the layer flags and
`dv_bl_signal_compatibility_id`. That is all the probe reads.

The pictures carry no Dolby Vision metadata (no RPU), and profile 5's
is ordinary 10-bit HEVC rather than Dolby Vision's own colour space.
Don't use them to check how a player shows Dolby Vision.
