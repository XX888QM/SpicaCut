import { test } from 'node:test';
import assert from 'node:assert/strict';
import { panCrop, distribute } from './framing.ts';
import { firstPictureOps, opsToAdd } from '../../lib/ops.ts';
import type { Project, Dragged } from '../../api/types.ts';

test('非等宽片段按边缘等距，输入顺序不影响结果，首尾不动', () => {
  const boxes = [{ id: 'b', start: 22, end: 52 }, { id: 'a', start: 0, end: 20 }, { id: 'c', start: 90, end: 100 }];
  assert.deepEqual(distribute(boxes), [{ id: 'b', delta: 18 }]);
  assert.deepEqual(distribute(boxes.slice(0, 2)), []);
});
test('取景平移时不改比例和另一轴，不能移出素材', () => {
  const crop = { left: 0.25, right: 0.25, top: 0, bottom: 0.25 };
  assert.deepEqual(panCrop(crop, 'x', 75), { ...crop, left: 0.375, right: 0.125 });
  assert.deepEqual(panCrop(crop, 'y', 150), { ...crop, top: 0.25, bottom: 0 });
});
test('首段画面在空白的默认草稿中才改比例，同一批能撤销，编码宽高为偶数', () => {
  const p: Project = { name: 'x', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } }, tracks: [{ id: 'v', kind: 'video', main: true, clips: [] }] };
  const d: Dragged = { from: 'media', item: { path: 'pic', name: 'pic', kind: 'image', width: 1920, height: 1081, hasAudio: false, size: 1, addedAt: 0 } };
  assert.deepEqual(opsToAdd(p, d, 0, () => 't').map((o) => [o.op, o.value]), [['set_project', 1920], ['set_project', 1080], ['insert_clip', undefined]]);
  assert.deepEqual(firstPictureOps(p, { ...d, item: { ...d.item, kind: 'audio' } }), []);
  assert.deepEqual(firstPictureOps({ ...p, stage: { ...p.stage, height: 1080 } }, d), []);
  p.tracks[0]!.clips.push({ id: 'a', start: 0, src_out: 1, source: { type: 'image' } });
  assert.deepEqual(firstPictureOps(p, d), []);
});
