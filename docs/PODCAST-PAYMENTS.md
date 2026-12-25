# Paying podcasts (P2.0-4)

A listener sends sats to a show from their own Lightning wallet, connected in
the phone app (D53). **Parlour never holds money or keys.** The server keeps
only each profile's history (D54, D154).

Built so far: the history on the server. The wallet in the apps comes next.
Nothing can be paid until then.

## What the server keeps

One row in `value_payments` for each payment, reported by the phone after it
paid:

| Field | What |
|---|---|
| `id` | Made by the phone. A report sent twice counts once |
| `podcast_id`, `episode_id` | Null once the show or episode is gone |
| `show_title`, `episode_title` | Kept, so the history can still be read then |
| `action` | `boost`, or `stream` for sats sent while listening |
| `sats` | The sum the wallet confirmed |
| `paid`, `failed`, `unconfirmed` | How many recipients got their share, didn't, or are unknown |
| `message` | At most 500 characters |

No keys, invoices, preimages or balances are stored, and the server can't
check a report: it is the phone's word.

**Unconfirmed** means the wallet gave no answer, so the money may have gone.
Nothing sends it again by itself. When the phone learns more, it reports the
same `id` with fewer unconfirmed recipients. A late copy of the first report
doesn't undo that.

**A report is never lost to access rules.** If the profile can no longer reach
the show, the payment is kept with the phone's title and without a link.

## API

- `POST /api/v1/value/payments` keeps one report. 201 when new, 200 when it was
  known, 409 when the id is another profile's.
- `GET /api/v1/value/payments?podcast_id=&before=&before_id=&limit=` answers this
  profile's payments, newest first, with `total_sats` and `month_sats` (UTC). For
  the next page, send the last row's `sent_at` and `id`.
- `GET /api/v1/sync` carries new and changed rows in `payments`.

Who can be paid is in a show's and an episode's `value`
([Podcasting 2.0 data](AUDIOBOOKS-PODCASTS.md)).

Payments travel in exports and nightly backups, from format version 6
([format](IMPORT-EXPORT.md)).
