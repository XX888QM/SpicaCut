import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { MediaItem, Project } from '../api/types.ts';
import { filters, matchesFilter, pickShot, shotKey } from './shotPlan.ts';
import { sourceOps } from './sourceRange.ts';

const stage = { width: 1920, height: 1080, fps: { num: 25, den: 1 } };
const video: MediaItem = { name: 'A', path: '/A.mp4', kind: 'video', hasAudio: true, audioStreams: 2,
  width: 1920, height: 1080, duration: 10e6, addedAt: 1, modifiedAt: 2, size: 12 };
const sample = { at: 5e6, sharp: 240, light: 0.8 };

test('自动分类可交叉筛选尺寸、音轨和入出点，缺尺寸和音频不误报横竖屏', () => {
  const used = new Set([video.path]);
  const tags = (m: MediaItem) => filters.filter(f => matchesFilter(m, f, used));
  assert.deepEqual(tags(video), ['all', 'landscape', 'hd', 'sound', 'multi']);
  assert.deepEqual(tags({ ...video, kind: 'audio', markIn: 0 }), ['all', 'multi', 'marked']);
  assert.deepEqual(tags({ ...video, width: 0, audioStreams: 0, hasAudio: false }), ['all', 'silent']);
  const image = { ...video, kind: 'image' as const, audioStreams: 0, path: '/P.jpg', width: 720, height: 960 };
  assert.deepEqual(tags(image), ['all', 'portrait', 'unused']);
  assert.deepEqual(tags({ ...image, missing: true, height: 720 }), ['all', 'square']);
});

test('优先取清晰、曝光合适的帧，同质量时匹配画布的靠前，取段不超出画面', () => {
  const samples = [{ at: 1e6, sharp: 0, light: 0.05 }, sample, { ...sample, at: 9e6, light: 0.2 }];
  const pick = pickShot(video, samples, stage)!;
  assert.deepEqual(pick.range, [3.5e6, 6.5e6]);
  assert.ok(pick.fit && !pick.marked);
  assert.ok(pick.score > pickShot({ ...video, width: 1080 }, samples, stage)!.score);
  assert.deepEqual(pickShot(video, [{ ...sample, at: 1 }], stage)?.range, [0, 3e6]);
  assert.deepEqual(pickShot(video, [{ ...sample, at: 7.9e6, end: 8e6 }], stage)?.range, [5e6, 8e6]);
  assert.deepEqual(pickShot({ ...video, duration: 5e5 }, [{ ...sample, at: 1 }], stage)?.range, [0, 5e5]);
  assert.deepEqual(pickShot({ ...video, kind: 'image', duration: undefined }, [{ ...sample, at: 0, end: 0 }], stage)?.range, [0, 3e6]);
});

test('选镜封面跟随获选的采样帧，不在标记内的原片中点和较低分的帧不能顶替', () => {
  const m = { ...video, markIn: 7e6, markOut: 9e6 };
  const frames = [
    { ...sample, sharp: 999, thumb: 'middle' },
    { ...sample, at: 7.5e6, thumb: 'picked' },
    { ...sample, at: 8.5e6, sharp: 80, thumb: 'other' },
  ];
  const pick = pickShot(m, frames, stage)!;
  assert.equal(pick.sample.thumb, 'picked');
  assert.ok(pick.range[0] <= pick.sample.at && pick.sample.at < pick.range[1]);
  assert.equal(pickShot(m, [pick.sample], stage)?.sample.thumb, 'picked');
  const auto = pickShot(video, frames.slice(1), stage)!;
  assert.equal(auto.sample.thumb, 'picked');
  assert.ok(auto.range[0] > sample.at && auto.range[0] <= auto.sample.at && auto.sample.at < auto.range[1]);
});

test('保留手动标记，画面比声音先结束时收短，插入和覆盖沿用同一推荐段且不改原素材', () => {
  const m = Object.freeze({ ...video, markIn: 2e6, markOut: 9e6 });
  const pick = pickShot(m, [{ ...sample, end: 8e6 }], stage)!;
  assert.deepEqual(pick.range, [2e6, 8e6]);
  assert.ok(pick.marked);
  const project = { stage, tracks: [{ id: 'main', kind: 'video', main: true, clips: [] }] } as unknown as Project;
  for (const overwrite of [true, false]) {
    const ops = sourceOps(project, m, pick.range, 1e6, overwrite, () => 'new');
    assert.equal(ops.length, 1);
    const op = ops[0]!;
    assert.equal(op.op, overwrite ? 'overwrite_clip' : 'insert_clip');
    assert.equal(op.at, 1e6);
    const clip = op.clip as { src_in: number; src_out: number };
    assert.deepEqual([clip.src_in, clip.src_out], pick.range);
  }
  assert.equal(m.markOut, 9e6);
});

test('不推荐丢失、无画面、越界或无效采样，重导入、改标记和替换文件后旧结果失效', () => {
  for (const m of [{ ...video, kind: 'audio' as const }, { ...video, missing: true },
    { ...video, duration: undefined }, { ...video, markIn: 7e6 }, { ...video, markOut: 11e6 }]) {
    assert.equal(pickShot(m, [sample], stage), undefined);
  }
  for (const bad of [{ ...sample, at: -1 }, { ...sample, at: 10e6 }, { ...sample, sharp: Infinity },
    { ...sample, light: NaN }, { ...sample, end: 4e6 }]) assert.equal(pickShot(video, [bad], stage), undefined);
  for (const change of [{ size: 1 }, { modifiedAt: 3 }, { addedAt: 2 }, { markOut: 8e6 }, { path: '/B.mp4' }]) {
    assert.notEqual(shotKey(video), shotKey({ ...video, ...change }));
  }
});
