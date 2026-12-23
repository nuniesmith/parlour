# UI and API coverage

The [action matrix](UI-API.csv) maps the web app, Android phone, Fire TV and iOS at `988a186` to Rust handlers. The [mobile schema](mobile-api.yaml) now covers the 14 native video client operations plus the shared audiobook shelves model. The video operations already existed. The missing piece was their description, not new server routes.

## Read the evidence by action

Filter the CSV by platform and source screen. It has 377 HTTP rows (239 distinct method/path pairs including expanded moderation actions) and 27 local control groups. Repeated calls from different screens are deliberate. Web locations start at `web/src`; route directories mean `+page.svelte`. Rust registrations start at `crates/server/src`. Line numbers refer to the baseline above. Queries are omitted from route templates.

`every_route_is_guarded` in `crates/server/tests/router_walk_flow.rs` exercises methods, not just path strings. Anonymous callers normally get 401; unknown subtitle and transcode IDs can return 404 first. Admin routes hide behind 404 for ordinary accounts and admit an admin to the handler. **Guard only** means no successful business assertion was verified for that row in this audit. Other tests may exist. The walk uses a placeholder for dynamic segments, so it cannot prove an action like blocklist worked. A server assertion also does not prove every client sends the right body.

Named Rust assertions live in `crates/server/tests` (usually `<name>.rs`; `metadata_flow_end_to_end` is in `metadata_flow.rs` and `metadata_flow/books.rs`). Client fixtures use `clients/spike/src/commonTest` and `clients/android/src/test`. Local controls have no independent route. For example, seeking changes the player immediately and a later heartbeat records position; selecting a burn-in subtitle asks for a new plan. Forget removes local credentials. Revoke in web Devices invalidates a token on the server.

## Credentials and grants are separate checks

Web requests use the session cookie. Account actions act on the signed-in user's own resources. Profile actions need the selected viewer. Library access filters the result set, so an empty list can be a valid success. A specific item must pass the grant and applicable rating or explicit-content rules. An admin session does not bypass these checks in the viewer UI. Admin actions use the admin session, without a viewer library grant unless noted.

`Bearer allowed` reports the exact method and Axum template in `devices.rs::BEARER_ROUTES`, not whether the UI sends a bearer. Public identity and sign-in need none. A device has no admin authority. GET and POST on the same path can differ. The Android and TV implementation is in `clients/android/src/main/java/org/parlour/phone` (`MainActivity.kt`, `Browsing.kt`, `Connection.kt`, `Viewing.kt`, `Watch.kt`, and `Narration.kt` and `BookScreens.kt` for audiobooks, `PodcastScreens.kt` for podcasts and `PlaylistScreens.kt` for playlists and collections, which use the shared `Phone.kt`). The iOS controller in `clients/spike/src/iosMain/kotlin` calls `commonMain/kotlin/Phone.kt` through `clients/ios/App.swift`. Android's video calls use GET, or POST when given a body; the shared calls name the method. The schema documents client requirements, which can be stricter than Rust's optional fields.

