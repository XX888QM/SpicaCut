import { test } from 'node:test';
import assert from 'node:assert/strict';
import { handles, editCurve, visibleHandles, speedAt, type Pts } from './curveHandles.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const TOL = Math.log(1.05);

function cutCurveLikeCore(points: Pts, a: number, b: number, current = false): Pts {
  if (a <= 0 && b >= 1) return points.map((p) => [...p] as [number, number]);
  const span = Math.max(b - a, 1e-9);
  const mid: number[] = points.map((p) => (p[0] - a) / span).filter((u) => Number.isFinite(u) && u > 1e-7 && u < 1 - 1e-7);
  for (let i = 0; i + 1 < points.length; i++) {
    const [u0, v0] = points[i]!, [u1, v1] = points[i + 1]!;
    if (u1 - u0 <= 1e-9 || Math.abs(v1 - v0) <= 1e-9) continue;
    const sa = Math.max(u0, a), sb = Math.min(u1, b);
    if (sb <= sa) continue;
    if (sa > u0 || sb < u1) {
      const ua = (sa - a) / span, ub = (sb - a) / span;
      if (current) {
        for (let k = 0; k < 240; k++) {
          const u = (k + 0.5) / 240;
          if (u > ua && u < ub) mid.push(u);
        }
      } else if (ub - ua > 1e-6) {
        const sub = Math.min(64, Math.max(4, Math.ceil(Math.abs(Math.log(v1 / v0)) * 48)));
        for (let k = 1; k < sub; k++) { const u = ua + (ub - ua) * (k / sub); if (u > 1e-7 && u < 1 - 1e-7) mid.push(u); }
      }
    }
  }
  mid.sort((x, y) => x - y);
  const dedup = mid.filter((x, i) => i === 0 || Math.abs(x - mid[i - 1]!) >= 1e-7);
  return [0, ...dedup, 1].map((u) => [u, speedAt(points, u === 0 ? a : u === 1 ? b : a + u * span)] as [number, number]);
}

function randomCurve(r: () => number, maxKnots: number, ratio: number): Pts {
  const n = 2 + Math.floor(r() * (maxKnots - 1));
  const us = [0, ...Array.from({ length: n - 2 }, () => 0.05 + r() * 0.9).sort((x, y) => x - y), 1].filter((u, i, arr) => i === 0 || u > arr[i - 1]! + 0.02);
  return us.map((u) => [u, Math.exp((r() * 2 - 1) * Math.log(ratio))]);
}

function worstError(h: Pts, p: Pts, steps = 240) {
  let worst = 0;
  for (let i = 0; i <= steps; i++) {
    const u = i / steps;
    worst = Math.max(worst, Math.abs(Math.log(speedAt(h, u) / speedAt(p, u))));
  }
  return worst;
}

test('B213：任意切过的曲线（照 core 切法造，原曲线 2 到 9 个点、倍速 0.2 到 5 倍）：手柄是原来的点、头尾不动、位置从小到大，在 241 个位置上跟原曲线倍速差不过 5%', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 977);
    const base = randomCurve(r, 9, 5);
    const a = r() * 0.6, b = a + 0.1 + r() * (1 - a - 0.1);
    const cut = cutCurveLikeCore(base, a, b);
    const h = handles(cut);
    const info = `seed ${seed} base=${JSON.stringify(base)} a=${a} b=${b} 切后 ${cut.length} 个点 手柄 ${h.length} 个`;
    assert.ok(h.length >= 2 && h.length <= cut.length, info);
    assert.equal(h[0], cut[0], info + ' 头不动');
    assert.equal(h.at(-1), cut.at(-1), info + ' 尾不动');
    assert.ok(h.every((x) => cut.includes(x)), info + ' 手柄要是原来的点');
    for (let i = 1; i < h.length; i++) assert.ok(h[i]![0] >= h[i - 1]![0], info + ' 位置乱序');
    assert.ok(worstError(h, cut) <= TOL + 1e-9, `${info} 最大倍速差 ${(Math.exp(worstError(h, cut)) * 100 - 100).toFixed(2)}%`);
  }
});

