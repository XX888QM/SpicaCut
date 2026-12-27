import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bytes, duration, exportBytes, exportSizeOf, pickDrafts, when } from './format.ts';
import type { ProjectInfo } from '../api/types.ts';

test('时长', () => {
  assert.equal(duration(22), '0:22');
  assert.equal(duration(65.4), '1:05');
  assert.equal(duration(3725), '1:02:05');
  assert.equal(duration(-3), '0:00');
});

test('什么时候改的', () => {
  const now = new Date(2026, 11, 11, 15, 0).getTime();
  assert.equal(when(now - 10_000, now), '刚刚');
  assert.equal(when(now - 5 * 60_000, now), '5分钟前');
  assert.equal(when(new Date(2026, 11, 11, 9, 5).getTime(), now), '今天 09:05');
  assert.equal(when(new Date(2026, 11, 10, 23, 0).getTime(), now), '昨天');
  assert.equal(when(new Date(2026, 11, 9).getTime(), now), '12月9日');
  assert.equal(when(new Date(2025, 0, 2).getTime(), now), '2025年1月2日');
});

test('大小', () => {
  assert.equal(bytes(500), '1 KB');
  assert.equal(bytes(180 * 1024 * 1024), '180 MB');
  assert.equal(bytes(1.5 * 1024 ** 3), '1.5 GB');
});

test('草稿搜和排', () => {
  const d = (id: string, name: string, modifiedAt: number, createdAt: number): ProjectInfo => ({ id, name, modifiedAt, createdAt, dir: '' });
  const list = [d('a', '门店口播', 3, 1), d('b', '双十二活动', 1, 3), d('c', '口播测试', 2, 2)];
  assert.deepEqual(pickDrafts(list, '', 'updated').map((x) => x.id), ['a', 'c', 'b']);
  assert.deepEqual(pickDrafts(list, '', 'created').map((x) => x.id), ['b', 'c', 'a']);
  assert.deepEqual(pickDrafts(list, '口播', 'updated').map((x) => x.id), ['a', 'c']);
  assert.equal(pickDrafts(list, '', 'name').length, 3);
  assert.equal(list[0]!.id, 'a', '不改原来的数组');
});

test('导出宽高跟画布比例', () => {
  assert.deepEqual(exportSizeOf(1080, 1920, '720p'), { width: 720, height: 1280 });
  assert.deepEqual(exportSizeOf(1920, 1080, '4k'), { width: 3840, height: 2160 });
  assert.deepEqual(exportSizeOf(1000, 1000, '1080p'), { width: 1080, height: 1080 });
});

test('导出估大小', () => {
  const o = { width: 1080, height: 1920, fps: 30, codec: 'h264' as const, quality: 'normal' as const };
  const base = exportBytes(o, 60);
  assert.ok(base > 70e6 && base < 80e6, `1080p 一分钟约 76MB，算出 ${base}`);
  assert.ok(exportBytes({ ...o, codec: 'hevc' }, 60) < base);
  assert.ok(exportBytes({ ...o, width: 2160, height: 3840 }, 60) > base);
  assert.ok(exportBytes({ ...o, quality: 'high' }, 60) > base);
  const pr = exportBytes({ ...o, width: 1080, height: 1920, fps: 30, alpha: 'prores4444' }, 60);
  assert.ok(pr > 2.5e9 && pr < 3e9, String(pr));
  assert.ok(exportBytes({ ...o, alpha: 'prores4444', fps: 60 }, 60) > exportBytes({ ...o, alpha: 'prores4444' }, 60) * 1.9);
  const ha = exportBytes({ ...o, alpha: 'hevc_alpha' }, 60);
  assert.ok(ha < base && ha > exportBytes({ ...o, codec: 'hevc' }, 60));
  assert.equal(exportBytes({ ...o, alpha: 'png' }, 1), 120e6);
  const hq = exportBytes({ ...o, codec: 'prores422hq' }, 60);
  assert.ok(hq < pr && hq > base * 15, String(hq));
});
