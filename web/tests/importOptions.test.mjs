// R21-02: Apply sends what the last check reported on
// (`src/lib/importOptions.ts`), run with `npm test` under plain Node.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { importOptions, sameOptions } from '../src/lib/importOptions.ts';

test('folders become trimmed paths per library, empty libraries omitted', () => {
  assert.deepEqual(importOptions({ Films: ' /media/a \n\n/media/b\n', Shows: '  \n', Books: undefined }), {
    library_paths: { Films: ['/media/a', '/media/b'] },
  });
});

test('a changed folder no longer matches the checked options', () => {
  const checked = importOptions({ Films: '/media/a' });
  assert.equal(sameOptions(checked, importOptions({ Films: '/media/b' })), false);
  assert.equal(sameOptions(checked, importOptions({ Films: '/media/a', Shows: '/media/s' })), false);
  assert.equal(sameOptions(checked, importOptions({})), false);
});

test('edits that import the same thing still match', () => {
  const checked = importOptions({ Films: '/media/a', Shows: '/media/s' });
  assert.equal(sameOptions(checked, importOptions({ Shows: ' /media/s\n', Films: '/media/a\n\n', Books: '' })), true);
  assert.equal(sameOptions(importOptions({}), importOptions({ Films: '   ' })), true);
});
