#!/usr/bin/env bash
# R21-11: collect evidence for docs/HARDWARE-CHECKS.md from a private
# Parlour server. Read-only: it sends only GET requests. Run it from a
# machine on the tailnet; see the doc for when to run each mode.
#
#   PARLOUR_SESSION=<admin parlour_session cookie value> scripts/private-checks.sh
#   PARLOUR_SESSION=... scripts/private-checks.sh --sample 10   # Now Playing speed for 10 minutes
#   PARLOUR_SESSION=... scripts/private-checks.sh --providers    # ask TMDB and each saved connection
#   scripts/private-checks.sh --outside                          # Tailscale off: expect no answer
#
# PARLOUR_URL defaults to https://parlour.7gram.xyz. The session value is
# read from the environment and never printed. Output is Markdown with no
# credentials, signed links, command lines or file paths.
set -euo pipefail

url="${PARLOUR_URL:-https://parlour.7gram.xyz}"
url="${url%/}"
mode=report
minutes=0
case "${1:-}" in
  "") ;;
  --outside) mode=outside ;;
  --providers) mode=providers ;;
  --sample)
    mode=sample
    minutes="${2:-}"
    [[ "$minutes" =~ ^[0-9]+$ && "$minutes" -ge 1 && "$minutes" -le 120 ]] ||
      { echo "Pass --sample a number of minutes from 1 to 120." >&2; exit 2; }
    ;;
  *) echo "Usage: $0 [--outside | --providers | --sample MINUTES]" >&2; exit 2 ;;
esac
for tool in curl jq; do
  command -v "$tool" >/dev/null || { echo "Install $tool." >&2; exit 2; }
done

now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# Tailscale gives IPv4 addresses in 100.64.0.0/10 and IPv6 in fd7a:115c:a1e0::/48.
tailnet_ip() {
  local ip="$1" a b
  if [[ "$ip" == fd7a:115c:a1e0:* ]]; then return 0; fi
  IFS=. read -r a b _ <<<"$ip"
  [[ "$a" == 100 && "$b" =~ ^[0-9]+$ && "$b" -ge 64 && "$b" -le 127 ]]
}

echo "# Private checks · $(now)"
echo
echo "Target: $url"
echo

# ---------------------------------------------------------------- routing
headers=$(mktemp)
trap 'rm -f "$headers"' EXIT
if probe=$(curl -sS --max-time 10 -o /dev/null -D "$headers" \
  -w '%{http_code} %{remote_ip}' "$url/healthz" 2>&1); then
  read -r code ip <<<"$probe"
  reached=yes
else
  reached=no
  code="-"
  ip="-"
fi

echo "## Routing"
echo
if [[ "$mode" == outside ]]; then
  if [[ "$reached" == no ]]; then
    echo "- Off the tailnet: **no answer** (expected: the server stays private)."
    exit 0
  fi
  echo "- Off the tailnet: **answered $code from $ip.** The server is reachable without Tailscale; treat this as a privacy failure."
  exit 1
fi
if [[ "$reached" == no ]]; then
  echo "- **No answer.** Connect Tailscale and try again."
  exit 1
fi
if tailnet_ip "$ip"; then
  echo "- Reached $ip, a tailnet address; /healthz answered $code."
else
  echo "- **Reached $ip, which is not a tailnet address**; /healthz answered $code. Check DNS and the route through Princess."
fi
for h in strict-transport-security content-security-policy x-content-type-options referrer-policy; do
  value=$(grep -i "^$h:" "$headers" | head -1 | cut -d: -f2- | tr -d '\r' | sed 's/^ //' | cut -c1-80 || true)
  echo "- \`$h\`: ${value:-absent}"
done
version=$(curl -sS --max-time 10 "$url/api/v1/version" | jq -r '.version // empty' 2>/dev/null || true)
echo "- Version: ${version:-unknown}"
echo

[[ -n "${PARLOUR_SESSION:-}" ]] || { echo "Set PARLOUR_SESSION for the admin checks." >&2; exit 2; }
api() {
  curl -sS --fail-with-body --max-time 20 \
    -H "Cookie: parlour_session=$PARLOUR_SESSION" "$url/api/v1/$1"
}
api auth/me | jq -e '.user.is_admin == true' >/dev/null ||
  { echo "PARLOUR_SESSION is not an admin session." >&2; exit 2; }

# ---------------------------------------------------------------- providers
# Each check is a GET on Parlour, which reads the provider in turn: a TMDB
# search, and each saved connection's version (qBittorrent signs in to do so).
if [[ "$mode" == providers ]]; then
  echo "## Providers"
  echo
  if body=$(api "admin/metadata/search?kind=movie&q=Big%20Buck%20Bunny" 2>/dev/null); then
    jq -r '"- TMDB: answered with \(length) candidates; first \(.[0].title // "none") (\(.[0].year // "-"))."' <<<"$body"
  else
    echo "- TMDB: **failed**: $(jq -r '.error.message // "no answer"' <<<"$body" 2>/dev/null || echo "no answer")"
  fi
  services=$(api admin/integrations | jq -r '.[].service')
  [[ -n "$services" ]] || echo "- No request connections are saved."
  for service in $services; do
    if body=$(api "admin/integrations/$service" 2>/dev/null); then
      echo "- $service: answered, version $(jq -r '.version // "unknown"' <<<"$body")."
    else
      echo "- $service: **failed**: $(jq -r '.error.message // "no answer"' <<<"$body" 2>/dev/null || echo "no answer")"
    fi
  done
  exit 0
