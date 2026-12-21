# MCP testing tools

`parlour-mcp` gives an agent read-only access to Parlour as one disposable test profile, so automated checks can confirm what that profile sees without touching household data. It runs on your machine over stdio and talks to one server you choose at startup (D107).

## Tools by context

| Context | Credential | Tool | Server call |
|---|---|---|---|
| `profile` | `PARLOUR_MCP_TOKEN`, a device token | `identity` | GET `/api/v1/server/identity`, sent without the token |
| | | `home` | GET `/api/v1/home` |
| | | `search` (`q`, 2–200 characters) | GET `/api/v1/search?q=…` |
| | | `item` (`id`) | GET `/api/v1/items/{id}` |
| `admin` | `PARLOUR_MCP_SESSION`, an admin's `parlour_session` cookie value | `job_status` (`id`) | GET `/api/v1/admin/jobs/{id}` |

Each process serves one context. Profile tools never see admin routes, and the server refuses device tokens on them anyway. None of these calls saves a recent search, records a recommendation impression, changes watch state or queues a job; `mcp_flow` hashes every table before and after to prove it. The only write is the server's existing `last_used_at` stamp on the device token, at most every five minutes. GET `/recommendations` is deliberately absent because it records impressions.

Results omit fields named like URLs, tokens, passwords, secrets, cookies, PINs and paths, and any string that looks like a server path or signed link. Item details therefore keep container, streams and image kinds but lose file locations, artwork paths and source URLs.

## Set it up

1. Build: `cargo build --release -p parlour-mcp`.
2. In the web app, create a profile for testing and grant it only the libraries the checks need. Under **Settings → Devices**, create a token for that profile. The token is shown once.
3. Configure your MCP client to run `target/release/parlour-mcp profile` with `PARLOUR_MCP_URL=https://parlour.7gram.xyz` and `PARLOUR_MCP_TOKEN` set from your secret store. Keep Tailscale connected. The origin takes no path.
4. For job status, run a second entry with `parlour-mcp admin` and `PARLOUR_MCP_SESSION`. Web sessions expire after 30 days; sign out to revoke one early.

Revoke the device token in **Settings → Devices** when testing ends. Never commit either credential or paste it into a thread.

## Verify a change

Run `cargo test -p parlour-mcp` for target validation, tool separation and redaction. Run `mcp_flow` on a new PostgreSQL 17 database (see [FLOW-TESTS](FLOW-TESTS.md)); it needs no network or media. Add a tool only after extending that flow to cover it.