test('B213：切过的曲线手柄不超过 12 个（260 像素宽的框能拖）', () => {
  let over = 0;
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 977);
    const base = randomCurve(r, 9, 5);
    const a = r() * 0.6, b = a + 0.1 + r() * (1 - a - 0.1);
    const cut = cutCurveLikeCore(base, a, b);
    const h = visibleHandles(cut, 0);
    assert.equal(h[0], cut[0]);
    assert.equal(h.at(-1), cut.at(-1));
    assert.ok(h.every((x, i) => cut.includes(x) && (!i || h[i - 1]![0] < x[0])));
    if (h.length > 12) over++;
    assert.ok(h.length <= 12, `seed ${seed} base=${JSON.stringify(base)} a=${a} b=${b}：${cut.length} 个点化简后 ${h.length} 个手柄`);
  }
  assert.equal(over, 0);
});

test('任意曲线（含 40 到 120 个点）：在 241 个位置上误差不过 5%，或者把所有点都留下；handles 是纯函数，不改输入，结果再化简一次不变', () => {
  for (let seed = 1; seed <= 400; seed++) {
    const r = rng(seed * 4099 + 1);
    const n = 13 + Math.floor(r() * 108);
    const us = [0, ...Array.from({ length: n - 2 }, () => r()).sort((x, y) => x - y), 1].filter((u, i, arr) => i === 0 || u > arr[i - 1]! + 0.004);
    const p: Pts = us.map((u) => [u, Math.exp((r() * 2 - 1) * Math.log(r() < 0.5 ? 100 : 3))]);
    const before = JSON.stringify(p);
    const h = handles(p);
    assert.equal(JSON.stringify(p), before, `seed ${seed} 输入被改了`);
    assert.equal(h[0], p[0]);
    assert.equal(h.at(-1), p.at(-1));
    assert.ok(h.every((x) => p.includes(x)));
    assert.ok(h.length === p.length || worstError(h, p) <= TOL + 1e-9, `seed ${seed}：${h.length}/${p.length} 个点，误差 ${worstError(h, p)}`);
    if (h.length <= 12) assert.equal(handles(h), h, 'seed ' + seed + ' 化简后再化简应原样');
  }
});

test('点数不超过 max 的曲线原样返回（同一个数组），max 取 2 到 20 都一样', () => {
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed * 31);
    const p = randomCurve(r, 12, 20);
    for (let max = 2; max <= 20; max++) {
      const h = handles(p, max);
      if (p.length <= max) assert.equal(h, p, `seed ${seed} max ${max}`);
      else assert.ok(h.length >= 2 && h.length <= p.length);
    }
  }
});

test('speedAt（随机曲线，位置 0 到 1 每 1/997 一档）：结点上正好是结点倍速；两结点之间不越出两端倍速；每一段单调；超出最后一个点回最后的倍速；空曲线回 1', () => {
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed * 8191 + 3);
    const p = randomCurve(r, 10, 100);
    for (const [u, v] of p) assert.ok(Math.abs(speedAt(p, u) / v - 1) < 1e-9, `seed ${seed} 结点 ${u} 应为 ${v}，得 ${speedAt(p, u)}`);
    for (let i = 0; i + 1 < p.length; i++) {
      const [a, va] = p[i]!, [b, vb] = p[i + 1]!;
      const lo = Math.min(va, vb) * (1 - 1e-9), hi = Math.max(va, vb) * (1 + 1e-9);
      let prev = va;
      for (let k = 0; k <= 50; k++) {
        const u = a + ((b - a) * k) / 50, s = speedAt(p, u);
        assert.ok(s >= lo && s <= hi, `seed ${seed} 段 ${i} u=${u} → ${s} 不在 [${va},${vb}] 之间`);
        assert.ok(va <= vb ? s >= prev * (1 - 1e-9) : s <= prev * (1 + 1e-9), `seed ${seed} 段 ${i} 不单调`);
        prev = s;
      }
    }
    assert.equal(speedAt(p, 1.5), p.at(-1)![1]);
    assert.ok(Number.isFinite(speedAt(p, -3)) && speedAt(p, -3) === p[0]![1]);
  }
  assert.equal(speedAt([], 0.3), 1);
});

