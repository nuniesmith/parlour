// T24 (D65): the playback quality meter and the start estimate
// (`src/lib/qoe.ts`), run with `npm test` under plain Node.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { MAX_PLAY_STEP_MS, QoeMeter, startEstimateBps } from '../src/lib/qoe.ts';

test('the start estimate is the device’s last measurement, else the browser’s guess', () => {
  assert.equal(startEstimateBps(35_000, 10), 35_000_000, 'a measurement beats the guess');
  assert.equal(startEstimateBps(null, 10), 10_000_000);
  assert.equal(startEstimateBps(undefined, 1.45), 1_450_000);
  assert.equal(startEstimateBps(0, 0), null);
  assert.equal(startEstimateBps(-1, Number.NaN), null);
  assert.equal(startEstimateBps(null, undefined), null);
});

test('a session that never played reports no startup and nothing else', () => {
  const m = new QoeMeter();
  m.asked(0);
  assert.deepEqual(m.report(5_000, 4_000_000), {
    startup_ms: null,
    played_ms: 0,
    rebuffer_count: 0,
    rebuffer_ms: 0,
    switch_count: 0,
    dropped_frames: null,
    total_frames: null,
    avg_bitrate_kbps: null,
    bandwidth_kbps: null,
    recoveries: 0,
    error: null,
  });
});

test('startup runs from the first ask to the first frame', () => {
  const m = new QoeMeter();
  m.asked(1_000);
  m.asked(1_500); // the play event after a Resume click: the click stands
  m.waiting(1_600, false); // before the first frame: startup, not a stall
  m.playing(2_250.4);
  m.playing(9_000); // later frames don't move it
  const r = m.report(10_000, null);
  assert.equal(r.startup_ms, 1_250);
  assert.equal(r.rebuffer_count, 0);
});

test('a frame with no ask before it has no startup to report', () => {
  const m = new QoeMeter();
  m.playing(100);
  assert.equal(m.report(200, null).startup_ms, null);
});

test('stalls after the first frame count, and their time', () => {
  const m = new QoeMeter();
  m.asked(0);
  m.playing(500);
  m.waiting(10_000, false);
  m.waiting(10_500, false); // still the same stall
  m.playing(12_000);
  m.waiting(20_000, false);
  m.playing(20_250);
  const r = m.report(30_000, null);
  assert.equal(r.rebuffer_count, 2);
  assert.equal(r.rebuffer_ms, 2_250);
});

test('a seek’s own wait isn’t a stall, and a seek or pause ends one', () => {
  const m = new QoeMeter();
  m.asked(0);
  m.playing(100);
  m.waiting(1_000, true); // seeking
  m.playing(3_000);
  assert.equal(m.report(3_000, null).rebuffer_count, 0);
  m.waiting(5_000, false);
  m.interrupted(6_000); // the viewer seeks away
  m.playing(9_000);
  const r = m.report(10_000, null);
  assert.equal(r.rebuffer_count, 1);
  assert.equal(r.rebuffer_ms, 1_000, 'counted to the seek, not to the next frame');
});

test('a stall still going at the report counts up to then, and goes on', () => {
  const m = new QoeMeter();
  m.asked(0);
  m.playing(0);
  m.waiting(1_000, false);
  assert.equal(m.report(4_000, null).rebuffer_ms, 3_000);
  m.playing(5_000);
  assert.equal(m.report(6_000, null).rebuffer_ms, 4_000);
});

test('played time is small steps forward of the playhead', () => {
  const m = new QoeMeter();
  assert.equal(m.playhead(0, false), 0, 'the first reading only sets the start');
  assert.equal(m.playhead(250, false), 250);
  assert.equal(m.playhead(500, false), 250);
  assert.equal(m.playhead(60_000, false), 0, 'a jump forward is a seek');
  assert.equal(m.playhead(60_250, false), 250);
  assert.equal(m.playhead(30_000, false), 0, 'a jump back is a seek');
  assert.equal(m.playhead(30_100, true), 0, 'nothing plays while seeking');
  assert.equal(m.playhead(30_100 + MAX_PLAY_STEP_MS, false), MAX_PLAY_STEP_MS);
  m.jumped();
  assert.equal(m.playhead(500_000, false), 0, 'after a jump the next reading starts afresh');
  assert.equal(m.playhead(500_200, false), 200);
  assert.equal(m.report(0, null).played_ms, 250 + 250 + 250 + MAX_PLAY_STEP_MS + 200);
});

