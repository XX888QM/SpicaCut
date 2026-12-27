import { RESOLUTIONS, type Resolution } from '../lib/format.ts';

export const FRAMES = ['9:16', '16:9', '3:4', '4:3', '1:1', '4:5', '21:9'] as const;
export const DRAFT_FPS = [23.976, 24, 25, 29.97, 30, 50, 59.94, 60] as const;
export const GIF_LONG = [320, 480, 640, 800, 1080] as const;
export const GIF_FPS = [10, 12, 15, 20, 24] as const;
export const LOUDNESS = [-14, -16, -23] as const;
export const RANGES_MAX = 100;

export function ratioOf(frame: string): [number, number] | null {
  const m = /^\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)\s*$/.exec(frame);
  if (!m) return null;
  const a = Number(m[1]), b = Number(m[2]);
  if (Math.min(a, b) < 0.01 || Math.max(a, b) > 42949672.95 || a / b < 0.25 || a / b > 4) return null;
  const w = Math.round(a * 100), h = Math.round(b * 100);
  return w <= 4 * h && h <= 4 * w ? [w / 100, h / 100] : null;
}

export function draftRes(w: number, h: number): Resolution | '' {
  const short = Math.min(w, h);
  return (Object.keys(RESOLUTIONS) as Resolution[]).find((r) => RESOLUTIONS[r] === short) ?? '';
}

export function outSize(stageW: number, stageH: number, res: Resolution | '', frame: string): { width: number; height: number } {
  const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);
  const r = frame ? ratioOf(frame) : null;
  if (!r && !res) return { width: stageW & ~1, height: stageH & ~1 };
  const [aw, ah] = r ?? [stageW, stageH];
  const short = res ? RESOLUTIONS[res] : Math.min(stageW, stageH);
  return aw <= ah ? { width: even(short), height: even((short * ah) / aw) } : { width: even((short * aw) / ah), height: even(short) };
}

export function filmShare(stageW: number, stageH: number, frame: string, fill: 'contain' | 'cover'): number {
  const r = frame ? ratioOf(frame) : null;
  if (!r || fill === 'cover') return 1;
  const a = stageW / stageH, b = r[0] / r[1];
  return Math.min(a, b) / Math.max(a, b);
}

export function fpsOf(num: number, den: number, steps: readonly number[]): number {
  const f = num / (den || 1);
  return steps.find((s) => Math.abs(s - f) < 0.01) ?? Math.round(f * 1000) / 1000;
}

export function parseTime(s: string): number | null {
  const parts = s.trim().split(':');
  if (!parts.length || parts.length > 3 || parts.some((p) => !/^\d+(?:\.\d+)?$/.test(p))) return null;
  const secs = parts.reduce((acc, p) => acc * 60 + Number(p), 0);
  return Number.isSafeInteger(Math.round(secs * 1e6)) ? Math.round(secs * 1e6) : null;
}

export function showTime(us: number): string {
  const s = Math.floor(us / 1e6);
  const part = String(us % 1e6).padStart(6, '0').replace(/0+$/, '');
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}${part ? '.' + part : ''}`;
}

export function badRange(ranges: [number, number][], total: number): number | null {
  if (!ranges.length || ranges.length > RANGES_MAX) return 0;
  const i = ranges.findIndex(([a, b]) => !(a >= 0 && b > a && b <= total));
  return i < 0 ? null : i + 1;
}

export function everySeconds(total: number, n: number): number[] {
  const step = Math.max(0.5, n) * 1e6;
  const out: number[] = [];
  for (let at = 0; at < total && out.length <= 200; at += step) out.push(Math.round(at));
  return out;
}
