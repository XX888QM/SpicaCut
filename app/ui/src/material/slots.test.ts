import { test } from 'node:test';
import assert from 'node:assert/strict';
import { slotPicks } from './slots.ts';

test('选了第 1、3 格，第 3 格的素材还是第 3 格', () => {
  const r = slotPicks(['a', undefined, 'c', undefined, 'e']);
  assert.equal(r[0], 'a'); assert.equal(r[2], 'c'); assert.equal(r[4], 'e');
  assert.deepEqual(r, ['a', 'a', 'c', 'c', 'e'], '空的轮着用前面选过的（第一个空用 a，第二个空轮到 c）');
});
test('开头空着：用第一个选了的；全空：不给', () => {
  assert.deepEqual(slotPicks([undefined, undefined, 'x', 'y']), ['x', 'x', 'x', 'y']);
  assert.deepEqual(slotPicks([undefined, undefined]), []);
});
test('空的轮着用，不总是同一个', () => {
  assert.deepEqual(slotPicks(['a', 'b', undefined, undefined, undefined]), ['a', 'b', 'a', 'b', 'a']);
});
