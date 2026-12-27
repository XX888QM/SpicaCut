import assert from 'node:assert/strict';
import { test } from 'node:test';
import { dragWriter } from './dragWrite.ts';
import type { Op } from '../types';

test('上一轮还在写时开始下一轮，松手终值和两次数字框都留下，撤销组不串', async () => {
  const calls: [unknown, string | undefined][] = [];
  const first = Promise.withResolvers<void>();
  const drag = dragWriter(async (ops, group) => {
    calls.push([(ops[0] as { value: number }).value, group]);
    if (calls.length === 1) await first.promise;
  });
  const set = (value: number): Op[] => [{ op: 'set', clip: 'c', path: '/visual/opacity', value }];
  drag.move(set(0.1)); drag.move(set(0.2)); drag.end(set(0.3));
  drag.move(set(0.4)); drag.end(set(0.5));
  drag.end(set(0.6)); drag.end(set(0.7));
  first.resolve();
  await new Promise((done) => setTimeout(done, 0));
  assert.deepEqual(calls.map(([value]) => value), [0.1, 0.3, 0.5, 0.6, 0.7]);
  assert.ok(calls[0]![1] && calls[2]![1]);
  assert.equal(calls[0]![1], calls[1]![1]);
  assert.notEqual(calls[1]![1], calls[2]![1]);
  assert.equal(calls[3]![1], undefined);
});
