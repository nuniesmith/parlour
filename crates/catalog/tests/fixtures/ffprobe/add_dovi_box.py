#!/usr/bin/env python3
"""Add a Dolby Vision configuration box to an MP4's HEVC sample entry.

The video stays plain HEVC: only the box ffprobe reads is added, so
ffprobe reports a real "DOVI configuration record" for it. The MP4 must
have its moov after its mdat (ffmpeg's default), so no sample offset
moves when moov grows.

Box layout (DOVIDecoderConfigurationRecord, 24 bytes): version major
and minor (8 bits each); profile (7), level (6), rpu, el and bl
present flags (1 each); base-layer compatibility id (4); then zeros.
Profiles up to 7 use 'dvcC', 8 to 10 use 'dvvC'.

Usage: add_dovi_box.py IN OUT PROFILE LEVEL EL COMPAT [ENTRY_TYPE]
"""
import struct
import sys


def boxes(buf, start, end):
    i = start
    while i < end:
        size, typ = struct.unpack(">I4s", buf[i : i + 8])
        assert size >= 8, "64-bit or open-ended boxes aren't handled"
        yield i, size, typ.decode("latin1")
        i += size


def main():
    src, dst, profile, level, el, compat = sys.argv[1:7]
    entry_type = sys.argv[7] if len(sys.argv) > 7 else None
    profile, level, el, compat = int(profile), int(level), int(el), int(compat)
    data = bytearray(open(src, "rb").read())

    top = list(boxes(data, 0, len(data)))
    moov = next(b for b in top if b[2] == "moov")
    mdat = next(b for b in top if b[2] == "mdat")
    assert mdat[0] < moov[0], "moov must come after mdat"

    # moov > trak > mdia > minf > stbl > stsd > hvc1/hev1
    path = [moov]
    for name in ("trak", "mdia", "minf", "stbl", "stsd"):
        parent = path[-1]
        found = None
        for b in boxes(data, parent[0] + 8, parent[0] + parent[1]):
            if b[2] == name:
                if name == "trak":
                    # The trak whose sample entry is HEVC.
                    if b"hvc1" not in data[b[0] : b[0] + b[1]] and b"hev1" not in data[
                        b[0] : b[0] + b[1]
                    ]:
                        continue
                found = b
                break
        assert found, f"no {name}"
        path.append(found)
    stsd = path[-1]
    # stsd: full box header (4) + entry count (4), then the entries.
    entry = next(boxes(data, stsd[0] + 16, stsd[0] + stsd[1]))
    assert entry[2] in ("hvc1", "hev1"), entry[2]
    path.append(entry)

    bits = (profile << 9) | (level << 3) | (1 << 2) | (el << 1) | 1
    payload = bytes([1, 0, bits >> 8, bits & 0xFF, compat << 4]) + bytes(19)
    assert len(payload) == 24
    name = b"dvcC" if profile <= 7 else b"dvvC"
    box = struct.pack(">I", 8 + len(payload)) + name + payload

    end = entry[0] + entry[1]
    data[end:end] = box
    for off, size, _ in path:
        struct.pack_into(">I", data, off, size + len(box))
    if entry_type:
        data[entry[0] + 4 : entry[0] + 8] = entry_type.encode("latin1")
    open(dst, "wb").write(data)


if __name__ == "__main__":
    main()
