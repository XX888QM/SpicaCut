import { test } from 'node:test';
import assert from 'node:assert/strict';
import { distribute, panCrop } from './framing.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const near = (a: number, b: number, what: string) => assert.ok(Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b)), `${what}：${a} 对 ${b}`);

test('裁剪移动（随机四边 × 随机百分比，含越界）：取景框大小（两边之和）不变；两边都不为负；其余两边和别的字段不动；0% 全留给后边、100% 全留给前边', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 313 + 1);
    const crop = { left: r() * 0.5, right: r() * 0.5, top: r() * 0.5, bottom: r() * 0.5 };
    const axis = r() < 0.5 ? 'x' : 'y';
    const percent = [0, 100, 50, -20, 140, r() * 100, r() * 300 - 100, Infinity, -Infinity][Math.floor(r() * 9)]!;
    const extra = { ...crop, note: 'keep' };
    const frozen = JSON.stringify(extra);
    const out = panCrop(extra, axis, percent) as typeof extra;
    assert.equal(JSON.stringify(extra), frozen, '输入被改了');
    const [a, b, c, d] = axis === 'x' ? (['left', 'right', 'top', 'bottom'] as const) : (['top', 'bottom', 'left', 'right'] as const);
    const info = `seed ${seed} ${axis} ${percent} ${JSON.stringify(crop)} → ${JSON.stringify(out)}`;
    near(out[a] + out[b], crop[a] + crop[b], '总量 ' + info);
    assert.ok(out[a] >= 0 && out[b] >= -1e-12, info);
    assert.equal(out[c], crop[c], info);
    assert.equal(out[d], crop[d], info);
    assert.equal(out.note, 'keep');
    if (percent <= 0) near(out[a], 0, '0% ' + info);
    if (percent >= 100) near(out[b], 0, '100% ' + info);
  }
});

test('裁剪移动：百分比不是数时不能写出非有限的裁剪', () => {
  const out = panCrop({ left: 0.1, right: 0.2, top: 0, bottom: 0 }, 'x', NaN);
  assert.ok(Number.isFinite(out.left) && Number.isFinite(out.right), JSON.stringify(out));
});

test('等距分布（随机 3 到 9 个图层，乱序，含重叠和零宽）：头尾不动；按应用 delta 后相邻图层的间隔处处相等；中间图层顺序不变；少于 3 个返回空；跟输入顺序无关', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 577 + 3);
    const n = Math.floor(r() * 9) + 1;
    const boxes = Array.from({ length: n }, (_, i) => {
      const start = Math.floor(r() * 1000) * 10 + i;
      return { id: 'b' + i, start, end: start + Math.floor(r() * 300) };
    });
    const shuffled = [...boxes].sort(() => r() - 0.5);
    const frozen = JSON.stringify(shuffled);
    const out = distribute(shuffled);
    assert.equal(JSON.stringify(shuffled), frozen, '输入被改了');
    if (n < 3) { assert.deepEqual(out, []); continue; }
    const sorted = [...boxes].sort((a, b) => a.start - b.start);
    assert.deepEqual(out.map((o) => o.id), sorted.slice(1, -1).map((o) => o.id), `seed ${seed} 只动中间的、按时间顺序`);
    const moved = new Map(out.map((o) => [o.id, o.delta]));
    const placed = sorted.map((b) => ({ ...b, start: b.start + (moved.get(b.id) ?? 0), end: b.end + (moved.get(b.id) ?? 0) }));
    assert.equal(placed[0]!.start, sorted[0]!.start);
    assert.equal(placed.at(-1)!.end, sorted.at(-1)!.end);
    const gaps = placed.slice(1).map((b, i) => b.start - placed[i]!.end);
    for (const g of gaps) near(g, gaps[0]!, `seed ${seed} 间隔 ${JSON.stringify(gaps)}`);
    assert.deepEqual(distribute([...boxes].reverse()).map((o) => [o.id, o.delta]).sort(), out.map((o) => [o.id, o.delta]).sort());
  }
});
