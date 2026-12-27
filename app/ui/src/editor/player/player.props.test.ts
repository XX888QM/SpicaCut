import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { Quad, Transform } from '../types.ts';
import { rng, type Rng } from '../propsKit.ts';
import {
  ALIGN_EDGES, HANDLES, aabb, alignShift, boxInside, distributeShifts, frameOf, localOf, measureGaps, nearestAnchor, pivotShift, resize, retf, scaleTogether, snapMove, union, type Box, type Handle,
} from './snap.ts';
import { fitView, kMax, panView, zoomView, type View } from './zoom.ts';
import { cropOfRect, dragCrop, fitAspect, panCrop, rectOfCrop, type Rect } from './cropBox.ts';
import { createJiti } from 'jiti';
import type { LayerBox } from './layers.ts';
import { video } from '../propsKit.ts';

const { withQuad, layerBox, inside, toLocal } = await createJiti(import.meta.url, { fsCache: false }).import<typeof import('./layers.ts')>('./layers.ts');
const near = (a: number, b: number, eps = 1e-6) => Math.abs(a - b) <= eps * Math.max(1, Math.abs(a), Math.abs(b));
const rbox = (r: Rng, span = 400): Box => ({ x: r.int(-span, span), y: r.int(-span, span), w: r.int(1, span), h: r.int(1, span) });

test('nearestAnchor 对拍暴力：给的容差内最近的那一处；没有就 null；一样近时先给的赢', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const targets = Array.from({ length: r.int(0, 5) }, () => rbox(r, 100));
    const mine = Array.from({ length: r.int(1, 3) }, () => r.int(-120, 120));
    const tol = r.int(0, 15), axis = r.pick(['x', 'y'] as const);
    const got = nearestAnchor(mine, axis, targets, tol);
    let best: { delta: number; at: number } | null = null;
    for (const t of targets) {
      const s = axis === 'x' ? t.x : t.y, z = axis === 'x' ? t.w : t.h;
      for (const a of mine) for (const b of [s, s + z / 2, s + z]) if (Math.abs(b - a) <= tol && (!best || Math.abs(b - a) < Math.abs(best.delta))) best = { delta: b - a, at: b };
    }
    assert.deepEqual(got, best, `seed ${seed}: mine=${mine} tol=${tol} targets=${JSON.stringify(targets)}`);
  }
});

test('snapMove：容差 ≤0 不吸；吸了以后框的某条边/中线正好落在给出的参考线上，位移不超过容差', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const moved = rbox(r, 200), targets = Array.from({ length: r.int(0, 4) }, () => rbox(r, 200));
    const tol = r.pick([-1, 0, 3, 6, 20]);
    const s = snapMove(moved, targets, tol);
    if (!(tol > 0)) { assert.deepEqual(s, { dx: 0, dy: 0, guides: [] }); continue; }
    assert.ok(Math.abs(s.dx) <= tol && Math.abs(s.dy) <= tol, `seed ${seed}: 位移 ${s.dx},${s.dy} 超过容差 ${tol}`);
    for (const gd of s.guides) {
      const m = gd.axis === 'x' ? [moved.x + s.dx, moved.x + s.dx + moved.w / 2, moved.x + s.dx + moved.w] : [moved.y + s.dy, moved.y + s.dy + moved.h / 2, moved.y + s.dy + moved.h];
      assert.ok(m.some((v) => near(v, gd.at)), `seed ${seed}: 参考线 ${JSON.stringify(gd)} 没对上框`);
    }
    assert.equal(s.guides.filter((x) => x.axis === 'x').length > 0, s.dx !== 0 || nearestAnchor([moved.x, moved.x + moved.w / 2, moved.x + moved.w], 'x', targets, tol) !== null);
  }
});

test('外接框 aabb / union：包得住每一个点、每一个框，而且是最小的（四边都碰到点）；boxInside 自反', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const q = Array.from({ length: r.int(1, 6) }, () => [r.int(-300, 300), r.int(-300, 300)] as const);
    const b = aabb(q);
    assert.ok(q.every(([x, y]) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h), `seed ${seed}`);
    assert.ok(q.some(([x]) => x === b.x) && q.some(([x]) => x === b.x + b.w) && q.some(([, y]) => y === b.y) && q.some(([, y]) => y === b.y + b.h), `seed ${seed}: 不是最小的`);
    const boxes = Array.from({ length: r.int(1, 5) }, () => rbox(r));
    const u = union(boxes);
    assert.ok(boxes.every((x) => boxInside(x, u)), `seed ${seed}: union 没包住`);
    assert.ok(boxInside(u, u));
    assert.ok(boxes.some((x) => x.x === u.x) && boxes.some((x) => x.x + x.w === u.x + u.w), `seed ${seed}: union 不是最小的`);
  }
});