| Step under `/api/v1` | Contract and evidence |
|---|---|
| Probe and reconnect | GET `server/identity` before sending credentials to a saved address. GET `server/addresses` requires authentication. `device_tokens_flow` checks stable identity and anonymous refusal. `ServerTest.skipsMismatchesAndUnreachableServers` checks fallback. |
| First sign-in | POST `auth/devices/sign-in` with username, password and label returns 200 with profiles and no token. Repeat with `profile_id` and PIN if locked for 201 and a device token. Even automatic single-profile selection needs the second call. `device_tokens_flow` checks token count and non-admin scope. |
| Switch | GET `profiles`, then POST `profiles/{id}/select` with `{}` or a PIN. 200 returns the viewer and rebinds this token or cookie. Wrong PIN is 401, lockout 429. Reload Home for the new profile. `device_tokens_flow` checks the changed viewer and lockout. |
| Browse | GET `home`, `libraries/{id}/items` (whole, or paged with `limit` and `after`), `items/{id}` and `items/{id}/artwork/poster?v=w300`. All of them use `search?q=…` and ask `libraries/{id}/filters` for the filter menus. `PhoneTest.signInBrowseAndSearch`, `remoteNavigation` and `BrowsingTest` exercise different journeys. The Android fake returns 200 even for token issuance; use the server test for the real 201. |
| Plan | POST `items/{id}/playback-info?client=ios` or `client=android` with `caps`. 200 returns the file, resume position and stream. iOS asks for H.264/AAC HLS; Android reports decoders and can play direct. Only the web cookie can use the GET fallback among these clients. `playback_flow` checks the Android POST and direct bytes. `PhoneTest.savedServerResumesAndReportsHls` checks the shared iOS request and reports, not AVPlayer. |
| Report video | POST `playback/start` → 200 with `session_id`. Echo it with item, file, position and any transcode ID on `progress` and `stopped` → 204. `playback_flow` checks exact bearer statuses. Progress 409 after admin Stop is terminal (`sessions_flow`, `onlyProgressConflictMeansAdminStop`, `adminStopWinsOverHeartbeatOrMediaFailure`). `leavingBeforePlaybackReportsNothing` covers cancellation. Audio progress can instead return a session ID; do not apply the video response schema to listening. |

**Returned URLs** are data from a plan, detail response or playlist. Players use the supplied path and query, including signatures on child playlists and segments. They do not construct a new bearer API operation for each asset. Keep signed URLs out of logs. Web art may use the session; a direct poster request from a native client uses its token. A returned URL row describes a possible delivery path, not a promise every codec takes that path.

## Dynamic operations and gaps

- Requests builds paths from `base` and `moderation` in `routes/requests`. Discover expands movie or series. Submit uses POST; limits use GET/PUT. Approve, decline, retry and blocklist are distinct POST actions. Book approval posts a release hash and destination ID. Delivery status does not guarantee playback. See [Requests](REQUESTS.md).
- Integrations expands the selected service (Radarr, Sonarr, Prowlarr or qBittorrent). Test uses POST on `/test`; check, save and remove use GET, PUT and DELETE on the service itself. A check contacts the provider. The recent-search helper separately lists, adds, clears and deletes individual entries. Search alone does not save history.
- No unmatched method was found for the mapped clients. Native request moderation is outside the device allowlist. Adding it would need an authorization decision, not just schema entries. D124 made that decision for marks, ratings, recommendations and profile preferences, D125 for asking for titles, and D126 for watching Live TV and radio. Offline prototypes and third-party webhooks are outside this UI inventory.
- [MCP tools](MCP.md) expose only identity, Home, search and item as a profile, and job status as an admin. GET recommendations records impressions and planning can reserve resources, so both stay out of the read-only set. Two writes run only on named test fixtures after the person confirms: `playback_trial` (playback-info, start, progress, stopped) and admin `scan_library`.

## Repeat the checks

Changes to `docs/mobile-api.yaml` on `main` trigger the [Household TestFlight workflow](../.github/workflows/testflight.yml). Review upload approval before merging schema changes, even when the app code is unchanged.

Validate with `uvx openapi-spec-validator docs/mobile-api.yaml`. From `clients/spike`, run `gradle jvmTest :phone:testMobileDebugUnitTest :phone:testTvDebugUnitTest`. Run `router_walk_flow`, `device_tokens_flow`, `home_flow`, `search_flow`, `playback_flow` and `sessions_flow` with [one new PostgreSQL 17 database each](FLOW-TESTS.md). Metadata and import assertions are additional source references. Fixtures do not verify Swift networking, hardware decoding or physical remote focus.

When a control changes, update its source, verb, grant, effect and assertion together. Compare the registered template with the bearer list, including the verb. Keep device operations in the schema and rerun model generation through Gradle. A new route without a client is not by itself a missing UI action.
