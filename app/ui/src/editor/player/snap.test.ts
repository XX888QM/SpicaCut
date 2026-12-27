import { test } from 'node:test';
import assert from 'node:assert/strict';
import { measureGaps, scaleTogether, alignShift, distributeShifts, frameOf, localOf, nearestAnchor, resize, retf, SNAP_PX, snapMove, union, type Box } from './snap.ts';
import type { Quad, Transform } from '../types.ts';

const SW = 1080, SH = 1920, stage: Box = { x: 0, y: 0, w: SW, h: SH };
const tf = (o: Partial<Transform> = {}): Transform => ({ x: 0, y: 0, scale_x: 1, scale_y: 1, rotation: 0, flip_h: false, flip_v: false, ...o });
const quadOf = (cx: number, cy: number, w: number, h: number): Quad => [[cx - w / 2, cy - h / 2], [cx + w / 2, cy - h / 2], [cx + w / 2, cy + h / 2], [cx - w / 2, cy + h / 2]];

test('挪到离画面中线 5 个屏幕像素：100% 吸住、200% 时离 5 个屏幕像素 = 2.5 舞台像素也吸、50% 时 5 屏幕像素 = 10 舞台像素也吸', () => {
  for (const k of [1, 2, 0.5]) {
    const off = 5 / k;
    const hit = snapMove({ x: SW / 2 - 100 + off, y: 300, w: 200, h: 80 }, [stage], SNAP_PX / k);
    assert.equal(Math.round((SW / 2 - 100 + off + hit.dx + 100) * 1000) / 1000, SW / 2, `k=${k} 没吸到中线`);
    assert.deepEqual(hit.guides, [{ axis: 'x', at: SW / 2 }]);
  }
  assert.equal(snapMove({ x: SW / 2 - 100 + 7, y: 300, w: 200, h: 80 }, [stage], SNAP_PX).dx, 0);
  assert.deepEqual(snapMove({ x: 3, y: 3, w: 10, h: 10 }, [stage], 0), { dx: 0, dy: 0, guides: [] });
});

test('别的层的边、中线也吸；一样近时画面优先；横竖各吸各的', () => {
  const other: Box = { x: 300, y: 1000, w: 400, h: 200 };
  const hit = snapMove({ x: 303, y: 1500, w: 100, h: 100 }, [stage, other], SNAP_PX);
  assert.deepEqual([hit.dx, hit.dy], [-3, 0]);
  assert.deepEqual(hit.guides, [{ axis: 'x', at: 300 }]);
  const both = snapMove({ x: 703, y: 1198, w: 100, h: 100 }, [stage, other], SNAP_PX);
  assert.deepEqual([both.dx, both.dy], [-3, 2]);
  assert.equal(nearestAnchor([538], 'x', [stage, { x: 540, y: 0, w: 10, h: 10 }], SNAP_PX)!.at, 540);
});

test('拉右下角（等比）：左上角不动；拉右边（不等比）只变宽；⌥ 从中心拉两边一起动', () => {
  const r = { a0: -100, a1: 100, b0: -50, b1: 50 };
  const c = resize(r, { hx: 1, hy: 1 }, { x: 100, y: 50 }, { proportional: true, fromCenter: false });
  assert.ok(Math.abs(c.kx - 1.5) < 1e-9 && Math.abs(c.ky - 1.5) < 1e-9);
  assert.equal(-100 * c.kx + c.shift[0], -100, '左边挪了');
  assert.equal(-50 * c.ky + c.shift[1], -50, '上边挪了');
  const e = resize(r, { hx: 1, hy: 0 }, { x: 40, y: 999 }, { proportional: false, fromCenter: false });
  assert.deepEqual([e.kx, e.ky], [1.2, 1]);
  assert.equal(-100 * e.kx + e.shift[0], -100);
  const m = resize(r, { hx: 1, hy: 0 }, { x: 40, y: 0 }, { proportional: false, fromCenter: true });
  assert.equal(m.kx, 1.4);
  assert.ok(m.shift.every((v) => v === 0), '中心挪了');
});

test('拉右边吸住画面右边；等比时吸离得近的那个轴、另一个跟着', () => {
  const r = { a0: -100, a1: 100, b0: -50, b1: 50 };
  const s = resize(r, { hx: 1, hy: 0 }, { x: 434, y: 0 }, { proportional: false, fromCenter: false }, { targets: [stage], tol: SNAP_PX, cx: 540, cy: 960 });
  assert.equal(540 - 100 + 200 * s.kx, 1080);
  assert.deepEqual(s.guides, [{ axis: 'x', at: 1080 }]);
  const p = resize(r, { hx: 1, hy: 1 }, { x: 434, y: 217 }, { proportional: true, fromCenter: false }, { targets: [stage], tol: SNAP_PX, cx: 540, cy: 960 });
  assert.ok(Math.abs(p.kx - p.ky) < 1e-9, '等比被吸歪了');
  assert.equal(p.guides.length, 1);
});