const rlocal = (r: Rng) => { const a0 = r.int(-300, 100), b0 = r.int(-300, 100); return { a0, a1: a0 + r.int(2, 400), b0, b1: b0 + r.int(2, 400) }; };
test('拉把手 resize（扫完 8 个把手 × 等比/不等比 × 中心/对边）：放大倍数永远是有限的正数；不拉的那个方向不变；等比时横竖倍数相同；对边（或中心）纹丝不动', () => {
  let n = 0;
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed);
    const loc = rlocal(r);
    for (const [hn, h] of Object.entries(HANDLES)) for (const proportional of [false, true]) for (const fromCenter of [false, true]) {
      n++;
      const l = { x: r.int(-500, 500), y: r.int(-500, 500) };
      const out = resize(loc, h, l, { proportional, fromCenter });
      const ctx = `seed ${seed} ${hn} prop=${proportional} center=${fromCenter} l=${JSON.stringify(l)} r=${JSON.stringify(loc)} -> ${JSON.stringify(out)}`;
      assert.ok(Number.isFinite(out.kx) && Number.isFinite(out.ky) && out.kx > 0 && out.ky > 0, ctx);
      if (!proportional) { if (!h.hx) assert.equal(out.kx, 1, ctx); if (!h.hy) assert.equal(out.ky, 1, ctx); }
      else assert.ok(near(out.kx, out.ky), ctx);
      const [sx, sy] = out.shift;
      const fixX = fromCenter || !h.hx ? (loc.a0 + loc.a1) / 2 : h.hx > 0 ? loc.a0 : loc.a1;
      const fixY = fromCenter || !h.hy ? (loc.b0 + loc.b1) / 2 : h.hy > 0 ? loc.b0 : loc.b1;
      assert.ok(near(fixX * out.kx + sx, fixX) && near(fixY * out.ky + sy, fixY), ctx);
    }
  }
  assert.equal(n, 600 * 8 * 4);
});

test('拉把手带吸附：吸了以后倍数仍是有限正数，等比时横竖倍数仍然相同', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const w0 = r.pick([20, 100, 300, 600]), h0 = r.pick([10, 20, 100, 300]);
    const loc = { a0: -w0 / 2, a1: w0 / 2, b0: -h0 / 2, b1: h0 / 2 };
    const h: Handle = r.pick(Object.values(HANDLES));
    const targets = Array.from({ length: r.int(1, 3) }, () => rbox(r, 300));
    const out = resize(loc, h, { x: r.int(-300, 300), y: r.int(-300, 300) }, { proportional: true, fromCenter: false }, { targets, tol: r.pick([3, 6, 30]), cx: 540, cy: 960 });
    assert.ok(Number.isFinite(out.kx) && out.kx > 0 && out.ky > 0, `seed ${seed}: ${JSON.stringify(out)}`);
    assert.ok(out.kx * w0 >= 2 - 1e-6 && out.ky * h0 >= 2 - 1e-6);
    assert.ok(near(out.kx, out.ky), `seed ${seed}: 层 ${w0}×${h0} 把手 ${JSON.stringify(h)} 等比拉后横 ${out.kx} 竖 ${out.ky}`);
  }
});

test('pivotShift 扫完全部把手：不动的那条边（或中心）放大后不动', () => {
  for (let seed = 1; seed <= 500; seed++) {
    const r = rng(seed);
    const loc = rlocal(r);
    for (const h of Object.values(HANDLES)) for (const fc of [false, true]) {
      const kx = r() * 5 + 0.01, ky = r() * 5 + 0.01;
      const [sx, sy] = pivotShift(loc, h, kx, ky, fc);
      const px = fc || !h.hx ? (loc.a0 + loc.a1) / 2 : h.hx > 0 ? loc.a0 : loc.a1;
      const py = fc || !h.hy ? (loc.b0 + loc.b1) / 2 : h.hy > 0 ? loc.b0 : loc.b1;
      assert.ok(near(px * kx + sx, px) && near(py * ky + sy, py), `seed ${seed}`);
    }
  }
});

