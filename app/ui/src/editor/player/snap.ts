import type { Quad, Transform } from '../types';
import type { LayerBox } from './layers';

export const SNAP_PX = 6;

export interface Box { x: number; y: number; w: number; h: number }
export interface Guide { axis: 'x' | 'y'; at: number }

const anchorsOf = (start: number, size: number): [number, number, number] => [start, start + size / 2, start + size];

export function nearestAnchor(mine: readonly number[], axis: 'x' | 'y', targets: readonly Box[], tol: number): { delta: number; at: number } | null {
  let best: { delta: number; at: number } | null = null;
  for (const t of targets) {
    const theirs = axis === 'x' ? anchorsOf(t.x, t.w) : anchorsOf(t.y, t.h);
    for (const a of mine) for (const b of theirs) {
      const delta = b - a;
      if (Math.abs(delta) <= tol && (!best || Math.abs(delta) < Math.abs(best.delta))) best = { delta, at: b };
    }
  }
  return best;
}

export function snapMove(moved: Box, targets: readonly Box[], tol: number): { dx: number; dy: number; guides: Guide[] } {
  if (!(tol > 0)) return { dx: 0, dy: 0, guides: [] };
  const sx = nearestAnchor(anchorsOf(moved.x, moved.w), 'x', targets, tol);
  const sy = nearestAnchor(anchorsOf(moved.y, moved.h), 'y', targets, tol);
  return { dx: sx?.delta ?? 0, dy: sy?.delta ?? 0, guides: [...(sx ? [{ axis: 'x' as const, at: sx.at }] : []), ...(sy ? [{ axis: 'y' as const, at: sy.at }] : [])] };
}

export function aabb(q: readonly (readonly [number, number])[]): Box {
  const xs = q.map((p) => p[0]), ys = q.map((p) => p[1]);
  const x = Math.min(...xs), y = Math.min(...ys);
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
}
export function union(boxes: readonly Box[]): Box {
  const x = Math.min(...boxes.map((b) => b.x)), y = Math.min(...boxes.map((b) => b.y));
  return { x, y, w: Math.max(...boxes.map((b) => b.x + b.w)) - x, h: Math.max(...boxes.map((b) => b.y + b.h)) - y };
}
export const boxInside = (a: Box, area: Box) => a.x >= area.x && a.y >= area.y && a.x + a.w <= area.x + area.w && a.y + a.h <= area.y + area.h;

export interface Local { a0: number; a1: number; b0: number; b1: number }
export interface Handle { hx: -1 | 0 | 1; hy: -1 | 0 | 1 }
export const HANDLES: Record<string, Handle> = {
  nw: { hx: -1, hy: -1 }, ne: { hx: 1, hy: -1 }, se: { hx: 1, hy: 1 }, sw: { hx: -1, hy: 1 },
  n: { hx: 0, hy: -1 }, s: { hx: 0, hy: 1 }, e: { hx: 1, hy: 0 }, w: { hx: -1, hy: 0 },
};

