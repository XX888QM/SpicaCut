import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fmtTime, refLabel } from './refs.ts';

test('片段小块的字跟外壳给 AI 的一样（core fmt_time 的写法）', () => {
  assert.deepEqual([0, 500_000, 2_995_000, 3_000_000, 62_500_000, -1_250_000].map(fmtTime), ['0.00s', '0.50s', '3.00s', '3.00s', '1:02.50', '-1.25s']);
  assert.equal(refLabel({ id: 'x1', name: '租车先看这里', kind: '文字', start: 500_000, end: 3_000_000 }), '文字「租车先看这里」0.50s–3.00s');
});
