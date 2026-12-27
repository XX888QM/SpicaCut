import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseTime, snapTime, timeOf } from './timing.ts';

test('秒或时间码，分数帧率按真正的帧时长换回', () => {
  assert.equal(parseTime(' 2.5 ', 30), 2500000);
  assert.equal(parseTime('00:00:02:15', 30), 2500000);
  assert.equal(parseTime('02:15', 30), 2500000);
  assert.equal(parseTime('00:01:00:00', 30000 / 1001), 60060000);
  assert.equal(parseTime('0:00:00:119', 120), 991667);
  for (const bad of ['', ' ', '0::1', ':2', '1:', '0:0:0:0:0', '60:1', '60:00:00', '1:30', '2.2:1', '-3', '0x12', '1e3', '9'.repeat(400)]) {
    assert.equal(parseTime(bad, 30), null, bad);
  }
});

test('按 30 和 29.97 帧输入、提交并按播放器规则回读，不会倒退一帧', () => {
  assert.equal(parseTime('00:00:00:01', 30), 33334);
  for (const fps of [30, 30000 / 1001]) {
    for (const n of [0, 1, 2, 29, 30, 1799, 123456]) {
      const s = Math.floor(n / 30);
      const input = [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60, n % 30].join(':');
      const us = parseTime(input, fps)!;
      assert.equal(snapTime(us, fps), timeOf(n, fps));
      assert.equal(Math.floor(snapTime(us, fps) / 1e6 * fps + 1e-6), n);
    }
  }
});
