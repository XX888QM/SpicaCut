import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { Clip } from '../types.ts';

const load = createJiti(import.meta.url, { fsCache: false });
const { maskMoment, momentAt } = await load.import<typeof import('./layers.ts')>('./layers.ts');

test('定格片段框一块：不管播到定格第几秒，都是 source.at 那一帧；普通视频照旧按播放进度', () => {
  const freeze: Clip = { id: 'f', start: 10e6, src_in: 0, src_out: 3e6, source: { type: 'freeze', path: 'a.mp4', at: 7_250_000 } };
  for (const t of [10e6, 11.5e6, 12.9e6]) assert.equal(maskMoment(freeze, t), 7_250_000);
  const v: Clip = { id: 'v', start: 10e6, src_in: 2e6, src_out: 6e6, source: { type: 'video', path: 'a.mp4' } };
  assert.equal(maskMoment(v, 11e6), 3e6);
  assert.equal(maskMoment({ ...v, reverse: true }, 11e6), 5e6);
  assert.equal(momentAt(freeze, 11.5e6), 1.5e6);
});