fi

# ---------------------------------------------------------------- sample
if [[ "$mode" == sample ]]; then
  echo "## Now Playing conversions, every 10 s for $minutes min"
  echo
  echo "| Time | Title | Backend | Fallback | Rungs | Speed | Behind |"
  echo "|---|---|---|---|---|---|---|"
  speeds=$(mktemp)
  trap 'rm -f "$headers" "$speeds"' EXIT
  end=$(( $(date +%s) + minutes * 60 ))
  while (( $(date +%s) < end )); do
    at=$(date -u +%H:%M:%S)
    api admin/sessions | jq -r --arg at "$at" '.[] | select(.transcode != null) |
      [$at, .item_title, .transcode.backend, (.transcode.fallback // "none"),
       (.transcode.rungs | join(" ")), (.transcode.speed // "-" | tostring),
       (.transcode.behind | tostring)] | "| " + join(" | ") + " |"' | tee -a "$speeds"
    sleep 10
  done
  echo
  jq -Rr 'split(" | ")[5] | tonumber? // empty' "$speeds" | sort -n |
    awk '{s[NR]=$1} END { if (NR == 0) { print "No conversion was running."; exit }
      printf "Speed over %d samples: min %.2f, median %.2f, max %.2f (1.00 is real time).\n",
      NR, s[1], s[int((NR + 1) / 2)], s[NR] }'
  exit 0
fi

# ---------------------------------------------------------------- report
echo "## Encoders (last test)"
echo
api admin/transcoding | jq -r '
  if .last == null then "No test has finished yet." else
  "Tested \(.last.at) (\(.last.reason)), FFmpeg \(.last.ffmpeg.version // "unknown").\n",
  "| Backend | Status | Card and driver | Test encode | Measured speed | Error |",
  "|---|---|---|---|---|---|",
  (.last.backends[] |
    "| \(.kind) | \(.status) | \(.device // "-") | \(if .elapsed_ms then "\(.elapsed_ms) ms" else "-" end) | " +
    "\(if .pixels_per_sec then "\(.pixels_per_sec / 1000000 | floor) Mpx/s" else "-" end) | " +
    "\((.error // "-") | split("\n")[0] | .[0:120]) |"),
  "",
  "Selected for new conversions: \([.last.backends[] | select(.status == "works") | .kind][0] // "none")." +
  " Tone mapping: \([.last.tonemappers[]? | select(.status == "works") | .mapper][0] // "none")."
  end'
echo

echo "## Now Playing"
echo
api admin/sessions | jq -r '
  if length == 0 then "Nothing is playing." else
  "| Title | Client | Action | Backend | Fallback | Speed |", "|---|---|---|---|---|---|",
  (.[] | "| \(.item_title) | \(.client.name // "-") | \(.plan.action // "-") | " +
    "\(.transcode.backend // "-") | \(.transcode.fallback // "-") | \(.transcode.speed // "-") |")
  end'
echo

echo "## Cache"
echo
api admin/cache | jq -r '
  "- Limit \(.max_gb) GB (\(.source)); disk " +
  (if .disk then "\(.disk.free_bytes / 1e9 | floor) GB free of \(.disk.total_bytes / 1e9 | floor) GB"
   else "not measured" end) + ".",
  "- Last sweep: " + (if .last_sweep then "\(.last_sweep.at[0:16]) (\(.last_sweep.reason)), kept \(.last_sweep.entries) copies, \(.last_sweep.bytes / 1e9 * 10 | floor / 10) GB" else "none yet" end) + "."'
echo

echo "## Off-peak jobs (last 5 each)"
echo
for kind in pretranscode trickplay; do
  api "admin/jobs?kind=$kind&limit=5" | jq -r --arg kind "$kind" '
    if length == 0 then "- \($kind): none. Off-peak work needs PARLOUR_PRETRANSCODE_UTC." else
    (.[] | "- \($kind) \(.created_at[0:16]) \(.status): \(.result // {} | tostring)")
    end'
done
echo

echo "## Recent playback quality (last 10)"
echo
api "admin/playback/quality?limit=10" | jq -r '
  if (.sessions | length) == 0 then "No playback recorded yet." else
  "| Ended | Title | Client | Network | Action | Startup | Stalls | Switches | Error |",
  "|---|---|---|---|---|---|---|---|---|",
  (.sessions[] | "| \(.ended_at[0:16]) | \(.title) | \(.client_name // "-") | \(.network) | " +
    "\(.action // "-") | \(.startup_ms // "-") ms | \(.rebuffer_count) (\(.rebuffer_ms) ms) | " +
    "\(.switch_count) | \((.error // "-") | .[0:60]) |")
  end'
