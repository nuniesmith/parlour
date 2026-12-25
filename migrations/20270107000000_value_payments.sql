-- P2.0-4 (D53, D54): what each profile paid to podcasts, as its phone
-- reports it after paying. Parlour never sees the wallet: no keys,
-- invoices, preimages or balances are stored, here or anywhere.
--
-- id            — made by the phone, so a report sent twice counts once.
-- podcast_id, episode_id — null once the show or episode is gone; the
--                 titles stay, so the history still says what was paid.
-- sats          — the sum the wallet confirmed.
-- unconfirmed   — recipients whose payment got no answer from the wallet.
--                 The money may have gone, so nothing retries it. A later
--                 report with the same id can settle it.
CREATE TABLE value_payments (
    id            uuid PRIMARY KEY,
    profile_id    uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    podcast_id    uuid REFERENCES podcasts (id) ON DELETE SET NULL,
    episode_id    uuid REFERENCES podcast_episodes (id) ON DELETE SET NULL,
    show_title    text NOT NULL,
    episode_title text,
    action        text NOT NULL CHECK (action IN ('boost', 'stream')),
    sats          bigint NOT NULL CHECK (sats >= 0),
    paid          integer NOT NULL CHECK (paid >= 0),
    failed        integer NOT NULL CHECK (failed >= 0),
    unconfirmed   integer NOT NULL CHECK (unconfirmed >= 0),
    message       text,
    sent_at       timestamptz NOT NULL,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (paid + unconfirmed > 0)
);
CREATE INDEX value_payments_profile_sent_idx ON value_payments (profile_id, sent_at DESC, id);
CREATE INDEX value_payments_profile_updated_idx ON value_payments (profile_id, updated_at);
CREATE INDEX value_payments_podcast_idx ON value_payments (podcast_id) WHERE podcast_id IS NOT NULL;
CREATE INDEX value_payments_episode_idx ON value_payments (episode_id) WHERE episode_id IS NOT NULL;