test('对齐 6 种、等距：最前最后不动、中间间隔一样', () => {
  const a: Box = { x: 0, y: 0, w: 100, h: 100 }, b: Box = { x: 300, y: 50, w: 50, h: 300 }, u = union([a, b]);
  assert.deepEqual(alignShift('left', b, u), { dx: -300, dy: 0 });
  assert.deepEqual(alignShift('right', a, u), { dx: 250, dy: 0 });
  assert.deepEqual(alignShift('hcenter', a, u), { dx: 125, dy: 0 });
  assert.deepEqual(alignShift('top', b, u), { dx: 0, dy: -50 });
  assert.deepEqual(alignShift('bottom', a, u), { dx: 0, dy: 250 });
  assert.deepEqual(alignShift('vcenter', a, u), { dx: 0, dy: 125 });
  const d = distributeShifts([{ x: 0, y: 0, w: 100, h: 10 }, { x: 600, y: 0, w: 100, h: 10 }, { x: 150, y: 0, w: 100, h: 10 }], 'x');
  assert.deepEqual(d.map((x) => x.dx), [0, 0, 150]);
  assert.deepEqual(distributeShifts([a, b], 'x'), [{ dx: 0, dy: 0 }, { dx: 0, dy: 0 }]);
});

test('框跟着新的 transform 走：挪、不等比缩放、转都对；镜像过的白框不翻（拉右边就是右边）', () => {
  const from = tf({ x: 100, y: -200, rotation: 30 }), to = tf({ x: 140, y: -180, rotation: 30, scale_x: 2, scale_y: 0.5 });
  const a = (30 * Math.PI) / 180, cx = SW / 2 + 100, cy = SH / 2 - 200;
  const at = (c: number[], t: { x: number; y: number }, la: number, lb: number, r: number) => [c[0]! + t.x + la * Math.cos(r) - lb * Math.sin(r), c[1]! + t.y + la * Math.sin(r) + lb * Math.cos(r)];
  const q = [[-50, -20], [50, -20], [50, 20], [-50, 20]].map(([la, lb]) => at([cx, cy], { x: 0, y: 0 }, la!, lb!, a)) as unknown as Quad;
  const got = retf(q, from, to, SW, SH);
  const want = [[-100, -10], [100, -10], [100, 10], [-100, 10]].map(([la, lb]) => at([SW / 2 + 140, SH / 2 - 180], { x: 0, y: 0 }, la!, lb!, a));
  got.forEach((p, i) => { assert.ok(Math.abs(p[0] - want[i]![0]!) < 1e-6 && Math.abs(p[1] - want[i]![1]!) < 1e-6, `第 ${i} 个角不对`); });
  const box = { quad: quadOf(640, 960, 200, 100), tf: tf({ x: 100, flip_h: true }) };
  const flipped = { ...box, quad: [box.quad[1], box.quad[0], box.quad[3], box.quad[2]] as Quad };
  assert.deepEqual(localOf(flipped as never, SW, SH), { a0: -100, a1: 100, b0: -50, b1: 50 });
  assert.deepEqual(frameOf(flipped as never, SW, SH), { cx: 640, cy: 960, w: 200, h: 100, rot: 0 });
});

test('组缩放固定对角，片段间距、大小同倍变化，保留旋转和翻转', () => {
  const list = [
    { clip: { id: 'a' }, tf: tf({ x: -50, y: -50, rotation: 25 }) },
    { clip: { id: 'b' }, tf: tf({ x: 50, y: 50, flip_v: true }) },
  ] as Parameters<typeof scaleTogether>[0];
  const bounds = { x: 440, y: 860, w: 200, h: 200 };
  const { factor, tfs } = scaleTogether(list, bounds, { hx: 1, hy: 1 }, 100, 100, false, SW, SH);
  assert.equal(factor, 1.5);
  assert.deepEqual(tfs.a, tf({ x: -25, y: -25, scale_x: 1.5, scale_y: 1.5, rotation: 25 }));
  assert.deepEqual(tfs.b, tf({ x: 125, y: 125, scale_x: 1.5, scale_y: 1.5, flip_v: true }));
  const centered = scaleTogether(list, bounds, { hx: -1, hy: -1 }, 50, 50, true, SW, SH);
  assert.equal(centered.tfs.a!.x, -25);
  assert.equal(centered.tfs.b!.x, 25);
});

test('量距按舞台像素，包含时显示四边，分开时只量间隙，贴边为零不显示', () => {
  const a = { x: 10, y: 10, w: 20, h: 20 };
  assert.deepEqual(measureGaps(a, { x: 50, y: 20, w: 20, h: 10 }), [{ x: 30, y: 25, w: 20, h: 0 }]);
  assert.deepEqual(measureGaps(a, { x: 0, y: 0, w: 40, h: 40 }).map((v) => v.w + v.h), [10, 10, 10, 10]);
  assert.deepEqual(measureGaps(a, a), []);
});
