import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sourceOps, sourceRange } from './sourceRange.ts';
import type { Project, MediaItem } from '../api/types.ts';

test('入出点可只标一端，零长、越界和旧文件上的失效区间不能放置', () => {
  assert.deepEqual(sourceRange(null, 30, 50), [0, 30]);
  assert.deepEqual(sourceRange(20, null, 50), [20, 50]);
  assert.deepEqual(sourceRange(null, null, 50), [0, 50]);
  for (const end of [0, 20, 51, Number.NaN]) assert.equal(sourceRange(20, end, 50), null);
});

test('源预览覆盖保留时刻和素材入出点；声音不覆盖锁住的轨', () => {
  const p = { stage: { width: 1920, height: 1080 }, tracks: [{ id: 'v', kind: 'video', main: true, clips: [] }, { id: 'a', kind: 'audio', locked: true, clips: [] }] } as unknown as Project;
  const video = { name: 'test', path: '/test.mp4', kind: 'video', duration: 10e6 } as MediaItem;
  const put = (m: MediaItem, overwrite: boolean) => sourceOps(p, m, [2e6, 5e6], 7e6, overwrite, () => 'new');
  const [op] = put(video, true);
  assert.equal(op!.op, 'overwrite_clip');
  assert.equal(op!.at, 7e6);
  const clip = op!.clip as { src_in: number; src_out: number };
  assert.deepEqual([clip.src_in, clip.src_out], [2e6, 5e6]);
  assert.equal(put(video, false)[0]!.op, 'insert_clip');
  assert.deepEqual(put({ ...video, kind: 'audio' }, true).map((o) => o.op), ['add_track', 'add_clip']);
});
