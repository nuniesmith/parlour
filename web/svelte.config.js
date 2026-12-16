import adapter from '@sveltejs/adapter-static';

/** @type {import('@sveltejs/kit').Config} */
const config = {
  kit: {
    // Static SPA: the Parlour server binary embeds this build output.
    adapter: adapter({ fallback: 'index.html' }),
    // T9 (D86): a meta policy that pins the page's one inline script by
    // hash. The server's header policy (`http.rs`) covers the rest.
    csp: { mode: 'hash', directives: { 'script-src': ['self'] } },
  },
};

export default config;
