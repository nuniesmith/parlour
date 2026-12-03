// Review/fix loop (LTV10 discrepancy 1): the library form offers exactly
// the kinds the server accepts, read from the server's own source.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { LIBRARY_KIND_OPTIONS, kindHasNoFolders } from '../src/lib/libraryKinds.ts';

function serverKinds() {
  const src = readFileSync(
    new URL('../../crates/server/src/libraries.rs', import.meta.url),
    'utf8',
  );
  const block = src.match(/pub const LIBRARY_KINDS: &\[&str\] = &\[([^\]]*)\]/);
  assert.ok(block, 'LIBRARY_KINDS not found in libraries.rs');
  return [...block[1].matchAll(/"([a-z]+)"/g)].map((m) => m[1]);
}

test('the form offers exactly the server kinds, in its order', () => {
  assert.deepEqual(
    LIBRARY_KIND_OPTIONS.map((k) => k.value),
    serverKinds(),
  );
});

test('Live TV is offered and Mixed is not', () => {
  const values = LIBRARY_KIND_OPTIONS.map((k) => k.value);
  assert.ok(values.includes('livetv'));
  assert.ok(!values.includes('mixed'));
});

test('only Live TV and radio take no folders', () => {
  assert.equal(kindHasNoFolders('livetv'), true);
  assert.equal(kindHasNoFolders('radio'), true);
  for (const kind of ['movies', 'shows', 'audiobooks', 'ebooks', 'music', 'podcasts']) {
    assert.equal(kindHasNoFolders(kind), false, kind);
  }
  assert.equal(kindHasNoFolders('mixed'), false);
});
