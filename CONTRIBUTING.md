# Contributing to Parlour

Test results, bug reports, feature requests and code are all welcome.

## Report something

[Open an issue](https://github.com/nuniesmith/parlour/issues/new/choose) and
pick the form that fits. Before you paste logs or screenshots, remove
passwords, API keys, private addresses, and links with a `token` in them.

**Security problems:** don't put the details in a public issue. Open one that
says only that you found a security problem, and the maintainer will arrange a
private way to talk.

## Before you write code

- For anything bigger than a small fix, **open an issue first**.
  [DECISIONS.md](docs/DECISIONS.md) lists what is already settled. If your
  change needs one of those to change, say so in the issue.
- **Clean-room rule.** Never copy code, artwork or wording from Emby, Jellyfin
  or Silo, and don't translate their code into another language. Describing how
  they behave is fine.
- Contributions are under the [MIT licence](LICENSE).
- AI tools are fine. You answer for the result, so run it and read it first.
  [AGENTS.md](AGENTS.md) has the instructions agents follow here; its notes
  about Oryx, Sullivan and Princess are for the maintainer's own machines.

## Set up

You need stable Rust, Node 22.18 or later, PostgreSQL 17, and `ffmpeg` with
`ffprobe` on your `PATH`.

Build the web UI, start a throwaway database, then run the server:

```sh
npm ci --prefix web
npm run build --prefix web

docker run -d --name parlour-dev-pg -p 127.0.0.1:55433:5432 \
  -e POSTGRES_USER=parlour -e POSTGRES_HOST_AUTH_METHOD=trust postgres:17

PARLOUR_DATABASE_URL='postgres://parlour@127.0.0.1:55433/parlour?sslmode=disable' \
PARLOUR_WEB_DIR=web/build \
PARLOUR_ADMIN_USER=admin PARLOUR_ADMIN_PASSWORD=dev-only-password \
cargo run -p parlour-server
```

Open <http://localhost:8585>. After a web change, build it again and reload the
page. The server runs new migrations when it starts.

The Android, Fire TV and iOS builds are in the
[client guide](clients/README.md).

## Check your change

CI runs these on every pull request:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

cd web && npm test && npm run check && npm run build
```

The end-to-end tests run a real server against a real Postgres, and CI doesn't
run most of them on pull requests. Run the ones your change touches, as
[FLOW-TESTS.md](docs/FLOW-TESTS.md) describes. Changes to the apps need
`gradle jvmTest` and the phone tests from the client guide.

## Open the pull request

- One subject per pull request, on its own branch.
- Say what changes for someone using Parlour, and **what you ran to check it**.
  For a visible change, add a screenshot.
- Say what you couldn't check, such as a GPU or a device you don't own.
- Update the docs, and the task in [TODO.md](TODO.md) if there is one.
- Never edit a migration that is already on `main`; add a new one.

The maintainer merges. A merge updates the maintainer's own server right away,
so a pull request can wait a while for a good moment.
