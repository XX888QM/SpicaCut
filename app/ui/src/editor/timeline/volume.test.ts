import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clearVolumeOps, fadeGain, heardAt, keyLevel, levelAtY, lineY, localOf, momentOf, VOLUME_MAX } from './volume.ts';
import type { Clip } from '../types';

const S = 1_000_000;
test('音量关键帧立方根插值、缓动、停住（数照 crates/audio/src/envelope.rs）', () => {
  const keys = [{ at: S, value: 1 }, { at: 3 * S, value: 0.125 }, { at: 5 * S, value: 1, ease: 'ease_in' }, { at: 7 * S, value: 0 }];
  assert.equal(keyLevel(keys, 0), 1);
  assert.equal(keyLevel([], 3), 1);
  assert.ok(Math.abs(keyLevel(keys, 2 * S) - 0.421875) < 1e-6);
  assert.equal(keyLevel(keys, 3 * S), 0.125);
  assert.ok(Math.cbrt(keyLevel(keys, 6 * S)) > 0.5, '先慢后快：走一半时还不到一半');
  assert.equal(keyLevel(keys, 9 * S), 0);
  const hold = [{ at: 0, value: 0.5, ease: 'hold' }, { at: S, value: 1 }];
  assert.ok(Math.abs(keyLevel(hold, S - 1) - 0.5) < 1e-12);
  assert.equal(keyLevel(hold, S), 1);
});
test('淡入淡出：直线、加起来比片段长就按比例缩（fade_gain 的数）', () => {
  assert.equal(fadeGain(0.5, 10, 1, 2), 0.5);
  assert.equal(fadeGain(9, 10, 1, 2), 0.5);
  assert.equal(fadeGain(5, 10, 1, 2), 1);
  assert.equal(fadeGain(5, 10, 10, 10), 1);
});
test('高度和音量换得回来，0 dB 附近吸住，0 在最底下、最上面是 +20 dB', () => {
  for (const v of [0.001, 0.25, 0.5, 2, 7]) assert.ok(Math.abs(levelAtY(lineY(v, 80), 80) - v) < 1e-9 || v === 1);
  assert.equal(lineY(0, 80), 80);
  assert.equal(lineY(VOLUME_MAX, 80), 0);
  assert.equal(levelAtY(lineY(1, 80) + 2, 80), 1);
});
test('片段里的时间和素材时间：常速、倒放', () => {
  const c = { id: 'a', start: 5 * S, src_in: 2 * S, src_out: 6 * S, source: { type: 'audio', path: 'a' } } as Clip;
  assert.equal(momentOf(c, 4 * S, S), 3 * S);
  assert.equal(localOf(c, 4 * S, 3 * S), S);
  const r = { ...c, reverse: true };
  assert.equal(momentOf(r, 4 * S, S), 5 * S);
  assert.equal(localOf(r, 4 * S, 5 * S), S);
  const f = { ...c, audio: { volume: 2, fade_in: 2 * S, fade_out: 0, denoise: false }, keyframes: {} };
  assert.ok(Math.abs(heardAt(f, 4 * S, S, [{ at: 0, value: 0.5 }]) - 0.5) < 1e-9);
});

test('4 秒音频在 1、3 秒打点后从 2 秒切开，清点保留立方根插值，按片段清理窗口外的点', () => {
  const keyframes = { volume: [{ at: S, value: 1 }, { at: 3 * S, value: 0.125 }] };
  for (const start of [0, 2 * S]) {
    const c: Clip = { id: 'a' + start, start, src_in: start, src_out: start + 2 * S, source: { type: 'audio', path: 'a' }, keyframes };
    assert.deepEqual(clearVolumeOps(c, 2 * S, 2 * S), [
      { op: 'set', clip: c.id, path: '/keyframes/volume', value: [] },
      { op: 'set', clip: c.id, path: '/audio/volume', value: 0.421875 },
    ]);
  }
});
