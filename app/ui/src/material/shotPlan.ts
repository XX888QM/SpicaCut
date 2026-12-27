import type { Commands, MediaItem, Project } from '../api/types.ts';
import { STILL_LEN } from '../lib/ops.ts';
import { sourceRange } from './sourceRange.ts';

export const filters = ['all', 'portrait', 'landscape', 'square', 'hd', 'sound', 'silent', 'multi', 'marked', 'unused'] as const;
export type ShotFilter = typeof filters[number];
type Sample = Commands['media_shots'][1][number];

export function matchesFilter(m: MediaItem, filter: ShotFilter, used: Set<string>) {
  const { width = 0, height = 0 } = m;
  const sized = m.kind !== 'audio' && width > 0 && height > 0;
  switch (filter) {
    case 'all': return true;
    case 'portrait': return sized && height > width;
    case 'landscape': return sized && width > height;
    case 'square': return sized && width === height;
    case 'hd': return sized && Math.min(width, height) >= 1080;
    case 'sound': return m.kind === 'video' && m.hasAudio;
    case 'silent': return m.kind === 'video' && !m.hasAudio;
    case 'multi': return (m.audioStreams ?? 0) > 1;
    case 'marked': return m.kind !== 'image' && (m.markIn != null || m.markOut != null);
    case 'unused': return !m.missing && !used.has(m.path);
  }
}

export const shotKey = (m: MediaItem) => JSON.stringify([m.path, m.kind, m.addedAt, m.modifiedAt, m.size, m.duration, m.width, m.height, m.markIn, m.markOut]);

export function pickShot(m: MediaItem, samples: Sample[], stage: Project['stage']) {
  if (m.missing || m.kind === 'audio') return;
  const still = m.kind === 'image';
  const total = still ? STILL_LEN : m.duration ?? 0;
  if (!Number.isSafeInteger(total) || total <= 0) return;
  const bounds = sourceRange(m.markIn ?? null, m.markOut ?? null, total);
  if (!bounds) return;
  const [from, to] = bounds;
  const marked = m.markIn != null || m.markOut != null;
  const fit = !!m.width && !!m.height && Math.abs(m.width * stage.height / (m.height * stage.width) - 1) < 0.01;
  let best;
  for (const sample of samples) {
    const { at, end, sharp, light } = sample;
    const until = still ? to : Math.min(to, end ?? to);
    if (!Number.isSafeInteger(at) || !Number.isSafeInteger(until) || at < from || at >= until ||
      !Number.isFinite(sharp) || sharp < 0 || !Number.isFinite(light) || light < 0 || light > 1) continue;
    const detail = sharp / (sharp + 120);
    const score = 0.55 * detail + 0.35 * light + (fit ? 0.1 : 0);
    if (best && best.score >= score) continue;
    const length = marked ? until - from : Math.min(STILL_LEN, until - from);
    const start = Math.max(from, Math.min(at - Math.floor(length / 2), until - length));
    const range: [number, number] = [start, start + length];
    best = { m, sample, range, score, fit, marked, detail: Math.round(detail * 100), light: Math.round(light * 100) };
  }
  return best;
}

export type Shot = NonNullable<ReturnType<typeof pickShot>>;