test('对齐 alignShift 扫完 6 种：挪完以后框的那条边/中线正好落在目标的同一条上，另一个方向不动', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const b = rbox(r), to = rbox(r);
    for (const e of ALIGN_EDGES) {
      const { dx, dy } = alignShift(e, b, to);
      const m: Box = { ...b, x: b.x + dx, y: b.y + dy };
      const got = { left: m.x - to.x, right: m.x + m.w - (to.x + to.w), hcenter: m.x + m.w / 2 - (to.x + to.w / 2), top: m.y - to.y, bottom: m.y + m.h - (to.y + to.h), vcenter: m.y + m.h / 2 - (to.y + to.h / 2) }[e];
      assert.ok(near(got, 0), `seed ${seed} ${e}: 差 ${got}`);
      if (['left', 'right', 'hcenter'].includes(e)) assert.equal(dy, 0); else assert.equal(dx, 0);
    }
  }
});

test('等距 distributeShifts：少于三个不挪；否则最前和最后的不动、间隔处处一样、先后顺序不变', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const boxes = Array.from({ length: r.int(0, 7) }, () => rbox(r, 300));
    const axis = r.pick(['x', 'y'] as const);
    const sh = distributeShifts(boxes, axis);
    assert.equal(sh.length, boxes.length);
    if (boxes.length < 3) { assert.ok(sh.every((s) => s.dx === 0 && s.dy === 0)); continue; }
    const st = (b: Box) => (axis === 'x' ? b.x : b.y), sz = (b: Box) => (axis === 'x' ? b.w : b.h);
    const moved = boxes.map((b, i) => ({ s: st(b) + (axis === 'x' ? sh[i]!.dx : sh[i]!.dy), z: sz(b), i, o: st(b) }));
    assert.ok(boxes.every((_, i) => (axis === 'x' ? sh[i]!.dy : sh[i]!.dx) === 0));
    const ord = [...moved].sort((a, b) => a.o - b.o || a.i - b.i);
    assert.ok(near(ord[0]!.s, ord[0]!.o) && near(ord.at(-1)!.s, ord.at(-1)!.o), `seed ${seed}: 头尾动了`);
    const gaps = ord.slice(1).map((m, k) => m.s - (ord[k]!.s + ord[k]!.z));
    assert.ok(gaps.every((g) => near(g, gaps[0]!, 1e-6)), `seed ${seed}: 间隔不一样 ${gaps}`);
  }
});

const rtf = (r: Rng): Transform => ({ x: r.int(-400, 400), y: r.int(-400, 400), scale_x: r.pick([0.1, 0.5, 1, 2, 3.5]), scale_y: r.pick([0.1, 0.5, 1, 2, 3.5]), rotation: r.pick([0, 90, -90, 180, 33.3, -170, r.int(-180, 180)]), flip_h: r.chance(0.3), flip_v: r.chance(0.3) });
const rquad = (r: Rng): Quad => { const x = r.int(-500, 500), y = r.int(-500, 500), w = r.int(1, 500), h = r.int(1, 500); return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]; };
test('拖动时的 retf：换过去再换回来原样回来；自己换自己不动；多层一起缩放 scaleTogether 缩放系数永远让每层缩放落在 0.01–50', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const a = rtf(r), b = rtf(r), q = rquad(r);
    const back = retf(retf(q, a, b, 1080, 1920), b, a, 1080, 1920);
    back.forEach((p, i) => assert.ok(near(p[0], q[i]![0], 1e-6) && near(p[1], q[i]![1], 1e-6), `seed ${seed}: 角 ${i} ${p} != ${q[i]}`));
    retf(q, a, a, 1080, 1920).forEach((p, i) => assert.ok(near(p[0], q[i]![0]) && near(p[1], q[i]![1]), `seed ${seed}: 自己换自己动了`));
  }
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const list: LayerBox[] = Array.from({ length: r.int(1, 4) }, (_, i) => withQuad({ clip: video(`c${i}`, 0, 1), track: { id: 't', kind: 'video', clips: [] }, quad: rquad(r), tf: { ...rtf(r), scale_x: r.pick([0.2, 1, 3]), scale_y: r.pick([0.2, 1, 3]) }, crop: { left: 0, top: 0, right: 0, bottom: 0 }, trackPlaced: false }));
    const box = union(list.map((l) => aabb(l.quad)));
    const h = r.pick(Object.values(HANDLES).filter((x) => x.hx && x.hy));
    const { tfs, factor } = scaleTogether(list, box, h, r.int(-3000, 3000), r.int(-3000, 3000), r.chance(0.3), 1080, 1920);
    for (const l of list) {
      const o = tfs[l.clip.id]!;
      assert.ok(o.scale_x >= 0.01 - 1e-4 && o.scale_x <= 50 + 1e-4 && o.scale_y >= 0.01 - 1e-4 && o.scale_y <= 50 + 1e-4, `seed ${seed}: 缩放 ${o.scale_x},${o.scale_y} 出了范围（系数 ${factor}）`);
      assert.ok(Number.isFinite(o.x) && Number.isFinite(o.y));
    }
    const same = scaleTogether(list, box, h, 0, 0, false, 1080, 1920);
    assert.equal(same.factor, 1);
    for (const l of list) assert.ok(near(same.tfs[l.clip.id]!.scale_x, l.tf.scale_x, 1e-3), `seed ${seed}: 没拖却缩了`);
  }
});

