import type { Clip, Keyframe, Op, Us } from '../types';

export const VOLUME_MAX = 10;
const SNAP_PX = 3;

export const lineY = (level: number, h: number) => h * (1 - Math.cbrt(Math.min(VOLUME_MAX, Math.max(0, level)) / VOLUME_MAX));
export function levelAtY(y: number, h: number): number {
  if (!(h > 0)) return 1;
  const at = Math.max(0, Math.min(h, y));
  if (Math.abs(at - lineY(1, h)) <= SNAP_PX) return 1;
  return VOLUME_MAX * (1 - at / h) ** 3;
}
export const dbText = (level: number) => (level > 0 ? `${level >= 1 ? '+' : ''}${(20 * Math.log10(level)).toFixed(1)} dB`.replace('+0.0', '0.0').replace('-', '−') : '−∞ dB');

function bezier(x1: number, y1: number, x2: number, y2: number, x: number): number {
  const f = (a: number, b: number, t: number) => 3 * a * t * (1 - t) ** 2 + 3 * b * t * t * (1 - t) + t ** 3;
  let lo = 0, hi = 1;
  for (let i = 0; i < 40; i++) { const m = (lo + hi) / 2; if (f(x1, x2, m) < x) lo = m; else hi = m; }
  return f(y1, y2, (lo + hi) / 2);
}
export function eased(ease: string | undefined, x: number): number {
  if (ease === 'hold' || x <= 0) return 0;
  if (x >= 1) return 1;
  if (ease === 'ease_in') return bezier(0.42, 0, 1, 1, x);
  if (ease === 'ease_out') return bezier(0, 0, 0.58, 1, x);
  if (ease === 'ease_in_out') return bezier(0.42, 0, 0.58, 1, x);
  return x;
}

export function keyLevel(keys: readonly Keyframe[], m: Us): number {
  const first = keys[0];
  if (!first) return 1;
  if (m <= first.at) return first.value;
  for (let i = 1; i < keys.length; i++) {
    const a = keys[i - 1]!, b = keys[i]!;
    if (m < b.at) {
      const x = eased(a.ease, (m - a.at) / Math.max(1, b.at - a.at));
      const ca = Math.cbrt(Math.max(0, a.value)), cb = Math.cbrt(Math.max(0, b.value));
      return (ca + (cb - ca) * x) ** 3;
    }
  }
  return keys[keys.length - 1]!.value;
}

export function fadeGain(local: number, len: number, fadeIn: Us, fadeOut: Us): number {
  if (len <= 0 || (fadeIn <= 0 && fadeOut <= 0)) return 1;
  const k = fadeIn + fadeOut > len ? len / (fadeIn + fadeOut) : 1;
  let g = 1;
  if (fadeIn > 0) g = Math.min(g, local / (fadeIn * k));
  if (fadeOut > 0) g = Math.min(g, (len - local) / (fadeOut * k));
  return Math.max(0, Math.min(1, g));
}

export function momentOf(c: Clip, len: Us, local: Us): Us {
  const f = len > 0 ? Math.max(0, Math.min(1, local / len)) : 0;
  return Math.round(c.src_in + (c.reverse ? 1 - f : f) * (c.src_out - c.src_in));
}
export function localOf(c: Clip, len: Us, m: Us): Us {
  const f = (m - c.src_in) / Math.max(1, c.src_out - c.src_in);
  return Math.round((c.reverse ? 1 - f : f) * len);
}

export function heardAt(c: Clip, len: Us, local: Us, keys: readonly Keyframe[]): number {
  const a = c.audio;
  return (a?.volume ?? 1) * keyLevel(keys, momentOf(c, len, local)) * fadeGain(local, len, a?.fade_in ?? 0, a?.fade_out ?? 0);
}

export function clearVolumeOps(c: Clip, len: Us, playhead: Us): Op[] {
  const keys = c.keyframes?.volume;
  if (!keys?.length) return [];
  const at = momentOf(c, len, playhead - c.start);
  const level = (c.audio?.volume ?? 1) * keyLevel(keys, at);
  return [
    { op: 'set', clip: c.id, path: '/keyframes/volume', value: [] },
    { op: 'set', clip: c.id, path: '/audio/volume', value: +Math.min(10, Math.max(0, level)).toFixed(6) },
  ];
}
