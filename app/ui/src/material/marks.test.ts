import assert from 'node:assert/strict';
import { test } from 'node:test';
import { clampMarks, marksOf, NO_MARKS } from './marks.ts';

test('素材清单里存的入出点读回来数值一致；老清单（没这两项）是没标过', () => {
  assert.deepEqual(marksOf({ kind: 'video', duration: 10_000_000, markIn: 2_500_000, markOut: 7_000_001 }), { from: 2_500_000, to: 7_000_001 });
  assert.deepEqual(marksOf({ kind: 'video', duration: 10_000_000 }), NO_MARKS);
  assert.deepEqual(marksOf({ kind: 'video', duration: 10_000_000, markOut: 4 }), { from: null, to: 4 });
});

test('文件换了时长变短：越界的收回，入点不在出点前面就丢出点，图片和没时长的不留', () => {
  assert.deepEqual(clampMarks({ from: 2_000_000, to: 9_000_000 }, 5_000_000), { from: 2_000_000, to: 5_000_000 });
  assert.deepEqual(clampMarks({ from: 6_000_000, to: 9_000_000 }, 5_000_000), { from: null, to: 5_000_000 });
  assert.deepEqual(clampMarks({ from: 4_000_000, to: 3_000_000 }, 5_000_000), { from: 4_000_000, to: null });
  assert.deepEqual(clampMarks({ from: -1, to: -5 }, 5_000_000), NO_MARKS);
  assert.deepEqual(clampMarks({ from: Number.NaN, to: 1 }, 5_000_000), { from: null, to: 1 });
  assert.deepEqual(marksOf({ kind: 'image', duration: 5_000_000, markIn: 1, markOut: 2 }), NO_MARKS);
  assert.deepEqual(clampMarks({ from: 1, to: 2 }, 0), NO_MARKS);
});