test('B028 白框 frameOf 照真框算：用任意位置/缩放/转角/镜像造一个框，白框的中心、宽高、角度原样还原（不是写死的比例）；点 inside 判断跟框一致', () => {
  const SW = 1080, SH = 1920;
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const tf = rtf(r);
    const a = (tf.rotation * Math.PI) / 180, ux = [Math.cos(a), Math.sin(a)], uy = [-Math.sin(a), Math.cos(a)];
    const cx = SW / 2 + tf.x, cy = SH / 2 + tf.y;
    const a0 = r.int(-300, 100), a1 = a0 + r.int(2, 400), b0 = r.int(-300, 100), b1 = b0 + r.int(2, 400);
    const pt = (u: number, v: number): [number, number] => [cx + ux[0]! * u + uy[0]! * v, cy + ux[1]! * u + uy[1]! * v];
    const corners: Quad = [pt(a0, b0), pt(a1, b0), pt(a1, b1), pt(a0, b1)];
    const quad = r.chance(0.5) ? corners : ([corners[1], corners[0], corners[3], corners[2]] as Quad);
    const box = withQuad({ clip: video('c', 0, 1), track: { id: 't', kind: 'video', clips: [] }, quad, tf, crop: { left: 0, top: 0, right: 0, bottom: 0 }, trackPlaced: false });
    const f = frameOf(box, SW, SH);
    const mid = pt((a0 + a1) / 2, (b0 + b1) / 2);
    assert.ok(near(f.w, a1 - a0, 1e-6) && near(f.h, b1 - b0, 1e-6), `seed ${seed}: 宽高 ${f.w}×${f.h} 应是 ${a1 - a0}×${b1 - b0}`);
    assert.ok(near(f.cx, mid[0], 1e-6) && near(f.cy, mid[1], 1e-6), `seed ${seed}: 中心`);
    assert.equal(f.rot, tf.rotation);
    const l = localOf(box, SW, SH);
    assert.ok(near(l.a0, a0) && near(l.a1, a1) && near(l.b0, b0) && near(l.b1, b1), `seed ${seed}: localOf`);
    assert.ok(inside(box, mid[0], mid[1]), `seed ${seed}: 中心点不在框里`);
    const far = pt(a1 + 50, b1 + 50);
    assert.ok(!inside(box, far[0], far[1]), `seed ${seed}: 框外的点被当成在框里`);
  }
});

