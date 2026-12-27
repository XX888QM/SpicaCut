import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mediaDetails } from './details.ts';
import type { MediaItem } from '../api/types.ts';

const base: MediaItem = { path: '/a/b.mp4', name: 'b.mp4', kind: 'video', hasAudio: true, size: 5 * 1024 * 1024, addedAt: 1, duration: 65_000_000, width: 1920, height: 1080, fps: 29.97, modifiedAt: Date.UTC(2025, 5, 1, 12) };

test('视频详情：大小、分辨率、帧率、时长、改动时间、路径都在', () => {
  const rows = Object.fromEntries(mediaDetails(base).map((r) => [r.id, r.value]));
  assert.equal(rows.size, '5 MB');
  assert.equal(rows.resolution, '1920×1080');
  assert.match(rows.fps!, /29\.97/);
  assert.equal(rows.duration, '1:05');
  assert.ok(rows.modified);
  assert.equal(rows.path, '/a/b.mp4');
});

test('图片没有帧率和时长，音乐没有分辨率，探测不到的不列', () => {
  const ids = (m: MediaItem) => mediaDetails(m).map((r) => r.id);
  assert.deepEqual(ids({ ...base, kind: 'image', duration: undefined, fps: undefined, modifiedAt: undefined }), ['size', 'resolution', 'path']);
  assert.deepEqual(ids({ ...base, kind: 'audio', width: undefined, height: undefined, fps: undefined, modifiedAt: undefined }), ['size', 'duration', 'path']);
  assert.deepEqual(ids({ ...base, size: 0, width: undefined, height: undefined, fps: undefined, duration: undefined, modifiedAt: undefined }), ['path']);
});
