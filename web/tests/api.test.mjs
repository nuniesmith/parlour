// What a page gets when the server is away, or the sign-in has ended.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { api, apiOnceBack, askAs, onSignedOut } from '../src/lib/api.ts';

const AWAY = { status: 0, data: null, error: "Parlour can't be reached." };
const json = (status, body) => new Response(JSON.stringify(body), { status });

/** Answers each request with the next of `answers`; returns what was asked. */
function server(t, ...answers) {
  const asked = [];
  t.mock.method(globalThis, 'fetch', async (path) => {
    asked.push(path);
    const answer = answers.length > 1 ? answers.shift() : answers[0];
    if (answer instanceof Error) throw answer;
    return answer;
  });
  return asked;
}

test('a server that is away is an answer', async (t) => {
  const cut = json(200, {});
  t.mock.method(cut, 'json', async () => {
    throw new TypeError('network error');
  });
  server(
    t,
    new TypeError('Failed to fetch'),
    new Response('<h1>Bad Gateway</h1>', { status: 502 }),
    cut,
    json(502, { error: { message: 'The provider refused.' } }),
    new Response('oops', { status: 500 }),
    new Response(null, { status: 204 }),
  );
  assert.deepEqual(await api('/a'), AWAY);
  assert.deepEqual(await api('/a'), AWAY, "the proxy's own page");
  assert.deepEqual(await api('/a'), AWAY, 'an answer that broke off');
  assert.deepEqual(await api('/a'), { status: 502, data: null, error: 'The provider refused.' });
  assert.deepEqual(await api('/a'), { status: 500, data: null, error: 'HTTP 500' });
  assert.deepEqual(await api('/a'), { status: 204, data: null, error: null });
});

test('an ended sign-in is told from a wrong PIN', async (t) => {
  let ended = 0;
  onSignedOut(() => ended++);
  const no = () => json(401, { error: { message: 'no' } });
  const settle = () => new Promise((done) => setImmediate(done));

  askAs('me');
  const asked = server(t, no(), json(200, {}), no(), no());
  await api('/select');
  await settle();
  assert.equal(ended, 0, 'still signed in');
  await api('/films');
  await settle();
  assert.equal(ended, 1);
  assert.deepEqual(asked, ['/select', '/api/v1/auth/me', '/films', '/api/v1/auth/me']);

  askAs(null);
  server(t, no(), no());
  await api('/login');
  await settle();
  assert.equal(ended, 1, 'nobody was signed in');
});

test('a server that starts again is waited for', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  /** Lets `ms` pass, two seconds at a time. */
  const pass = async (ms) => {
    for (let at = 0; at < ms; at += 2000) {
      await new Promise((done) => setImmediate(done));
      t.mock.timers.tick(2000);
    }
  };
  const gone = new TypeError('Failed to fetch');

  let asked = server(t, gone, gone, json(200, { name: 'News' }));
  let answer = apiOnceBack('/channel', () => true);
  await pass(4000);
  assert.deepEqual((await answer).data, { name: 'News' });
  assert.equal(asked.length, 3);

  asked = server(t, gone);
  answer = apiOnceBack('/channel', () => asked.length < 2);
  await pass(4000);
  assert.deepEqual(await answer, AWAY);
  assert.equal(asked.length, 2, 'another channel was chosen');

  asked = server(t, gone);
  answer = apiOnceBack('/channel', () => true);
  await pass(62_000);
  assert.deepEqual(await answer, AWAY);

  asked = server(t, json(404, {}));
  await apiOnceBack('/channel', () => true);
  assert.equal(asked.length, 1, 'a refusal is an answer');
});
