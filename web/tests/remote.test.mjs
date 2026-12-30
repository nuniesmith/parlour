// This browser as the remote of a TV (D190, `src/lib/remote.svelte.ts`). The
// phone apps' `RemoteTest.kt` holds the same rules to more cases.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { compileModule } from 'svelte/compiler';

// What Vite does for the app: it compiles the runes, and finds './api'.
registerHooks({
  resolve: (name, from, next) => next(name === './api' ? './api.ts' : name, from),
  load(url, context, next) {
    if (!url.endsWith('.svelte.ts')) return next(url, context);
    const plain = stripTypeScriptTypes(readFileSync(fileURLToPath(url), 'utf8'));
    const source = compileModule(plain, { generate: 'server' }).js.code;
    return { format: 'module', source, shortCircuit: true };
  },
});
const { remote } = await import('../src/lib/remote.svelte.ts');

const film = {
  title: 'The Long Quay',
  position_ms: 60_000,
  duration_ms: 5_400_000,
  paused: false,
  loading: false,
  next: false,
};
const tv = (playing) => ({ id: 't', name: 'Living room', playing });
const settle = () => new Promise((done) => setImmediate(done));

/** Chooses a TV that plays `playing`. Each request waits in `asked` to be answered. */
function chosen(t, playing) {
  let now = 0;
  const asked = [];
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(performance, 'now', () => now);
  t.mock.method(globalThis, 'fetch', (_, { body }) => {
    const { promise, resolve } = Promise.withResolvers();
    const answer = async (data, status = 200) => {
      resolve(new Response(JSON.stringify(data), { status }));
      await settle();
    };
    asked.push({ order: body && JSON.parse(body), answer });
    return promise;
  });
  globalThis.document = { visibilityState: 'visible' };
  remote.take(tv(playing));
  const pass = async (ms) => {
    now += ms;
    t.mock.timers.tick(ms);
    await settle();
  };
  t.after(() => remote.forget());
  return { asked, pass };
}

test('a link to a player plays on the TV, with its edition and playlist', async (t) => {
  const { asked } = chosen(t, null);
  const link = (route, search) => remote.opens(route, 'x', new URLSearchParams(search));
  assert.equal(link('/item/[id]'), false);
  assert.equal(link('/watch/[id]', 'preview=1'), false, 'a cut is tried where it is made');
  assert.equal(link('/watch/[id]', 'file=f&playlist=p'), true);
  await settle();
  await asked[0].answer(tv(film));
  assert.equal(remote.tv.playing.title, 'The Long Quay');
  assert.equal(link('/watch/live/[id]'), true);
  await settle();
  assert.deepEqual(asked.map((a) => a.order), [
    { action: 'watch', item_id: 'x', file_id: 'f', playlist_id: 'p' },
    { action: 'tune', channel_id: 'x' },
  ]);
  await asked[1].answer(tv(null));
  remote.leave();
  assert.equal(link('/watch/[id]'), false);
});

test('buttons show at once, go in turn, and no older answer undoes them', async (t) => {
  const { asked, pass } = chosen(t, film);
  t.after(remote.follow());
  remote.toggle();
  remote.skip(30);
  await asked[0].answer([tv(film)]);
  const shown = () => [remote.tv.playing.paused, remote.place()];
  assert.deepEqual(shown(), [true, 90_000], 'asked before the buttons were pressed');
  assert.deepEqual(asked.slice(1).map((a) => a.order), [{ action: 'pause' }]);
  await asked[1].answer(tv({ ...film, paused: true }));
  assert.deepEqual(shown(), [true, 90_000], 'the second is still on its way');
  await pass(2_000);
  await asked[3].answer([tv({ ...film, paused: true })]);
  assert.deepEqual(shown(), [true, 90_000], 'and what it is asked meanwhile');
  assert.deepEqual(asked[2].order, { action: 'seek', position_ms: 90_000 });
  await asked[2].answer(tv({ ...film, position_ms: 90_500 }));
  await pass(1_000);
  assert.deepEqual(shown(), [false, 91_500], 'what the TV says itself, and on from there');
  await pass(1_000);
  remote.toggle();
  await settle();
  await asked[5].answer(tv({ ...film, paused: true }));
  await asked[4].answer([tv(film)]);
  assert.equal(remote.tv.playing.paused, true, 'asked before the button, answered after the TV');
});

test('a TV that does nothing is named, and one that went off is let go of', async (t) => {
  const { asked, pass } = chosen(t, film);
  remote.toggle();
  await settle();
  await asked[0].answer({ error: { message: "that TV isn't answering" } }, 404);
  assert.match(remote.problem, /^Living room isn’t answering/);
  const before = remote.changes;
  t.after(remote.follow());
  await asked[1].answer([tv(film)]);
  assert.equal(remote.tv.playing.paused, false);
  assert.match(remote.problem, /isn’t answering/, 'gone before anyone could read it');
  await pass(6_000);
  await asked[2].answer([]);
  assert.deepEqual([remote.tv, remote.problem], [null, 'Living room is no longer on.']);
  assert.equal(remote.changes, before + 1);
});