test('speedAt 的插值形状（随机曲线，每段 40 个位置）：两结点之间倍速的对数按「先慢后快再慢」的 3x²−2x³ 过渡（跟 core 的 curve_speed_at 同一条公式，另写一遍对拍）；四分之一处走了 5/32、中点走了一半', () => {
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed * 6007 + 5);
    const p = randomCurve(r, 10, 100);
    for (let i = 0; i + 1 < p.length; i++) {
      const [a, va] = p[i]!, [b, vb] = p[i + 1]!;
      const la = Math.log(va), lb = Math.log(vb);
      for (let k = 1; k < 40; k++) {
        const x = k / 40, u = a + (b - a) * x;
        const want = Math.exp(la + (lb - la) * (3 * x * x - 2 * x * x * x));
        assert.ok(Math.abs(speedAt(p, u) / want - 1) < 1e-7, `seed ${seed} 段 ${i} x=${x}：得 ${speedAt(p, u)}，应为 ${want}`);
      }
      const quarter = Math.log(speedAt(p, a + (b - a) / 4) / va), half = Math.log(speedAt(p, a + (b - a) / 2) / va);
      if (Math.abs(lb - la) > 1e-3) {
        assert.ok(Math.abs(quarter / (lb - la) - 5 / 32) < 1e-6, `seed ${seed} 段 ${i} 四分之一处走了 ${quarter / (lb - la)}`);
        assert.ok(Math.abs(half / (lb - la) - 0.5) < 1e-6, `seed ${seed} 段 ${i} 中点走了 ${half / (lb - la)}`);
      }
    }
  }
});

test('speedAt 遇到位置重合的点（零长度的一段，随机放在开头、中间、结尾）：任何位置算出来都是有限的正数，不出 NaN', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed * 331 + 7);
    const p = randomCurve(r, 8, 20);
    const at = Math.floor(r() * p.length);
    const twin: Pts = [...p.slice(0, at + 1), [p[at]![0], 0.2 + r() * 5], ...p.slice(at + 1)];
    for (const u of [0, 1, p[at]![0], p[at]![0] - 1e-12, p[at]![0] + 1e-12, r(), -0.5, 1.5]) {
      const s = speedAt(twin, u);
      assert.ok(Number.isFinite(s) && s > 0, `seed ${seed} 重合在第 ${at} 个点（位置 ${p[at]![0]}），u=${u} → ${s}`);
    }
  }
});

test('B213：切过的曲线在任意位置（每 1/2000 查一次）跟原曲线倍速差都不过 5%', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 977);
    const base = randomCurve(r, 9, 5);
    const a = r() * 0.6, b = a + 0.1 + r() * (1 - a - 0.1);
    const cut = cutCurveLikeCore(base, a, b);
    const h = handles(cut);
    const worst = worstError(h, cut, 2000);
    assert.ok(worst <= TOL + 1e-9, `seed ${seed} base=${JSON.stringify(base)} a=${a} b=${b}：最大倍速差 ${(Math.exp(worst) * 100 - 100).toFixed(2)}%`);
  }
});

test('手工第 13 点加在中间，改速再删掉，其他点连同片尾不变', () => {
  for (const rate of [0.1, 1, 2, 10]) for (const head of [rate, 2.111]) {
    const before: Pts = Array.from({ length: 12 }, (_, i) => [i / 11, i ? rate : head]);
    const point: [number, number] = [0.5, rate];
    const added = editCurve(before, before, [...before.slice(0, 6), point, ...before.slice(6)]);
    const base = visibleHandles(added, point[0]);
    assert.equal(base.length, 13);
    assert.equal(base.indexOf(point), 6);
    const after = editCurve(added, base, base.map((p) => p === point ? [p[0], 3] : p));
    assert.deepEqual(after, [...before.slice(0, 6), [0.5, 3], ...before.slice(6)]);
    const tail = visibleHandles(after, 1);
    const changedTail = editCurve(after, tail, tail.map(([u, v]) => [u, u === 1 ? 4 : v]));
    assert.deepEqual(changedTail.slice(0, -1), after.slice(0, -1));
    const shown = visibleHandles(after, point[0]);
    assert.deepEqual(editCurve(after, shown, shown.filter(([u]) => u !== point[0])), before);
  }
});