test('layerBox（估的框）：中心在舞台中心 + 位移；没缩没转没裁时就是整个舞台；toLocal 把四个角换回素材的 (0,0)(1,0)(1,1)(0,1)', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const SW = r.pick([1080, 1920, 720]), SH = r.pick([1920, 1080, 1280]);
    const p = { version: 1, name: '', stage: { width: SW, height: SH, fps: { num: 30, den: 1 } }, settings: { magnet: false, linkage: false }, tracks: [] } as never;
    const tf = { ...rtf(r), rotation: r.pick([0, 90, 33, -45]) };
    const crop = { left: r.pick([0, 0.1, 0.25]), top: r.pick([0, 0.2]), right: r.pick([0, 0.3]), bottom: r.pick([0, 0.1]) };
    const c = video('c', 0, 1_000_000, { visual: { transform: tf, crop, corner_radius: 0, opacity: 1, blend: 'normal', adjust: {}, anim: {} } });
    const b = layerBox(p, c, { id: 't', kind: 'video', clips: [c] }, 0);
    const [u0, u1, u2, u3] = b.quad.map((q) => toLocal(b, q[0], q[1]));
    const want = [[crop.left, crop.top], [1 - crop.right, crop.top], [1 - crop.right, 1 - crop.bottom], [crop.left, 1 - crop.bottom]];
    [u0, u1, u2, u3].forEach((u, i) => assert.ok(near(u![0]!, want[i]![0]!, 1e-6) && near(u![1]!, want[i]![1]!, 1e-6), `seed ${seed}: 角 ${i} 换回 ${u} 应是 ${want[i]}`));
    const mid = [(b.quad[0][0] + b.quad[2][0]) / 2, (b.quad[0][1] + b.quad[2][1]) / 2];
    assert.ok(near(mid[0]!, SW / 2 + tf.x + 0, 1e-6) || crop.left + crop.right + crop.top + crop.bottom > 0, `seed ${seed}: 中心`);
  }
});

const rview = (r: Rng) => {
  const SW = r.pick([1080, 1920, 3840, 720, 100]), SH = r.pick([1920, 1080, 2160, 1280, 100]);
  const room = { w: r.int(200, 2400), h: r.int(150, 1600) };
  const kFit = Math.min(1.5, (room.w - 24) / SW, (room.h - 24) / SH);
  return { SW, SH, room, kFit: Math.max(0.05, kFit) };
};
test('播放器放大 zoomView / 挪动 panView：结果要么回到「适应」(null)、要么放大倍数在 (1, 上限] 里；画面框长边不超过 4000；挪得再多也不让画面全部跑出播放器；原地挪 0 不变', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const { SW, SH, room, kFit } = rview(r);
    let v: View | null = null;
    for (let i = r.int(1, 6); i > 0; i--) {
      v = r.chance(0.7) ? zoomView(v, r.pick([1.1, 1.5, 2, 5, 0.5, 0.9, 0.1, 30]), [r.int(0, room.w), r.int(0, room.h)], room, kFit, SW, SH) : v ? panView(v, r.int(-3000, 3000), r.int(-3000, 3000), room, kFit, SW, SH) : v;
      if (!v) continue;
      const zmax = kMax(SW, SH) / kFit;
      assert.ok(v.z > 1.0001 - 1e-9 && v.z <= Math.max(1, zmax) + 1e-9 && Number.isFinite(v.cx) && Number.isFinite(v.cy), `seed ${seed}: z=${v.z} 上限 ${zmax} room=${JSON.stringify(room)} k=${kFit} 舞台 ${SW}x${SH}`);
      const f = fitView(v, room, kFit, SW, SH);
      assert.ok(Math.max(f.W, f.H) <= 4001, `seed ${seed}: 画面框 ${f.W}×${f.H} 超过 4000`);
      for (const [pos, size, rm] of [[f.L, f.W, room.w], [f.TOP, f.H, room.h]] as const) {
        if (size + 24 <= rm) assert.equal(pos, Math.round((rm - size) / 2), `seed ${seed}: 放得下却没居中`);
        else assert.ok(pos <= 12 && pos + size >= rm - 12, `seed ${seed}: 画面 [${pos},${pos + size}] 在 ${rm} 宽的播放器里露出了空白`);
      }
      const again = panView(v, 0, 0, room, kFit, SW, SH);
      assert.ok(again && near(again.cx, v.cx, 1e-6) && near(again.cy, v.cy, 1e-6) && again.z === v.z, `seed ${seed}: 原地挪 0 把视角挪动了 ${JSON.stringify([v, again])}`);
    }
  }
});

