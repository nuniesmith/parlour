// LTV10: the station page's rules (`src/lib/radio.ts`), run with
// `npm test` under plain Node (its type stripping reads the .ts file).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  RESTART_GAP_MS,
  mayRestart,
  nowPlayingText,
  refusalText,
  stationGroups,
  stationSections,
} from '../src/lib/radio.ts';

const stations = [
  { name: 'Harbour FM', group: 'News', favourite: false },
  { name: 'Lighthouse Radio', group: 'oldies', favourite: true },
  { name: 'Night AAC', group: 'Jazz', favourite: true },
  { name: 'Valley', group: null, favourite: false },
  { name: 'Quay Talk', group: 'News', favourite: false },
];

test('groups are named once and sorted', () => {
  assert.deepEqual(stationGroups(stations), ['Jazz', 'News', 'oldies']);
  assert.deepEqual(stationGroups([]), []);
});

test('favourites come first, every station follows, in the server order', () => {
  const { favourites, all } = stationSections(stations, '');
  assert.deepEqual(
    favourites.map((s) => s.name),
    ['Lighthouse Radio', 'Night AAC'],
  );
  assert.equal(all.length, 5);
  assert.equal(all[0].name, 'Harbour FM');
});

test('a group narrows both lists', () => {
  const news = stationSections(stations, 'News');
  assert.deepEqual(news.favourites, []);
  assert.deepEqual(
    news.all.map((s) => s.name),
    ['Harbour FM', 'Quay Talk'],
  );
  assert.deepEqual(
    stationSections(stations, 'Jazz').favourites.map((s) => s.name),
    ['Night AAC'],
  );
});

test('now playing shows a title or nothing', () => {
  assert.equal(nowPlayingText({ title: ' Harbour Band - First Light ' }), 'Harbour Band - First Light');
  assert.equal(nowPlayingText({ title: '   ' }), null);
  assert.equal(nowPlayingText({ title: null }), null);
  assert.equal(nowPlayingText(null), null);
});

test('a failed station is asked for again at most once a minute', () => {
  assert.equal(mayRestart(0, RESTART_GAP_MS), true);
  assert.equal(mayRestart(1000, 1000 + RESTART_GAP_MS - 1), false);
});

test('refusals read as the server says', () => {
  assert.equal(
    refusalText(422, "This channel's sound is OPUS, which the web player can't decode."),
    "This station can't play in your browser. This channel's sound is OPUS, which the web player can't decode.",
  );
  assert.equal(refusalText(404, 'no such channel'), 'This station isn’t available.');
  assert.equal(refusalText(503, 'All tuners / connections for this channel are in use.'), 'All tuners / connections for this channel are in use.');
  assert.equal(refusalText(502, null), 'The station could not be started.');
});

test('Now Playing names a station as radio and a channel as live TV', async () => {
  const { liveSessionLine, liveSessionHref } = await import('../src/lib/radio.ts');
  assert.equal(liveSessionLine('radio'), 'Listening · radio');
  assert.equal(liveSessionLine('livetv'), 'Watching · live TV');
  assert.equal(liveSessionLine(null), 'Watching · live TV');
  assert.equal(liveSessionHref('radio'), '/admin/livetv/radio');
  assert.equal(liveSessionHref('livetv'), '/admin/livetv/channels');
});
