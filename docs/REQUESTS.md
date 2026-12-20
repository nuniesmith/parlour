# Requests

Configure TMDB for search. Generate a separate host key with `openssl rand -base64 32`
and store it as `PARLOUR_INTEGRATION_KEY` in the server environment. Keep a
secure copy separate from the database. If the key changes, save the connections again.

In **Server → Integrations**, enter the address the Parlour server can reach,
including any proxy path. Use HTTPS or a trusted private network. Enter the
API key separately, test the connection, then select a root folder and quality
profile and save. Use Radarr for movies and Sonarr for shows. The optional
Prowlarr and qBittorrent checks report connectivity only. To replace a mapping,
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
submissions. A decline gives the quota back. Approving a request lets the
worker send it to the configured service, which may start a download.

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

The requesting profile sees an alert within a minute. Dismissing it leaves
the request history intact. A Sonarr import means an episode is available
in the named season, not that every episode has arrived. On restart Parlour
checks active requests against files, queue and recent history before dispatch.
It repeats that read-only check every five minutes between webhooks. Refresh
Requests to see warnings. Admins see the service reason and can blocklist;
viewers see that an administrator needs to intervene, without service paths.
