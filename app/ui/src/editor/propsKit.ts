import zhEditor from '../i18n/zh/editor.ts';
import type { Clip, Project, Source, Track, TrackKind } from './types.ts';

export function rng(seed: number) {
  let x = (Math.imul(seed | 0, 0x9e3779b1) | 0) || 1;
  const next = () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; };
  const r = Object.assign(next, {
    int: (lo: number, hi: number) => lo + Math.floor(next() * (hi - lo + 1)),
    pick: <T,>(xs: readonly T[]): T => xs[Math.floor(next() * xs.length)]!,
    chance: (p: number) => next() < p,
    shuffle: <T,>(xs: readonly T[]): T[] => { const a = [...xs]; for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(next() * (i + 1)); [a[i], a[j]] = [a[j]!, a[i]!]; } return a; },
  });
  for (let i = 0; i < 4; i++) next();
  return r;
}
export type Rng = ReturnType<typeof rng>;

export const FPS = { num: 30, den: 1 };
export const FRAME = Math.round(1_000_000 / 30);

export function video(id: string, start: number, len: number, extra: Partial<Clip> = {}): Clip {
  return { id, start, src_in: 0, src_out: len, source: { type: 'video', path: `${id}.mp4`, duration: len * 3 }, ...extra };
}
export function cue(id: string, start: number, len: number, text: string = zhEditor['editor.trackKind.caption']): Clip {
  return { id, start, src_in: 0, src_out: len, source: { type: 'cue', text } };
}
export function draft(tracks: Track[], over: Partial<Project> = {}): Project {
  return { version: 1, name: '', stage: { width: 1080, height: 1920, fps: FPS }, settings: { magnet: false, linkage: false }, tracks, ...over };
}

export function randomProject(r: Rng, opts: { tracks?: number; clips?: number; links?: boolean; locks?: boolean } = {}): Project {
  const n = opts.tracks ?? r.int(1, 4);
  const tracks: Track[] = [];
  let seq = 0;
  for (let i = 0; i < n; i++) {
    const kind: TrackKind = i === 0 ? 'video' : r.pick(['video', 'text', 'audio', 'caption', 'sticker'] as const);
    let at = r.chance(0.3) ? r.int(0, 5) * 100_000 : 0;
    const clips: Clip[] = [];
    for (let k = r.int(0, opts.clips ?? 5); k > 0; k--) {
      const len = r.int(1, 40) * 100_000;
      const id = `c${seq++}`;
      const source: Source = kind === 'audio' ? { type: 'audio', path: `${id}.wav`, duration: len * 2 } : kind === 'caption' ? { type: 'cue', text: `${zhEditor['editor.trackKind.caption']}${id}` } : kind === 'text' ? { type: 'text', text: id } : kind === 'sticker' ? { type: 'sticker', name: id } : { type: 'video', path: `${id}.mp4`, duration: len * 2 };
      clips.push({ id, start: at, src_in: 0, src_out: len, source, ...(opts.links && r.chance(0.3) ? { link: `L${r.int(0, 2)}` } : {}) });
      at += len + (r.chance(0.5) ? r.int(1, 10) * 100_000 : 0);
    }
    tracks.push({ id: `t${i}`, kind, ...(i === 0 ? { main: true } : {}), ...(opts.locks && i > 0 && r.chance(0.3) ? { locked: true } : {}), clips });
  }
  return draft(tracks);
}
export const allClips = (p: Project) => p.tracks.flatMap((t) => t.clips);
