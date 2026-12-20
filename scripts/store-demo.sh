#!/usr/bin/env bash
# Provision a fresh store review server (docs/STORE-DEMO.md): one Movies
# library, a non-admin reviewer with a PIN-free "Review" profile that
# sees only Movies, then checks what the reviewer can and can't reach.
#
#   DEMO_URL=https://demo.example.org DEMO_ADMIN_USER=... \
#   DEMO_ADMIN_PASSWORD=... DEMO_REVIEW_USER=... DEMO_REVIEW_PASSWORD=... \
#   scripts/store-demo.sh [movies folder inside the container, default /media/]
#
# Refuses a server that already has a library, so it never touches a
# household instance. Prints no credentials.
set -euo pipefail

: "${DEMO_URL:?}" "${DEMO_ADMIN_USER:?}" "${DEMO_ADMIN_PASSWORD:?}"
: "${DEMO_REVIEW_USER:?}" "${DEMO_REVIEW_PASSWORD:?}"
folder=${1:-/media/}
base=${DEMO_URL%/}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# call JAR METHOD PATH [JSON] -> body on stdout, HTTP status in $work/status
call() {
    local args=(-sS -o "$work/body" -w '%{http_code}' -b "$work/$1" -c "$work/$1" -X "$2")
    [ $# -ge 4 ] && args+=(-H 'Content-Type: application/json' --data-binary @-)
    if [ $# -ge 4 ]; then printf '%s' "$4" | curl "${args[@]}" "$base$3" >"$work/status"
    else curl "${args[@]}" "$base$3" >"$work/status"; fi
    cat "$work/body"
}
expect() {
    local got
    got=$(cat "$work/status")
    [ "$got" = "$1" ] || { echo "$2: expected HTTP $1, got $got" >&2; exit 1; }
}
login() {
    call "$1" POST /api/v1/auth/login \
        "$(jq -n --arg u "$2" --arg p "$3" '{username: $u, password: $p}')" >"$work/$1.login"
    expect 200 "sign in as $1"
}

login admin "$DEMO_ADMIN_USER" "$DEMO_ADMIN_PASSWORD"
existing=$(call admin GET /api/v1/admin/libraries | jq length)
expect 200 'list libraries'
[ "$existing" = 0 ] || { echo "refusing: this server already has $existing libraries" >&2; exit 1; }

movies=$(call admin POST /api/v1/admin/libraries \
    "$(jq -n --arg p "$folder" '{name: "Movies", kind: "movies", paths: [$p]}')" | jq -r .id)
expect 201 'create Movies'
job=$(call admin POST "/api/v1/admin/libraries/$movies/scan" | jq -r .id)
expect 202 'start scan'
for _ in $(seq 120); do
    state=$(call admin GET "/api/v1/admin/jobs/$job" | jq -r .status)
    [ "$state" = succeeded ] && break
    [ "$state" = failed ] && { echo 'scan failed' >&2; exit 1; }
    sleep 1
done
[ "$state" = succeeded ] || { echo 'scan did not finish' >&2; exit 1; }

token=$(call admin POST /api/v1/admin/invites | jq -r .token)
expect 201 'create invite'
call anon POST /api/v1/invites/accept "$(jq -n --arg t "$token" --arg u "$DEMO_REVIEW_USER" \
    --arg p "$DEMO_REVIEW_PASSWORD" '{token: $t, username: $u, password: $p}')" >/dev/null
expect 201 'accept invite'

login review "$DEMO_REVIEW_USER" "$DEMO_REVIEW_PASSWORD"
profile=$(jq -r '.profiles[0].id' "$work/review.login")
[ "$(jq -r .user.is_admin "$work/review.login")" = false ] || { echo 'reviewer is an admin' >&2; exit 1; }
call review PATCH "/api/v1/profiles/$profile" '{"name":"Review"}' >/dev/null
expect 200 'name the profile Review'
call admin POST "/api/v1/admin/libraries/$movies/access" \
    "$(jq -n --arg p "$profile" '{profile_id: $p}')" >/dev/null
expect 204 'grant Movies'

call review POST "/api/v1/profiles/$profile/select" '{}' >/dev/null
expect 200 'select Review'
libraries=$(call review GET /api/v1/libraries | jq -r '[.[].name] | join(",")')
[ "$libraries" = Movies ] || { echo "reviewer sees libraries: $libraries" >&2; exit 1; }
titles=$(call review GET "/api/v1/libraries/$movies/items" | jq -r '[.[].title] | join(", ")')
call review GET /api/v1/admin/libraries >/dev/null
expect 404 'admin routes hidden from the reviewer'
addresses=$(call review GET /api/v1/server/addresses)
echo "Movies: $titles"
echo "Advertised addresses (must all be the demo's): $addresses"
