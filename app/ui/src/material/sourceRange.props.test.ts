import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sourceOps, sourceRange } from './sourceRange.ts';
import { clampMarks } from './marks.ts';
import type { MediaItem, Op, Project, Track } from '../api/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const marks: (number | null)[] = [null, ...Array.from({ length: 11 }, (_, i) => i - 2)];

test('B126（穷举 时长 -2 到 8 × 入点 {无,-2..8} × 出点 {无,-2..8}，共 1584 组）：放得下就是 [入,出] 且 0 小于等于入、入小于出、出小于等于时长，放不下就是 null；整数以外一律放不下', () => {
  let n = 0;
  for (let total = -2; total <= 8; total++) for (const from of marks) for (const to of marks) {
    n++;
    const got = sourceRange(from, to, total);
    const a = from ?? 0, b = to ?? total;
    const ok = a >= 0 && b > a && b <= total;
    if (ok) assert.deepEqual(got, [a, b], `${from}/${to}/${total}`);
    else assert.equal(got, null, `${from}/${to}/${total}`);
    if (got) assert.ok(0 <= got[0] && got[0] < got[1] && got[1] <= total);
  }
  assert.equal(n, 1584);
  for (const v of [0.5, 1.5, NaN, Infinity, -Infinity, 2 ** 53, -0.5]) {
    assert.equal(sourceRange(v, 100, 1000), null, String(v));
    assert.equal(sourceRange(1, v, 1000), null, String(v));
  }
});

test('B126：素材预览收回来的入出点（clampMarks）拿去放置一定放得下——有时长的素材，收回后的标记永远能变成合法区间，且区间就是 [入点或 0, 出点或时长]', () => {
  for (let seed = 1; seed <= 30000; seed++) {
    const r = rng(seed * 733 + 11);
    const total = Math.floor(r() * 400_000_000) + 1;
    const pick = () => (r() < 0.3 ? null : r() < 0.2 ? [0, 1, total - 1, total, total + 1, -1][Math.floor(r() * 6)]! : Math.floor(r() * total * 1.4) - 100);
    const m = clampMarks({ from: pick(), to: pick() }, total);
    const range = sourceRange(m.from, m.to, total);
    assert.ok(range, `seed ${seed} total=${total} marks=${JSON.stringify(m)} 放不下`);
    assert.deepEqual(range, [m.from ?? 0, m.to ?? total]);
  }
  for (let total = 1; total <= 40; total++) for (const from of marks) for (const to of marks) {
    const m = clampMarks({ from, to }, total);
    assert.ok(sourceRange(m.from, m.to, total), `${total}/${from}/${to}`);
  }
  assert.equal(sourceRange(clampMarks({ from: 3, to: 9 }, 0).from, clampMarks({ from: 3, to: 9 }, 0).to, 0), null, '没有时长的素材不能放');
});

function randomProject(r: () => number): Project {
  const kinds: Track['kind'][] = ['video', 'audio', 'text', 'video', 'audio'];
  const tracks: Track[] = Array.from({ length: Math.floor(r() * 5) }, (_, i) => ({
    id: 't' + i, kind: kinds[Math.floor(r() * kinds.length)]!, ...(r() < 0.4 ? { locked: true } : {}),
    clips: r() < 0.5 ? [] : [{ id: 'c' + i, start: Math.floor(r() * 5e6), src_out: 1 + Math.floor(r() * 5e6), source: { type: 'video', path: '/x.mp4' } }],
  }));
  const main = tracks.filter((t) => t.kind === 'video');
  if (main.length && r() < 0.8) main[Math.floor(r() * main.length)]!.main = true;
  return { name: 'p', stage: { width: r() < 0.5 ? 1080 : 1920, height: r() < 0.5 ? 1920 : 1080, fps: { num: 30, den: 1 } }, tracks };
}

test('B126：源监视器放置（随机草稿 × 素材种类 × 覆盖/插入）：只有一个带片段的操作且入出点就是选的区间；覆盖时落在主轨（声音落在第一条没锁的声音轨）、时刻不变、不再新开轨；不改输入', () => {
  const clipOps = new Set(['insert_clip', 'add_clip', 'overwrite_clip']);
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 1237 + 5);
    const p = randomProject(r);
    const kind = (['video', 'audio', 'image'] as const)[Math.floor(r() * 3)]!;
    const item: MediaItem = { path: '/素材/a b.' + kind, name: 'a', kind, hasAudio: kind !== 'image', size: 1, addedAt: 1, ...(kind !== 'image' ? { duration: 10e6 } : {}), width: [1920, 1080, 0, 3000][Math.floor(r() * 4)], height: [1080, 1920, 0, 100][Math.floor(r() * 4)] };
    const from = Math.floor(r() * 5e6), range: [number, number] = [from, from + 1 + Math.floor(r() * 5e6)];
    const at = Math.floor(r() * 1e7), overwrite = r() < 0.5;
    const frozen = JSON.stringify([p, item]);
    let counter = 0;
    const ops = sourceOps(p, item, range, at, overwrite, () => 'n' + ++counter);
    assert.equal(JSON.stringify([p, item]), frozen, 'seed ' + seed + ' 输入被改了');
    const info = `seed ${seed} kind=${kind} overwrite=${overwrite} ops=${JSON.stringify(ops)}`;
    const carriers = ops.filter((o: Op) => clipOps.has(o.op));
    assert.equal(carriers.length, 1, info);
    const clip = carriers[0]!.clip as { src_in: number; src_out: number };
    assert.deepEqual([clip.src_in, clip.src_out], range, info);
    const target = kind === 'audio' ? p.tracks.find((t) => t.kind === 'audio' && !t.locked) : p.tracks.find((t) => t.main);
    if (overwrite && target) {
      assert.equal(carriers[0]!.op, 'overwrite_clip', info);
      assert.equal(carriers[0]!.track, target.id, info);
      assert.equal(carriers[0]!.at, at, info);
      assert.ok(!ops.some((o) => o.op === 'add_track'), info);
    } else assert.notEqual(carriers[0]!.op, 'overwrite_clip', info);
    if (!overwrite) assert.deepEqual(ops, sourceOps(p, item, range, at, false, () => 'n' + 1).map((o) => o), info);
  }
});
