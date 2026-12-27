import { test } from 'node:test';
import assert from 'node:assert/strict';
import { frameMatches, presetFps, PRESETS } from './presets.ts';

const FPS = [24, 25, 30, 50, 60];

test('帧率：片子低就按片子的，最多到平台的', () => {
  const b = PRESETS.find((p) => p.id === 'bilibili')!, d = PRESETS.find((p) => p.id === 'douyin')!;
  assert.equal(presetFps(b, 30, FPS), 30);
  assert.equal(presetFps(b, 60, FPS), 60);
  assert.equal(presetFps(d, 60, FPS), 30);
  assert.equal(presetFps(d, 29.97, FPS), 25, '落在导出框有的档里，不超过片子');
});

test('画面比例', () => {
  assert.ok(frameMatches('9:16', 1080, 1920));
  assert.ok(!frameMatches('3:4', 1080, 1920));
});

test('各平台的比例、分辨率、帧率和限时', () => {
  assert.deepEqual(PRESETS.map(p => [p.id, p.frame, p.res, p.fps, p.maxDurationSec ?? null]), [
    ['douyin', '9:16', '1080p', 30, null],
    ['channels', '9:16', '1080p', 30, null],
    ['xiaohongshu', '3:4', '1080p', 30, null],
    ['bilibili', '16:9', '1080p', 60, null],
    ['kuaishou', '9:16', '1080p', 30, null],
    ['youtube', '16:9', '1080p', 60, null],
    ['youtube-4k', '16:9', '4k', 60, null],
    ['x', '16:9', '1080p', 30, 140],
    ['shorts', '9:16', '1080p', 30, 180],
    ['tiktok', '9:16', '1080p', 30, null],
    ['reels', '9:16', '1080p', 30, null],
    ['instagram', '4:5', '1080p', 30, null],
    ['square', '1:1', '1080p', 30, null],
  ]);
});