export function resize(r: Local, h: Handle, l: { x: number; y: number }, mods: { proportional: boolean; fromCenter: boolean },
  snap?: { targets: readonly Box[]; tol: number; cx: number; cy: number }): { kx: number; ky: number; shift: [number, number]; guides: Guide[] } {
  const w0 = r.a1 - r.a0, h0 = r.b1 - r.b0, span = mods.fromCenter ? 2 : 1;
  let w = h.hx ? Math.max(2, w0 + l.x * h.hx * span) : w0;
  let hh = h.hy ? Math.max(2, h0 + l.y * h.hy * span) : h0;
  if (mods.proportional) {
    const k = h.hx && h.hy ? Math.max(0.02, (w * w0 + hh * h0) / (w0 * w0 + h0 * h0)) : h.hx ? w / w0 : hh / h0;
    w = w0 * k; hh = h0 * k;
  }
  const guides: Guide[] = [];
  if (snap && snap.tol > 0 && !mods.fromCenter) {
    const sx = h.hx ? nearestAnchor([h.hx > 0 ? snap.cx + r.a0 + w : snap.cx + r.a1 - w], 'x', snap.targets, snap.tol) : null;
    const sy = h.hy ? nearestAnchor([h.hy > 0 ? snap.cy + r.b0 + hh : snap.cy + r.b1 - hh], 'y', snap.targets, snap.tol) : null;
    if (mods.proportional) {
      if (sx && (!sy || Math.abs(sx.delta) <= Math.abs(sy.delta))) { w += sx.delta * h.hx; hh = (h0 * w) / w0; guides.push({ axis: 'x', at: sx.at }); }
      else if (sy) { hh += sy.delta * h.hy; w = (w0 * hh) / h0; guides.push({ axis: 'y', at: sy.at }); }
    } else {
      if (sx) { w += sx.delta * h.hx; guides.push({ axis: 'x', at: sx.at }); }
      if (sy) { hh += sy.delta * h.hy; guides.push({ axis: 'y', at: sy.at }); }
    }
    if (mods.proportional && Math.min(w, hh) < 2) {
      const k = 2 / Math.min(w0, h0);
      w = w0 * k; hh = h0 * k;
      guides.length = 0;
    } else {
      w = Math.max(2, w); hh = Math.max(2, hh);
    }
  }
  const kx = w / w0, ky = hh / h0;
  return { kx, ky, shift: pivotShift(r, h, kx, ky, mods.fromCenter), guides };
}

export function pivotShift(r: Local, h: Handle, kx: number, ky: number, fromCenter: boolean): [number, number] {
  const px = fromCenter || !h.hx ? (r.a0 + r.a1) / 2 : h.hx > 0 ? r.a0 : r.a1;
  const py = fromCenter || !h.hy ? (r.b0 + r.b1) / 2 : h.hy > 0 ? r.b0 : r.b1;
  return [px * (1 - kx), py * (1 - ky)];
}

export type AlignEdge = 'left' | 'hcenter' | 'right' | 'top' | 'vcenter' | 'bottom';
export const ALIGN_EDGES: AlignEdge[] = ['left', 'hcenter', 'right', 'top', 'vcenter', 'bottom'];

export function alignShift(edge: AlignEdge, b: Box, to: Box): { dx: number; dy: number } {
  return {
    dx: edge === 'left' ? to.x - b.x : edge === 'right' ? to.x + to.w - (b.x + b.w) : edge === 'hcenter' ? to.x + to.w / 2 - (b.x + b.w / 2) : 0,
    dy: edge === 'top' ? to.y - b.y : edge === 'bottom' ? to.y + to.h - (b.y + b.h) : edge === 'vcenter' ? to.y + to.h / 2 - (b.y + b.h / 2) : 0,
  };
}

export function distributeShifts(boxes: readonly Box[], axis: 'x' | 'y'): { dx: number; dy: number }[] {
  const out = boxes.map(() => ({ dx: 0, dy: 0 }));
  if (boxes.length < 3) return out;
  const start = (b: Box) => (axis === 'x' ? b.x : b.y), size = (b: Box) => (axis === 'x' ? b.w : b.h);
  const order = boxes.map((b, i) => ({ b, i })).sort((p, q) => start(p.b) - start(q.b));
  const first = order[0]!.b, last = order.at(-1)!.b;
  const gap = (start(last) + size(last) - start(first) - order.reduce((s, { b }) => s + size(b), 0)) / (order.length - 1);
  let cursor = start(first);
  for (const { b, i } of order) {
    const d = cursor - start(b);
    out[i] = axis === 'x' ? { dx: d, dy: 0 } : { dx: 0, dy: d };
    cursor += size(b) + gap;
  }
  return out;
}

export function axesOf(tf: Transform, SW: number, SH: number) {
  const a = (tf.rotation * Math.PI) / 180;
  return { cx: SW / 2 + tf.x, cy: SH / 2 + tf.y, ux: [Math.cos(a), Math.sin(a)] as const, uy: [-Math.sin(a), Math.cos(a)] as const };
}

