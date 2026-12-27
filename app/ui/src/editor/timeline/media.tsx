import * as React from 'react';
import { useStore } from '../store';
import type { Us, Waveform } from '../types';
import { useTheme } from '../../theme';

const cache = new Map<string, unknown>();
const pending = new Map<string, Promise<unknown>>();
function useCached<T>(key: string | null, load: () => Promise<T>): T | undefined {
  const [, bump] = React.useReducer((n: number) => n + 1, 0);
  const hit = key ? (cache.get(key) as T | undefined) : undefined;
  React.useEffect(() => {
    if (!key || cache.has(key)) return;
    let live = true;
    let p = pending.get(key) as Promise<T> | undefined;
    if (!p) { p = load(); pending.set(key, p); }
    p.then((v) => { cache.set(key, v); pending.delete(key); if (live) bump(); }, () => pending.delete(key));
    return () => { live = false; };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return hit;
}

const level = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, 2 ** Math.ceil(Math.log2(Math.max(1, n)))));

export function useFilmstrip(path: string | null, count: number) {
  const store = useStore();
  const n = level(count, 4, 512);
  const key = path ? `t|${path}|${n}` : null;
  return useCached(key, () => store.backend.thumbs(path!, n, 320, 180));
}

export function useAspects(paths: readonly string[]): Record<string, number> {
  const store = useStore();
  const [, bump] = React.useReducer((n: number) => n + 1, 0);
  const key = (p: string) => `t|${p}|4`;
  const want = paths.filter((p) => !cache.has(key(p)));
  React.useEffect(() => {
    let live = true;
    for (const p of want) {
      let q = pending.get(key(p));
      if (!q) { q = store.backend.thumbs(p, 4, 320, 180); pending.set(key(p), q); }
      q.then((v) => { cache.set(key(p), v); pending.delete(key(p)); if (live) bump(); }, () => pending.delete(key(p)));
    }
    return () => { live = false; };
  }, [want.join('\n')]); // eslint-disable-line react-hooks/exhaustive-deps
  const out: Record<string, number> = {};
  for (const p of paths) {
    const f = cache.get(key(p)) as { thumbW: number; thumbH: number } | undefined;
    if (f?.thumbW && f.thumbH) out[p] = f.thumbW / f.thumbH;
  }
  return out;
}

export function useWaveform(path: string | null, pxPerSec: number) {
  const store = useStore();
  const n = level(pxPerSec, 4, 1024);
  const key = path ? `w|${path}|${n}` : null;
  return useCached(key, () => store.backend.waveform(path!, n));
}

export function slicePeaks(w: Waveform | undefined, from: Us, to: Us): number[] | undefined {
  if (!w) return undefined;
  const a = Math.floor((from / 1e6) * w.perSec), b = Math.ceil((to / 1e6) * w.perSec);
  return w.peaks.slice(Math.max(0, a), Math.max(a + 1, b)).map(([lo, hi]) => Math.max(Math.abs(lo), Math.abs(hi)) / 32767);
}

export function Wave({ peaks, width, height, color }: { peaks: number[] | undefined; width: number; height: number; color: string }) {
  const ref = React.useRef<HTMLCanvasElement>(null);
  const { theme } = useTheme();
  const w = Math.max(1, Math.min(4096, Math.round(width)));
  React.useEffect(() => {
    const c = ref.current;
    if (!c || !peaks?.length) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    c.width = w * dpr; c.height = height * dpr;
    const g = c.getContext('2d')!;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, w, height);
    g.fillStyle = getComputedStyle(c).getPropertyValue(color).trim();
    const mid = height / 2, bars = Math.min(peaks.length, Math.floor(w / 2));
    for (let i = 0; i < bars; i++) {
      const v = peaks[Math.floor((i / bars) * peaks.length)]!;
      const h = Math.max(1, v * mid);
      g.fillRect((i * w) / bars, mid - h, Math.max(1, w / bars - 0.6), h * 2);
    }
  }, [peaks, w, height, color, theme]);
  return <canvas ref={ref} className="ed-wave" style={{ width, height }} aria-hidden />;
}