test('放大以鼠标处为中心：鼠标正好在播放器中心时，放大前后鼠标下面的舞台点不变；放大系数 ≤0 / 适应比例 ≤0 时原样返回', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { SW, SH, room, kFit } = rview(r);
    const at: [number, number] = [room.w / 2, room.h / 2];
    const f0 = fitView(null, room, kFit, SW, SH);
    const under0 = [(at[0] - f0.L) / f0.k, (at[1] - f0.TOP) / f0.k];
    const v = zoomView(null, r.pick([1.5, 2, 4]), at, room, kFit, SW, SH);
    if (v) {
      const f1 = fitView(v, room, kFit, SW, SH);
      const under1 = [(at[0] - f1.L) / f1.k, (at[1] - f1.TOP) / f1.k], tol = 3 / Math.min(f0.k, f1.k) + 1;
      assert.ok(Math.abs(under0[0]! - under1[0]!) <= tol && Math.abs(under0[1]! - under1[1]!) <= tol, `seed ${seed}: 鼠标下的点 ${under0} -> ${under1}`);
    }
    const w = { z: 2, cx: 5, cy: 5 };
    assert.equal(zoomView(w, 0, at, room, kFit, SW, SH), w); assert.equal(zoomView(w, -1, at, room, kFit, SW, SH), w); assert.equal(zoomView(w, 2, at, room, 0, SW, SH), w);
  }
});

test('裁剪换算 rectOfCrop / cropOfRect：看着的框 ↔ core 的四边互相换回来（镜像对调），每边在 0–0.98 之间；一边加对边小于 1', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const W = r.int(20, 2000), H = r.int(20, 2000);
    const tf = { flip_h: r.chance(0.5), flip_v: r.chance(0.5) };
    const crop = { left: r.int(0, 45) / 100, right: r.int(0, 45) / 100, top: r.int(0, 45) / 100, bottom: r.int(0, 45) / 100 };
    const back = cropOfRect(rectOfCrop(crop, tf, W, H), tf, W, H);
    for (const k of ['left', 'right', 'top', 'bottom'] as const) assert.ok(Math.abs(back[k] - crop[k]) <= 1e-4 + 1 / (k === 'left' || k === 'right' ? W : H), `seed ${seed}: ${k} ${crop[k]} -> ${back[k]}`);
    const rect: Rect = { x: r.int(-100, W + 100), y: r.int(-100, H + 100), w: r.int(-50, W + 100), h: r.int(-50, H + 100) };
    const c = cropOfRect(rect, tf, W, H);
    assert.ok(Object.values(c).every((x) => x >= 0 && x <= 0.98 && Number.isFinite(x)), `seed ${seed}: ${JSON.stringify(c)}`);
  }
});

test('裁剪框拖拽 dragCrop / fitAspect / panCrop：结果永远在框里、宽高不小于下限；定了比例就是那个比例（贴边除外）；panCrop 不改大小', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed);
    const box = { w: r.int(60, 1200), h: r.int(60, 1200) };
    const x = r.int(0, box.w - 20), y = r.int(0, box.h - 20);
    const r0: Rect = { x, y, w: r.int(8, box.w - x), h: r.int(8, box.h - y) };
    const hh = r.pick(Object.values(HANDLES));
    const d = { x: r.int(-1500, 1500), y: r.int(-1500, 1500) };
    const ratio = r.pick([null, 16 / 9, 9 / 16, 1, 4 / 3]);
    const out = dragCrop(r0, hh, d, box, ratio);
    const ctx = `seed ${seed}: r0=${JSON.stringify(r0)} h=${JSON.stringify(hh)} d=${JSON.stringify(d)} box=${JSON.stringify(box)} ratio=${ratio} -> ${JSON.stringify(out)}`;
    assert.ok(out.x >= -1e-6 && out.y >= -1e-6 && out.x + out.w <= box.w + 1e-6 && out.y + out.h <= box.h + 1e-6, ctx);
    assert.ok(Number.isFinite(out.w + out.h + out.x + out.y) && out.w > 0 && out.h > 0, ctx);
    if (!ratio) assert.ok(out.w >= 8 - 1e-6 && out.h >= 8 - 1e-6, ctx);
    const pan = panCrop(r0, d, box);
    assert.ok(pan.w === r0.w && pan.h === r0.h && pan.x >= 0 && pan.y >= 0 && pan.x + pan.w <= box.w && pan.y + pan.h <= box.h, `seed ${seed}: panCrop ${JSON.stringify(pan)}`);
    const rt = r.pick([16 / 9, 9 / 16, 1, 4 / 3]);
    const fit = fitAspect(r0, rt, box.w, box.h);
    assert.ok(near(fit.w / fit.h, rt) && fit.x >= -1e-6 && fit.y >= -1e-6 && fit.x + fit.w <= box.w + 1e-6 && fit.y + fit.h <= box.h + 1e-6, `seed ${seed}: fitAspect ${JSON.stringify(fit)}`);
  }
});