test('rung switches are changes after the first rung', () => {
  const m = new QoeMeter();
  m.levelSwitched(2);
  m.levelSwitched(2); // a reload going back to the same rung
  m.levelSwitched(1);
  m.levelSwitched(3);
  assert.equal(m.report(0, null).switch_count, 2);
});

test('the average bitrate is the bits loaded over the media seconds they hold', () => {
  const m = new QoeMeter();
  m.segment(1_500_000, 6); // 2 Mbit/s
  m.segment(3_000_000, 6); // 4 Mbit/s
  m.segment(0, 6); // ignored
  m.segment(500, 0); // ignored
  assert.equal(m.report(0, null).avg_bitrate_kbps, 3_000);
});

test('the bandwidth counts only once segments have been measured', () => {
  const m = new QoeMeter();
  m.segment(1_000_000, 4);
  assert.equal(m.measured(), false);
  assert.equal(m.report(0, 9_000_000).bandwidth_kbps, null, 'one segment: still the starting guess');
  m.segment(1_000_000, 4);
  assert.equal(m.measured(), true);
  assert.equal(m.report(0, 9_000_400).bandwidth_kbps, 9_000);
  assert.equal(m.report(0, null).bandwidth_kbps, null);
  assert.equal(m.report(0, Number.NaN).bandwidth_kbps, null);
  assert.equal(m.report(0, 0).bandwidth_kbps, null);
});

test('frame counts survive the browser starting them again on a reload', () => {
  const m = new QoeMeter();
  m.frames(2, 1_000);
  m.frames(5, 2_400);
  m.frames(0, 120); // the media loaded again: counts started over
  m.frames(1, 600);
  const r = m.report(0, null);
  assert.equal(r.dropped_frames, 6);
  assert.equal(r.total_frames, 3_000);
  m.frames(Number.NaN, 700);
  assert.equal(m.report(0, null).total_frames, 3_000, 'a bad reading is skipped');
});

test('recoveries count, and the first error stands', () => {
  const m = new QoeMeter();
  m.recovered();
  m.recovered();
  m.failed('networkError: fragLoadError', 0);
  m.failed('mediaError: bufferAppendError', 0);
  const r = m.report(0, null);
  assert.equal(r.recoveries, 2);
  assert.equal(r.error, 'networkError: fragLoadError');
});

test('a stall ends where playback gives up', () => {
  const m = new QoeMeter();
  m.asked(0);
  m.playing(500);
  m.waiting(10_000, false);
  m.failed('networkError: fragLoadError', 70_000);
  // The message stays up for minutes before the page is left: that is
  // no wait.
  const r = m.report(400_000, null);
  assert.equal(r.rebuffer_count, 1);
  assert.equal(r.rebuffer_ms, 60_000);
});

test('the admin’s labels read plainly', async () => {
  const { deliveryLabel, droppedLabel, rateLabel, secondsLabel, stallsLabel } = await import(
    '../src/lib/qoe.ts'
  );
  assert.equal(secondsLabel(1234), '1.2 s');
  assert.equal(secondsLabel(45_600), '46 s');
  assert.equal(secondsLabel(null), '—');
  assert.equal(secondsLabel(3), '< 0.1 s', 'a stream ready before the viewer pressed play');
  assert.equal(secondsLabel(100), '0.1 s');
  assert.equal(stallsLabel(0, 0), 'None');
  assert.equal(stallsLabel(2, 3_400), '2 · 3.4 s');
  assert.equal(droppedLabel(null, null), '—');
  assert.equal(droppedLabel(0, 0), '—');
  assert.equal(droppedLabel(0, 1_000), '0 %');
  assert.equal(droppedLabel(1, 100_000), '< 0.1 %');
  assert.equal(droppedLabel(30, 1_000), '3.0 %');
  assert.equal(rateLabel(4_200), '4.2 Mbps');
  assert.equal(rateLabel(850), '850 kbps');
  assert.equal(rateLabel(812_345), '812 Mbps', 'a fast link needs no decimal');
  assert.equal(rateLabel(null), '—');
  assert.equal(deliveryLabel('file', 'DirectPlay'), 'Direct play');
  assert.equal(deliveryLabel('hls', 'Remux'), 'Remux');
  assert.equal(deliveryLabel('hls', 'Transcode'), 'Remux, sound converted');
  assert.equal(deliveryLabel(null, null), '—');
});
