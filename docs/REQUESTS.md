# Requests

Configure TMDB for search. Generate a separate host key with `openssl rand -base64 32`
and store it as `PARLOUR_INTEGRATION_KEY` in the server environment. Keep a
secure copy separate from the database. If the key changes, save the connections again.

In **Server → Integrations**, enter the address the Parlour server can reach,
including any proxy path. Use HTTPS or a trusted private network. Enter the
API key separately, test the connection, then select a root folder and quality
profile and save. Use Radarr for movies and Sonarr for shows. For books,
save both Prowlarr and qBittorrent connections. To replace a mapping,
enter credentials again. Removing a connection doesn't cancel existing downloads.

## Viewers request titles; admins approve them

Open **Requests** and search by title. You need a profile with an unrestricted
library of the selected type. Movies already in that library can't be requested.
A series may be incomplete, so choose just the seasons you need. Specials are
excluded. Sonarr checks for complete seasons before searching. Each season gets
its own status. An overlapping request rejects the whole selection.

Admins see all requests and can change **Approval and request limits** per
account. The defaults are manual approval, five movies and ten seasons over
the preceding 30 days. Zero disables that category. Changes apply to future
submissions. Books share the movie allowance. A decline gives the quota back. Approving a request lets the
worker send it to the configured service, which may start a download.

The iOS, Android and Fire TV apps have **Discover** and **Requests** on Home,
with the same limits. They list only the profile's own requests. On a phone,
admins tap **Review everyone's requests** to approve on this web page inside the
app (D125). Fire TV leaves that out, because the page needs a touch screen.

## Books

Give the profile unrestricted access to an ebook or audiobook library.
Mount its folder at the same absolute path in both services. Only qBittorrent
needs write access. Use a separate incomplete-download directory and enable
DHT for public magnets. Use only material you have permission to download.

Choose Ebooks or Audiobooks in Requests and enter title and author. An admin
selects **Find releases**, checks the release and destination, then chooses
**Approve and download**. This always requires manual review. Prowlarr must
return a v1 info hash and category 7020 (ebook) or 3030 (audio book).
Private tracker links and Usenet downloads are unsupported.

Parlour checks qBittorrent every minute. A missing torrent gets ten minutes
to appear. Check the client before retrying a failure. Available means the
download finished at the selected path. Parlour queues an audiobook scan;
ebooks are delivered to disk only because Parlour has no ebook catalogue.

## Check progress

Use **Refresh** to update the list. Parlour checks for approved work every
15 seconds. It checks processing items every 15 minutes. **Available** means
the service reports a file or complete season; the library scan may still be
pending. **No releases** means no corresponding file or queue entry was found;
Parlour searches again after 24 hours. For a failure, check the connection and
service logs before retrying. **Blocklist and search again** removes the
matching blocked download from the client, blocklists that release and sends
a new search. It asks for confirmation and checks the queue again first.

## Connect import events

Set `PARLOUR_WEBHOOK_TOKEN` to a separate random value, restart Parlour,
and add a POST webhook under Settings → Connect in each service. Use your
HTTPS Parlour address followed by `/api/v1/webhooks/sonarr` or
`/api/v1/webhooks/radarr`. Set the custom header `X-Parlour-Token` to the
same value. Do not put it in the URL. Without a token both endpoints reject
requests. Enable grab, import, upgrade and download failure where supported.
Use Test before saving. Test events do not update requests.

**Available** means the provider reported delivery. The requesting profile
can see the alert before the scan finishes or playback is possible. Dismissing
it leaves the request history intact. A Sonarr import can cover just one
episode of the named season. Check the library after scanning and matching.

For books, qBittorrent must report completion in the approved destination.
A wrong destination fails the request. Check the files and select a release
again. Audiobooks need a successful scan before they appear in the catalog.
Ebooks stay on disk and do not trigger a scan.

On restart Parlour
checks active requests against files, queue and recent history before dispatch.
It repeats that read-only check every five minutes between webhooks. Refresh
Requests to see warnings. Admins see the service reason and can blocklist;
viewers see that an administrator needs to intervene, without service paths.

## Discord

Build with `cargo build --release -p parlour-server --features discord` or
`docker build --build-arg PARLOUR_FEATURES=discord -t parlour-discord .`.
The default build omits the bot. Use a dedicated Discord application: startup
replaces that application's guild commands. Invite it to one Discord server
with the `bot` and `applications.commands` scopes. No privileged intents or
administrator privileges are needed.

Set these on the Parlour process and restart:

- `PARLOUR_DISCORD_TOKEN`: the bot token, supplied as a secret. Without it
  Parlour runs normally with the bot off.
- `PARLOUR_DISCORD_GUILD`: the numeric Discord server ID.
- `PARLOUR_DISCORD_PROFILES`: a JSON object mapping Discord user IDs to
  Parlour profile IDs, for example
  `{"123456789012345678":"11111111-2222-4333-8444-555555555555"}`.
  Use Discord developer mode to copy IDs. The signed-in account can find
  its own profile IDs at `/api/v1/profiles`. Check each pairing before
  enabling it. Remove a pairing and restart to revoke access.

Commands work only in the configured server. Replies are visible only to
the caller. Discord still receives the command and reply. A disabled account
or a profile with a PIN cannot use the bot. Even admins see only the linked
profile. Keep moderation and release selection in the web app.

- `/library title:Odyssey` searches available catalogue titles within the
  profile's library grants and rating limits.
- `/request kind:Movie title:Arrival` lists matches. Repeat with the chosen
  ID, for example `/request kind:Movie title:tmdb:329865`, to submit.
  For Series include `seasons:1,3` on submission. For Ebook or Audiobook,
  entering title and author submits directly for manual review.
- `/queue` shows up to 20 recent outstanding requests. `/downloads` shows
  processing requests and generic warnings, without service paths or transfer
  percentages. Check Requests on the web for completed titles.

Before retiring the old bots, try an unlinked account, two different linked
profiles, a duplicate request and a selected season in a test guild. Confirm
that a submission appears once on the web and no other member sees the reply.
