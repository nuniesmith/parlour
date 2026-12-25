# Paying podcasts (P2.0-4)

A listener sends sats to a show from their own Lightning wallet, connected in
the phone app (D53). **Parlour never holds money or keys.** The server keeps
only each profile's history (D54, D154).

Built: the history on the server, and boosts and sats while listening from the
iPhone, iPad and Android apps. **Not yet tried with a real wallet.**

## Boosting a show

You need a wallet that offers Nostr Wallet Connect with NIP-44 encryption. In
the wallet, make a connection for Parlour and **give it a spending limit**. The
wallet enforces that limit, whatever Parlour does.

1. Open a show or an episode whose feed says whom to pay, and press **Boost this
   show**.
2. Paste the wallet's address once. It stays in the phone's secure storage, for
   this profile only.
3. Choose the sats, and a message if you like. The page shows what each
   recipient gets.
4. Press **Boost**, then **Send**. The page then says who was paid.

**What you've sent** lists the profile's payments from every phone. Fire TV has
no wallet, and nothing can be sent while offline.

## Sats while you listen (D156)

It is off until you turn it on for a show, on the page that sends a boost. You
choose the sats a minute and the most a month. Both are the same for every show.

- **Every ten minutes you play, the phone pays for those ten** without asking,
  split as a boost is. Minutes are counted on the clock, so an episode at double
  speed costs half. A pause costs nothing.
- **Less than ten minutes carries over** to the show's next episode.
- **The limit covers everything sent while listening this month (UTC) from this
  phone.** A payment that would pass it isn't made. A payment without an answer
  counts, because the money may have gone. Boosts don't count.
- **What couldn't be sent isn't made up for later.** The page says why the last
  one failed.
- Nothing is sent for a download played without the server.
- Disconnecting the wallet turns it off for every show.

## How the phone pays (D155)

- **Shares.** Recipients marked as a fee get that percentage first. The rest is
  split by the shares, and what rounding leaves goes to the largest one.
- **A node** is paid by keysend, with the show, the message and the name in the
  record that podcast tools read. Not every wallet can do this.
- **A Lightning Address** is asked for an invoice. An invoice for another sum is
  never paid. The message is cut to the length the address accepts.
- **Each share is written down before it is sent.** If the app stops then, or the
  wallet gives no answer in a minute, that share is **unconfirmed**. Nothing
  sends it again. At the next sign-in the phone asks the wallet about it, which
  only works for invoices. It stops asking after 14 days.
- **A wallet's plain refusal** means no money moved, so it counts as not paid.

The rules are in `Boosts.kt` and `Wallet.kt`, the encryption in `Nostr.kt`.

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
