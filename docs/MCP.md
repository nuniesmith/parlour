# MCP testing tools

`parlour-mcp` lets an agent check Parlour as one disposable test profile, so automated checks can confirm what that profile sees without touching household data. It runs on your machine over stdio and talks to one server you choose at startup (D107). Reads need nothing more. Two bounded writes, a playback trial and a library scan, run only on test fixtures you name, and only after you confirm each one in your MCP client (D108).

## Tools by context

| Context | Credential | Tool | Server call |
|---|---|---|---|
| `profile` | `PARLOUR_MCP_TOKEN`, a device token | `identity` | GET `/api/v1/server/identity`, sent without the token |
| | | `home` | GET `/api/v1/home` |
| | | `search` (`q`, 2–200 characters) | GET `/api/v1/search?q=…` |
| | | `item` (`id`) | GET `/api/v1/items/{id}` |
| | | `playback_trial` (`id` of a fixture, `seconds` 1–300, default 30) | GET `/auth/me` and `/items/{id}` to check names, POST `/items/{id}/playback-info`, GET the signed stream link's first bytes, POST `/playback/start`, `/playback/progress` every 10 s, `/playback/stopped` |
| `admin` | `PARLOUR_MCP_SESSION`, an admin's `parlour_session` cookie value | `job_status` (`id`) | GET `/api/v1/admin/jobs/{id}` |
| | | `scan_library` (`id` of a fixture, `wait_seconds` 5–1800, default 600) | GET `/admin/libraries/{id}` to check the name, POST `/admin/libraries/{id}/scan`, then GET `/admin/jobs/{id}` every second |

Each process serves one context. Profile tools never see admin routes, and the server refuses device tokens on them anyway. None of the read calls saves a recent search, records a recommendation impression, changes watch state or queues a job; `mcp_flow` hashes every table before and after to prove it. The only write is the server's existing `last_used_at` stamp on the device token, at most every five minutes. GET `/recommendations` is deliberately absent because it records impressions.

Results omit fields named like URLs, tokens, passwords, secrets, cookies, PINs and paths, and any string that looks like a server path or signed link. Item details therefore keep container, streams and image kinds but lose file locations, artwork paths and source URLs.

## Writes ask first

A write tool is listed only when its fixtures are set, and its `id` accepts only those fixtures:

- `PARLOUR_MCP_PROFILE`: the test profile's name, as the token's profile. With `PARLOUR_MCP_ITEMS`, `ID=Title;ID=Title` of titles that profile may play, this enables `playback_trial`.
- `PARLOUR_MCP_LIBRARIES`: `ID=Name;ID=Name` of test libraries. In the admin context this enables `scan_library`.

Before the first request, `parlour-mcp` asks you through your client (MCP elicitation). The question names the server, the profile or library, how long it runs and what it changes. Only **accept** with **Run it** checked goes ahead. Declining, cancelling or not answering within two minutes sends nothing, and so does a client that cannot ask. The write then checks that the server uses the same name for the fixture and stops if it does not.

A playback trial starts a session that admins see in Now Playing and saves the profile's position, which may mark the title played. Once the plan is made it always reports `stopped`: when the time is up, when the agent cancels the call, when an admin stops the session, or when the client goes away. A scan job changes the library's catalogue to match its folders and cannot be stopped. When the wait runs out, the result says so with the job ID for `job_status`.

Use fixtures made for testing: a profile with only test libraries, and libraries whose folders hold disposable files. Import, moderation, downloads and anything that sends a message are not available.

## Set it up

1. Build: `cargo build --release -p parlour-mcp`.
2. In the web app, create a profile for testing and grant it only the libraries the checks need. Under **Settings → Devices**, create a token for that profile. The token is shown once.
3. Configure your MCP client to run `target/release/parlour-mcp profile` with `PARLOUR_MCP_URL=https://parlour.7gram.xyz` and `PARLOUR_MCP_TOKEN` set from your secret store. Keep Tailscale connected. The origin takes no path.
4. For job status, run a second entry with `parlour-mcp admin` and `PARLOUR_MCP_SESSION`. Web sessions expire after 30 days; sign out to revoke one early.
5. For writes, add the fixture variables above to the entry that should run them. Copy IDs from the web app's addresses.

Revoke the device token in **Settings → Devices** when testing ends. Never commit either credential or paste it into a thread.

## Verify a change

Run `cargo test -p parlour-mcp` for target validation, tool separation, redaction and the confirmation rules. Run `mcp_flow` and `mcp_writes_flow`, each on its own new PostgreSQL 17 database (see [FLOW-TESTS](FLOW-TESTS.md)). `mcp_flow` needs no network or media. `mcp_writes_flow` makes two short films with FFmpeg. It covers a declined, completed, timed-out and cancelled write, the scan job followed to completion, and no session left in Now Playing. Add a tool only after extending a flow to cover it.
