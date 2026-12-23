# Parlour web UI

SvelteKit 2 / Svelte 5, built as a **static SPA** (`adapter-static`,
`ssr = false`) and embedded in the Rust server binary.

## Develop

```sh
npm install
npm run build    # outputs build/ for the server to embed
npm run check    # svelte-check: 0 errors, 0 warnings
npm test         # DOM-free rules (tests/*.test.mjs) under node --test
```

`npm test` needs Node 22.18 or later: Node's own type stripping reads
the `.ts` modules the tests import, so no test framework is installed.

To see a change against a real server, point the server at the build
folder and reload the page after each `npm run build`:

```sh
PARLOUR_WEB_DIR=web/build cargo run -p parlour-server   # from the repo root
```

The server needs `PARLOUR_DATABASE_URL`; see [CONTRIBUTING](../CONTRIBUTING.md).
`npm run dev` serves the pages alone. It has no proxy to the API, so
sign-in doesn't work there.
