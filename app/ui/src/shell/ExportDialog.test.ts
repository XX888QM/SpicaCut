import test from 'node:test';
import assert from 'node:assert/strict';
import { fpsOf, outSize, ratioOf, badRange, everySeconds, parseTime, showTime } from './exportValues.ts';

test('导出跟草稿的整数和分数帧率，切换时间线重新计算', () => {
  const steps = [23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 120];
  for (const n of [24, 25, 30, 48, 50, 60, 120]) assert.equal(fpsOf(n, 1, steps), n);
  assert.equal(fpsOf(24000, 1001, steps), 23.976);
  assert.equal(fpsOf(30000, 1001, steps), 29.97);
  assert.equal(fpsOf(60000, 1001, steps), 59.94);
  assert.equal(fpsOf(18, 1, steps), 18);
});

test('自定义宽高比、短边和帧数边界', () => {
  assert.deepEqual(outSize(1080, 1920, '480p', '16:9'), { width: 854, height: 480 });
  assert.deepEqual(outSize(1080, 1920, '1080p', '1:1'), { width: 1080, height: 1080 });
  assert.deepEqual(ratioOf('2.39:1'), [2.39, 1]);
  for (const r of ['5:1', '0:0', '1:5', 'bad', '-1:1']) assert.equal(ratioOf(r), null);
  assert.deepEqual(everySeconds(1_500_000, 0.5), [0, 500_000, 1_000_000]);
  assert.equal(everySeconds(10_000_000_000, 0.5).length, 201, '超限要提醒，不能悄悄截成 200 帧');
});

test('入出点精确到微秒，支持按用户顺序拼接，最多一百段', () => {
  for (const us of [0, 1, 33367, 2997000, 60e6, 3600e6 + 25]) assert.equal(parseTime(showTime(us)), us);
  assert.equal(parseTime('1:05.5'), 65500000);
  assert.equal(parseTime('1:00:05'), 3605000000);
  for (const s of ['', '1::2', '-1', '1:2:3:4', 'Infinity']) assert.equal(parseTime(s), null);
  assert.equal(badRange([[3, 9], [1, 7]], 10), null);
  assert.equal(badRange([[0, 1], [1, 1]], 10), 2);
  assert.equal(badRange([[0, 12]], 10), 1);
  assert.equal(badRange([], 10), 0);
  assert.equal(badRange(Array(100).fill([0, 1]), 10), null);
  assert.equal(badRange(Array(101).fill([0, 1]), 10), 0);
});