test('裁剪框拖拽定了比例时，宽和高也都不小于下限（离对边至少 8 像素）', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed);
    const box = { w: r.int(60, 1200), h: r.int(60, 1200) };
    const x = r.int(0, box.w - 20), y = r.int(0, box.h - 20);
    const r0: Rect = { x, y, w: r.int(8, box.w - x), h: r.int(8, box.h - y) };
    const hh = r.pick(Object.values(HANDLES)), ratio = r.pick([16 / 9, 9 / 16, 4 / 3]);
    const out = dragCrop(r0, hh, { x: r.int(-1500, 1500), y: r.int(-1500, 1500) }, box, ratio);
    assert.ok(near(out.w / out.h, ratio));
    assert.ok(out.x >= -1e-6 && out.y >= -1e-6 && out.x + out.w <= box.w + 1e-6 && out.y + out.h <= box.h + 1e-6);
    assert.ok(out.w >= 8 - 1e-6 && out.h >= 8 - 1e-6, `seed ${seed}: r0=${JSON.stringify(r0)} 把手 ${JSON.stringify(hh)} 比例 ${ratio.toFixed(3)} -> ${JSON.stringify(out)}`);
  }
});

test('播放器挪到头：画面比播放器大的方向，挪到最边上正好露出 12 像素的空白（不多不少）', () => {
  let checked = 0;
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { SW, SH, room, kFit } = rview(r);
    const v = zoomView(null, r.pick([1.5, 2, 5, 30]), [r.int(0, room.w), r.int(0, room.h)], room, kFit, SW, SH);
    if (!v) continue;
    const small = fitView(v, room, kFit, SW, SH);
    for (const dir of [1, -1]) {
      const end = panView(v, dir * 1e6, dir * 1e6, room, kFit, SW, SH);
      if (!end) continue;
      const f = fitView(end, room, kFit, SW, SH);
      for (const [pos, size, rm, pos0] of [[f.L, f.W, room.w, small.L], [f.TOP, f.H, room.h, small.TOP]] as const) {
        if (size + 24 <= rm) continue;
        checked++;
        const want = dir > 0 ? Math.round(rm - size - 12) : 12;
        assert.equal(pos, want, `seed ${seed}: 方向 ${dir}，画面 ${size} 在 ${rm} 宽的播放器里，挪到头应在 ${want}，实际 ${pos}（挪之前 ${pos0}）`);
      }
    }
  }
  assert.ok(checked > 200, `只扫到 ${checked} 种，太少`);
});

test('拉角把手等比：结果角点是拖到的点在对角线上的垂直投影（不是只跟着宽走）', () => {
  let checked = 0;
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const w0 = r.int(20, 600), h0 = r.int(20, 600);
    const rect = { a0: -w0 / 2, a1: w0 / 2, b0: -h0 / 2, b1: h0 / 2 };
    const h = HANDLES[r.pick(['nw', 'ne', 'sw', 'se'])]!;
    const l = { x: r.int(-w0, w0), y: r.int(-h0, h0) };
    const free = resize(rect, h, l, { proportional: false, fromCenter: false });
    const prop = resize(rect, h, l, { proportional: true, fromCenter: false });
    const w = free.kx * w0, hh = free.ky * h0;
    if (w < 3 || hh < 3 || prop.kx < 0.03) continue;
    checked++;
    const resid = (w - prop.kx * w0) * w0 + (hh - prop.ky * h0) * h0;
    assert.ok(Math.abs(resid) < 1e-6 * (w0 * w0 + h0 * h0), `seed ${seed}: 把手 ${JSON.stringify(h)} 拖 ${JSON.stringify(l)} 框 ${w0}x${h0} 残差 ${resid}`);
    assert.ok(Math.abs(prop.kx - prop.ky) < 1e-9, `seed ${seed}: 等比横竖倍数不同`);
  }
  assert.ok(checked > 500, `只扫到 ${checked} 种`);
});

