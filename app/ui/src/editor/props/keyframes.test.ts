import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keyframeOps } from './keyframes.ts';

test('文字位置同时打点、删除，X 与 Y 的值分开保存', () => {
  const values: [string, number][] = [['x', 60], ['y', -120]];
  assert.deepEqual(keyframeOps('text', 700, false, values), [
    { op: 'set_keyframe', clip: 'text', prop: 'x', at: 700, value: 60 },
    { op: 'set_keyframe', clip: 'text', prop: 'y', at: 700, value: -120 },
  ]);
  assert.deepEqual(keyframeOps('text', 700, true, values), [
    { op: 'remove_keyframe', clip: 'text', prop: 'x', at: 700 },
    { op: 'remove_keyframe', clip: 'text', prop: 'y', at: 700 },
  ]);
});
