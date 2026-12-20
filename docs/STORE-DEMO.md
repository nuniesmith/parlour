# Store review server (N5 and S2)

Use a separate HTTPS deployment with a fresh database, storage, secrets and
hostname. Do not expose a household server, reuse its database or attach real
libraries. Disable external metadata, requests and integrations. Use a separate
administrator for setup. Give a non-admin reviewer only a PIN-free Review profile
and read access to Movies. Keep the server available throughout review.

Run in an empty demo media directory with FFmpeg. This produces a synthetic
test pattern, quiet tone and caption without a third-party film or soundtrack.
For additional titles, document public-domain status in the distribution regions.

```sh
title='Parlour Test Pattern (2026)'
mkdir "$title" && ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=640x360:rate=24 \
  -f lavfi -i sine=frequency=330 -t 300 -c:v libx264 -preset ultrafast \
  -pix_fmt yuv420p -g 48 -c:a aac -af volume=0.1 -movflags +faststart "$title/$title.mp4" &&
printf '1\n00:00:01,000 --> 00:00:12,000\nWelcome to Parlour.\n' > "$title/$title.en.srt"
```

Mount the parent directory read-only as Movies and scan. From outside the LAN,
check sign-in, profile, English captions, seeking and resume after two minutes.
Confirm that advertised addresses belong only to the demo and that the reviewer
cannot access admin pages. Reset progress between reviews, rotate credentials
afterward and remove test sessions. Send credentials only through private review fields.