test('放大以鼠标处为中心（鼠标在任意位置）：没被边界夹住的方向，放大前后鼠标下面的舞台点不变', () => {
  let checked = 0;
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const { SW, SH, room, kFit } = rview(r);
    const at: [number, number] = [r.int(0, room.w), r.int(0, room.h)];
    const f0 = fitView(null, room, kFit, SW, SH);
    const v = zoomView(null, r.pick([1.5, 2, 4]), at, room, kFit, SW, SH);
    if (!v) continue;
    const f1 = fitView(v, room, kFit, SW, SH);
    const tol = 3 / Math.min(f0.k, f1.k) + 1;
    for (const [a, L0, L1, size, rm, c] of [[at[0], f0.L, f1.L, f1.W, room.w, v.cx], [at[1], f0.TOP, f1.TOP, f1.H, room.h, v.cy]] as const) {
      const raw = rm / 2 - c * f1.k;
      if (size + 24 <= rm || !(raw < 12 - 2 && raw > rm - size - 12 + 2)) continue;
      checked++;
      const u0 = (a - L0) / f0.k, u1 = (a - L1) / f1.k;
      assert.ok(Math.abs(u0 - u1) <= tol, `seed ${seed}: 鼠标 ${a} 下的舞台点 ${u0} -> ${u1}（容差 ${tol}）`);
    }
  }
  assert.ok(checked > 300, `只扫到 ${checked} 种`);
});

test('量间距 measureGaps（随机两个框，含相贴、重合、差半个像素）：分开的方向正好量出一条线，从靠里的那条边起、长度等于间隙；这个方向交叠且另一方向也碰得上时量两组同侧边的偏移；不到半像素的不画；线都是横平竖直的', () => {
  const seen = { gap: 0, offset: 0, none: 0 };
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed);
    const a = rbox(r, 60), b = r.chance(0.1) ? { ...a } : rbox(r, 60);
    if (r.chance(0.3)) b.x += r.pick([0.25, 0.5, 0.75]);
    if (r.chance(0.15)) b.x = a.x + a.w + r.pick([0, 0.25, 0.5]);
    if (r.chance(0.15)) b.y = a.y + a.h + r.pick([0, 0.25, 0.5]);
    const along = (lo0: number, len0: number, lo1: number, len1: number, crossTouch: boolean): [number, number][] => {
      if (lo0 + len0 <= lo1) return [[lo0 + len0, lo1 - lo0 - len0]];
      if (lo1 + len1 <= lo0) return [[lo1 + len1, lo0 - lo1 - len1]];
      return crossTouch ? [[Math.min(lo0, lo1), Math.abs(lo1 - lo0)], [Math.min(lo0 + len0, lo1 + len1), Math.abs(lo1 + len1 - lo0 - len0)]] : [];
    };
    const touchY = Math.min(a.y + a.h, b.y + b.h) >= Math.max(a.y, b.y), touchX = Math.min(a.x + a.w, b.x + b.w) >= Math.max(a.x, b.x);
    const tidy = (xs: [number, number][]) => xs.filter(([, d]) => d >= 0.5).sort((p, q) => p[0] - q[0] || p[1] - q[1]);
    const lines = measureGaps(a, b);
    const info = `seed ${seed}: a=${JSON.stringify(a)} b=${JSON.stringify(b)} → ${JSON.stringify(lines)}`;
    for (const l of lines) assert.ok((l.w === 0) !== (l.h === 0) && l.w >= 0 && l.h >= 0 && [l.x, l.y, l.w, l.h].every(Number.isFinite), `${info}：线不是横平竖直的`);
    const wantX = tidy(along(a.x, a.w, b.x, b.w, touchY)), wantY = tidy(along(a.y, a.h, b.y, b.h, touchX));
    assert.deepEqual(tidy(lines.filter((l) => l.h === 0).map((l) => [l.x, l.w])), wantX, `${info}：横向`);
    assert.deepEqual(tidy(lines.filter((l) => l.w === 0).map((l) => [l.y, l.h])), wantY, `${info}：竖向`);
    const midY = touchY ? (Math.max(a.y, b.y) + Math.min(a.y + a.h, b.y + b.h)) / 2 : a.y + a.h / 2;
    const midX = touchX ? (Math.max(a.x, b.x) + Math.min(a.x + a.w, b.x + b.w)) / 2 : a.x + a.w / 2;
    for (const l of lines) assert.equal(l.h === 0 ? l.y : l.x, l.h === 0 ? midY : midX, `${info}：线该画在两框碰得上的那一段的正中，碰不上就画在第一个框的中线上`);
    if (wantX.length + wantY.length === 0) seen.none++;
    else if (a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y) seen.gap++;
    else seen.offset++;
  }
  assert.ok(seen.gap > 500 && seen.offset > 500 && seen.none > 100, JSON.stringify(seen));
});
