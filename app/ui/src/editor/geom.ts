import { SECOND, type Clip, type Project, type Track, type Us } from './types.ts';
import { t } from '../i18n/index.ts';

export function clipLen(c: Clip): Us {
  if (c.len != null) return c.len;
  const s = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
  return Math.round((c.src_out - c.src_in) / (s || 1));
}
export const clipEnd = (c: Clip): Us => c.start + clipLen(c);
export const projectEnd = (p: Project): Us => Math.max(0, ...p.tracks.flatMap((t) => t.clips.map(clipEnd)));

export const frameUs = (p: Project): Us => Math.round((SECOND * p.stage.fps.den) / p.stage.fps.num);

export function timecode(t: Us, fps = 30): string {
  const f = Math.floor((Math.max(0, t) / SECOND) * fps + 1e-6);
  const fr = Math.round(fps);
  const s = Math.floor(f / fr), pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}:${pad(f % fr)}`;
}
export function shortDur(t: Us): string {
  const s = t / SECOND;
  return s < 60 ? `${s.toFixed(1)}s` : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
}

export function humanName(c: Clip): string {
  const s = c.source;
  if (c.name) return 'path' in s ? c.name.replace(/\.[^./]{1,5}$/, '') : c.name;
  if (s.type === 'text' || s.type === 'cue') return s.text;
  if ('path' in s) return s.path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, '');
  if (s.type === 'sticker' || s.type === 'effect') return s.name;
  return s.type === 'template' || s.type === 'solid' || s.type === 'compound' ? t(`editor.kind.${s.type}`) : '';
}

export function clipTone(c: Clip): string {
  const t = c.source.type;
  return t === 'video' || t === 'freeze' || t === 'compound' ? 'video' : t === 'cue' ? 'text' : t === 'solid' || t === 'template' ? 'image' : t;
}

export type SelKind = 'none' | 'video' | 'image' | 'text' | 'caption' | 'audio' | 'other';
export function selKind(c: Clip | undefined): SelKind {
  if (!c) return 'none';
  const t = c.source.type;
  if (t === 'video' || t === 'freeze' || t === 'compound') return 'video';
  if (t === 'image' || t === 'solid' || t === 'sticker') return 'image';
  if (t === 'text' || t === 'template') return 'text';
  if (t === 'cue') return 'caption';
  if (t === 'audio') return 'audio';
  return 'other';
}

export function lanes(p: Project): { above: Track[]; main: Track | undefined; below: Track[] } {
  const main = p.tracks.find((t) => t.main) ?? p.tracks.find((t) => t.kind === 'video');
  const above = p.tracks.filter((t) => t !== main && t.kind !== 'audio').reverse();
  const below = p.tracks.filter((t) => t.kind === 'audio');
  return { above, main, below };
}

export function findClip(p: Project, id: string): { clip: Clip; track: Track } | undefined {
  for (const track of p.tracks) for (const clip of track.clips) if (clip.id === id) return { clip, track };
  return undefined;
}

export function visibleRange(clips: readonly Clip[], from: Us, to: Us): [number, number] {
  let lo = 0, hi = clips.length;
  while (lo < hi) { const m = (lo + hi) >> 1; if (clipEnd(clips[m]!) < from) lo = m + 1; else hi = m; }
  let end = lo;
  while (end < clips.length && clips[end]!.start <= to) end++;
  return [lo, end];
}

export function nearest(points: readonly Us[], t: Us, maxUs: Us): Us | null {
  let best: Us | null = null;
  for (const p of points) if (Math.abs(p - t) <= maxUs && (best === null || Math.abs(p - t) < Math.abs(best - t))) best = p;
  return best;
}

export function capture(el: Element, id: number) {
  try { el.setPointerCapture(id); } catch {  }
}
