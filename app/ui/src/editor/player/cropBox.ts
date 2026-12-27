import type { Crop, Transform } from '../types';

export interface Rect { x: number; y: number; w: number; h: number }
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

export const CROP_ASPECTS = ['free', 'original', '16:9', '9:16', '1:1', '4:3', '3:4'] as const;
export type CropAspect = (typeof CROP_ASPECTS)[number];
export function aspectRatio(a: CropAspect, own: { w: number; h: number }): number | null {
  if (a === 'free') return null;
  if (a === 'original') return own.w / (own.h || 1);
  const [w, h] = a.split(':').map(Number);
  return w! / h!;
}

export function rectOfCrop(c: Crop, tf: Pick<Transform, 'flip_h' | 'flip_v'>, W: number, H: number): Rect {
  const l = tf.flip_h ? c.right : c.left, r = tf.flip_h ? c.left : c.right, t = tf.flip_v ? c.bottom : c.top, b = tf.flip_v ? c.top : c.bottom;
  return { x: W * l, y: H * t, w: W - W * l - W * r, h: H - H * t - H * b };
}
export function cropOfRect(r: Rect, tf: Pick<Transform, 'flip_h' | 'flip_v'>, W: number, H: number): Crop {
  const f = (n: number, of: number) => Math.round(clamp(n / (of || 1), 0, 0.98) * 1e4) / 1e4;
  const l = f(r.x, W), rr = f(W - r.x - r.w, W), t = f(r.y, H), b = f(H - r.y - r.h, H);
  return { left: tf.flip_h ? rr : l, right: tf.flip_h ? l : rr, top: tf.flip_v ? b : t, bottom: tf.flip_v ? t : b };
}

export function fitAspect(rect: Rect, ratio: number, W: number, H: number): Rect {
  const fw = Math.min(W, H * ratio), fh = fw / ratio;
  const cx = rect.x + rect.w / 2, cy = rect.y + rect.h / 2;
  return { x: clamp(cx - fw / 2, 0, W - fw), y: clamp(cy - fh / 2, 0, H - fh), w: fw, h: fh };
}

export function dragCrop(r0: Rect, h: { hx: -1 | 0 | 1; hy: -1 | 0 | 1 }, d: { x: number; y: number }, box: { w: number; h: number }, ratio: number | null, min = 8): Rect {
  let l = r0.x, t = r0.y, r = r0.x + r0.w, b = r0.y + r0.h;
  if (h.hx < 0) l = clamp(l + d.x, 0, r - min);
  if (h.hx > 0) r = clamp(r + d.x, l + min, box.w);
  if (h.hy < 0) t = clamp(t + d.y, 0, b - min);
  if (h.hy > 0) b = clamp(b + d.y, t + min, box.h);
  if (!ratio) return { x: l, y: t, w: r - l, h: b - t };
  const roomW = h.hx > 0 ? box.w - l : h.hx < 0 ? r : box.w;
  const roomH = h.hy > 0 ? box.h - t : h.hy < 0 ? b : box.h;
  const desired = Math.max(h.hx ? r - l : 0, h.hy ? (b - t) * ratio : 0);
  const minW = Math.min(box.w, box.h * ratio, Math.max(min, min * ratio));
  const w = Math.max(minW, Math.min(desired, roomW, roomH * ratio)), hh = w / ratio;
  const x = h.hx ? (h.hx > 0 ? l : r - w) : r0.x + (r0.w - w) / 2;
  const y = h.hy ? (h.hy > 0 ? t : b - hh) : r0.y + (r0.h - hh) / 2;
  return { x: clamp(x, 0, box.w - w), y: clamp(y, 0, box.h - hh), w, h: hh };
}

export const panCrop = (r0: Rect, d: { x: number; y: number }, box: { w: number; h: number }): Rect =>
  ({ ...r0, x: clamp(r0.x + d.x, 0, box.w - r0.w), y: clamp(r0.y + d.y, 0, box.h - r0.h) });
