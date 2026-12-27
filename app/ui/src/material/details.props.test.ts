import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mediaDetails, type DetailId } from './details.ts';
import type { MediaItem } from '../api/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const ORDER: DetailId[] = ['size', 'resolution', 'fps', 'duration', 'modified', 'path'];

test('素材详情（随机素材）：行的顺序固定、每种最多一行、没有空值和 NaN/undefined/null 字样；图片没有帧率和时长，声音没有帧率；分辨率要宽高都有；路径原样；不改输入', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 313 + 17);
    const kind = (['video', 'audio', 'image'] as const)[Math.floor(r() * 3)]!;
    const maybe = <T,>(v: T): T | undefined => (r() < 0.3 ? undefined : v);
    const m: MediaItem = {
      path: ['/a/b.mp4', '/素材 库/中文 名.mov', 'C:\\x\\y.png', '/a/b.mp4 '][Math.floor(r() * 4)]!, name: 'n', kind, hasAudio: true,
      size: [0, 1, 1023, 1024, 5 * 1024 * 1024, 3 * 1024 ** 3, -5][Math.floor(r() * 7)]!, addedAt: 1,
      duration: maybe([0, 1, 999_999, 65_000_000, 3_725_000_000][Math.floor(r() * 5)]!), width: maybe([0, 1920, 640][Math.floor(r() * 3)]!), height: maybe([0, 1080, 360][Math.floor(r() * 3)]!),
      fps: maybe([0, 24, 29.97, 59.94, 30.000001][Math.floor(r() * 5)]!), modifiedAt: maybe(Math.floor(r() * 4e12)),
    };
    const frozen = JSON.stringify(m);
    const rows = mediaDetails(m);
    assert.equal(JSON.stringify(m), frozen);
    const ids = rows.map((x) => x.id);
    const info = `seed ${seed} ${frozen} → ${JSON.stringify(rows)}`;
    assert.deepEqual(ids, ORDER.filter((id) => ids.includes(id)), info);
    for (const row of rows) {
      assert.ok(row.value.trim().length > 0 && !/NaN|undefined|null|Invalid|Infinity/.test(row.value), info);
    }
    assert.equal(ids.includes('size'), m.size > 0, info);
    assert.equal(ids.includes('resolution'), !!m.width && !!m.height, info);
    assert.equal(ids.includes('fps'), !!m.fps && kind === 'video', info);
    assert.equal(ids.includes('duration'), !!m.duration && kind !== 'image', info);
    assert.equal(ids.includes('modified'), !!m.modifiedAt, info);
    assert.equal(rows.find((x) => x.id === 'path')?.value, m.path, info);
    if (m.width && m.height) assert.equal(rows.find((x) => x.id === 'resolution')!.value, `${m.width}×${m.height}`, info);
    if (kind === 'image') assert.ok(!ids.includes('fps') && !ids.includes('duration'), info);
    if (kind === 'audio') assert.ok(!ids.includes('fps'), info);
  }
});