test('新旧切口采样：显示最多 12 个手柄，未编辑时保留整条曲线，改速只影响相邻手柄之间', () => {
  for (const current of [false, true]) for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 977);
    const base = randomCurve(r, 9, 5);
    const a = r() * 0.6, b = a + 0.1 + r() * (1 - a - 0.1);
    const cut = cutCurveLikeCore(base, a, b, current);
    const h = visibleHandles(cut, 0);
    assert.ok(h.length <= 12 && h.length >= 2);
    assert.equal(editCurve(cut, h, h.slice()), cut);
    assert.equal(editCurve(cut, h, structuredClone(h)), cut);
    if (current) assert.ok(worstError(handles(cut), cut, 2000) <= TOL + 1e-9);
    const i = Math.floor(r() * h.length), u = h[i]![0];
    const left = i === 0 ? -1 : h[i - 1]![0], right = i === h.length - 1 ? 2 : h[i + 1]![0];
    const changed = editCurve(cut, h, h.map((p, j) => i === j ? [u, 1.23] : p));
    assert.equal(changed.length, cut.length);
    for (const [j, [x, v]] of cut.entries()) {
      const [position, speed] = changed[j]!;
      assert.equal(position, x);
      if (x <= left || x >= right) assert.equal(speed, v);
      if (x === u) assert.equal(speed, 1.23);
      const factor = 1.23 / h[i]![1];
      assert.ok(speed / v >= Math.min(1, factor) - 1e-9 && speed / v <= Math.max(1, factor) + 1e-9);
    }
    assert.ok(visibleHandles(changed, u).some(([x, v]) => x === u && v === 1.23));
    for (const [index, [pos]] of h.entries()) for (const speed of [0.1, 1.23, 10]) {
      const adjusted = editCurve(cut, h, h.map((p, j) => index === j ? [pos, speed] : p));
      const handlesAfter = visibleHandles(adjusted, pos);
      assert.equal(adjusted.length, cut.length);
      assert.ok(handlesAfter.length <= 12 && handlesAfter.some(([x, v]) => x === pos && v === speed), `seed ${seed} current=${current} index=${index} speed=${speed} handles=${handlesAfter.length}`);
      if (!index || index === h.length - 1) continue;
      const low = h[index - 1]![0], high = h[index + 1]![0], target = (pos + low) / 2;
      const moved = editCurve(cut, h, h.map((p, j) => index === j ? [target, speed] : p));
      assert.equal(moved.length, cut.length);
      assert.ok(moved.every(([x], j) => !j || moved[j - 1]![0] < x));
      assert.ok(cut.every((p, j) => (p[0] > low && p[0] < high) || p === moved[j]));
      const visible = visibleHandles(moved, target);
      assert.ok(visible.length <= 12 && visible.some(([x, v]) => x === target && v === speed));
    }
  }
});

test('切口微调 0.01 倍保留采样点，任何位置的倍速变化都不超过手柄实际改变量', () => {
  for (const [seed, current, i, before, after] of [[211, false, 11, 2.75, 2.76], [1269, true, 10, 4.40, 4.41]] as const) {
    const r = rng(seed * 977);
    const base = randomCurve(r, 9, 5);
    const a = r() * 0.6, b = a + 0.1 + r() * (1 - a - 0.1);
    const cut = cutCurveLikeCore(base, a, b, current);
    const h = visibleHandles(cut, 0);
    const [u, v] = h[i]!;
    assert.equal(+v.toFixed(2), before);
    const edited = editCurve(cut, h, h.map((p, j) => i === j ? [u, after] : p));
    assert.equal(edited.length, cut.length);
    assert.equal(edited.find(([x]) => x === u)![1], after);
    assert.ok(worstError(edited, cut, 2000) <= Math.abs(Math.log(after / v)) + 1e-9);
    assert.ok(visibleHandles(edited, u).length <= 12);
  }
});