export function localOf(b: LayerBox, SW: number, SH: number) {
  const { cx, cy, ux, uy } = axesOf(b.tf, SW, SH);
  const pa = b.quad.map(([x, y]) => (x - cx) * ux[0] + (y - cy) * ux[1]), pb = b.quad.map(([x, y]) => (x - cx) * uy[0] + (y - cy) * uy[1]);
  return { a0: Math.min(...pa), a1: Math.max(...pa), b0: Math.min(...pb), b1: Math.max(...pb) };
}

export function frameOf(b: LayerBox, SW: number, SH: number) {
  const r = localOf(b, SW, SH), { cx, cy, ux, uy } = axesOf(b.tf, SW, SH);
  const ma = (r.a0 + r.a1) / 2, mb = (r.b0 + r.b1) / 2;
  return { cx: cx + ux[0] * ma + uy[0] * mb, cy: cy + ux[1] * ma + uy[1] * mb, w: r.a1 - r.a0, h: r.b1 - r.b0, rot: b.tf.rotation };
}

export function retf(q: Quad, from: Transform, to: Transform, SW: number, SH: number): Quad {
  const f = axesOf(from, SW, SH), g = axesOf(to, SW, SH);
  const kx = to.scale_x / (from.scale_x || 1), ky = to.scale_y / (from.scale_y || 1);
  return q.map(([x, y]) => {
    const la = ((x - f.cx) * f.ux[0] + (y - f.cy) * f.ux[1]) * kx, lb = ((x - f.cx) * f.uy[0] + (y - f.cy) * f.uy[1]) * ky;
    return [g.cx + g.ux[0] * la + g.uy[0] * lb, g.cy + g.ux[1] * la + g.uy[1] * lb];
  }) as Quad;
}

export function scaleTogether(list: LayerBox[], box: Box, h: Handle, dx: number, dy: number, center: boolean, sw: number, sh: number) {
  const span = center ? 2 : 1;
  let factor = 1 + span * (dx * h.hx * box.w + dy * h.hy * box.h) / Math.max(1, box.w ** 2 + box.h ** 2);
  const scales = list.flatMap(({ tf }) => [tf.scale_x, tf.scale_y]);
  factor = Math.max(0.01 / Math.min(...scales), Math.min(factor, 50 / Math.max(...scales)));
  const x = box.x + box.w * (center ? 0.5 : h.hx < 0 ? 1 : 0) - sw / 2;
  const y = box.y + box.h * (center ? 0.5 : h.hy < 0 ? 1 : 0) - sh / 2;
  const tfs = Object.fromEntries(list.map(({ clip, tf }) => [clip.id, {
    ...tf, x: +(x + (tf.x - x) * factor).toFixed(2), y: +(y + (tf.y - y) * factor).toFixed(2),
    scale_x: +(tf.scale_x * factor).toFixed(4), scale_y: +(tf.scale_y * factor).toFixed(4),
  }]));
  return { tfs, factor };
}

export function measureGaps(a: Box, b: Box) {
  const lines: { x: number; y: number; w: number; h: number }[] = [];
  for (const horizontal of [true, false]) {
    const [x, y, w, h] = horizontal ? ['x', 'y', 'w', 'h'] as const : ['y', 'x', 'h', 'w'] as const;
    const lo = Math.max(a[y], b[y]), hi = Math.min(a[y] + a[h], b[y] + b[h]);
    const at = hi >= lo ? (lo + hi) / 2 : a[y] + a[h] / 2;
    const line = (l: number, r: number) => {
      const start = Math.min(l, r), d = Math.abs(r - l);
      if (d >= 0.5) lines.push(horizontal ? { x: start, y: at, w: d, h: 0 } : { x: at, y: start, w: 0, h: d });
    };
    if (a[x] + a[w] <= b[x]) line(a[x] + a[w], b[x]);
    else if (b[x] + b[w] <= a[x]) line(b[x] + b[w], a[x]);
    else if (hi >= lo) { line(a[x], b[x]); line(a[x] + a[w], b[x] + b[w]); }
  }
  return lines;
}
