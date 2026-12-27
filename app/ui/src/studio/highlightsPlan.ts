import type { Clip, Project } from '../api/types.ts';
import { clipLen } from '../lib/ops.ts';

export const S = 1_000_000;
export type Length = 15 | 30 | 60;
export type Mode = 'mix' | Length;
export interface Cue { start: number; end: number; text: string }
export interface Pick { start: number; end: number; title: string; target: Length; checked: boolean; uniform?: boolean }

export async function highlightSource(project: Project) {
  const timeline = Array.isArray(project.timelines) ? project.timelines.find(t => !t.body)?.id : undefined;
  const bytes = new TextEncoder().encode(JSON.stringify([timeline, project.stage, project.tracks]));
  const digest = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(digest), n => n.toString(16).padStart(2, '0')).join('');
}

export function pictureClips(project: Project): Clip[] {
  const tracks = project.tracks.filter(t => t.kind === 'video' && !t.hidden && t.clips.some(c => !c.disabled));
  const track = tracks.find(t => t.main) ?? tracks[0];
  return (track?.clips ?? []).filter(c => !c.disabled).sort((a, b) => a.start - b.start);
}

export function directPreview(project: Project): Clip | undefined {
  const sources = project.tracks.flatMap(t => t.clips.filter(c =>
    ['audio','video','compound'].includes(c.source.type)).map(c => ({t,c})));
  if (sources.length !== 1) return;
  const {t,c} = sources[0]!;
  const audio = c.audio as {muted?: boolean; volume?: number; voice?: string; denoise?: boolean; fade_in?: number; fade_out?: number} | undefined;
  if (t.hidden || t.muted || (!t.solo && project.tracks.some(track => track.solo)) || c.disabled || c.reverse || c.face_mask
    || audio?.muted || (audio?.volume ?? 1) !== 1 || audio?.voice || audio?.denoise || audio?.fade_in || audio?.fade_out
    || (c.keyframes as {volume?: unknown[]} | undefined)?.volume?.length) return;
  if (c.source.type === 'video' && (c.src_in ?? 0) === 0 && c.src_out === c.source.duration
    && (!c.speed || ('constant' in c.speed && c.speed.constant === 1))) return c;
}

export function captions(project: Project): Cue[] {
  const rows = project.tracks.filter(t => t.kind === 'caption' && !t.hidden).map(t =>
    t.clips.flatMap(c => !c.disabled && typeof c.source.text === 'string' && c.source.text.trim()
      ? [{ start: c.start, end: c.start + clipLen(c), text: c.source.text.trim() }] : []));
  return rows.sort((a, b) => b.length - a.length)[0]?.sort((a, b) => a.start - b.start) ?? [];
}

export function transcript(lines: {at: number; end: number; text: string}[]): Cue[] {
  return lines.filter(l => Number.isFinite(l.at) && l.at >= 0 && Number.isFinite(l.end) && l.end > l.at && typeof l.text === 'string' && l.text.trim())
    .map(l => ({ start: Math.round(l.at * S), end: Math.round(l.end * S), text: l.text.trim() }));
}

export function within(lines: Cue[], from: number, to: number): Cue[] {
  let prev = from;
  return lines.flatMap(l => {
    const start = Math.max(prev, l.start), end = Math.min(to, l.end);
    if (end <= start) return [];
    prev = end;
    return [{ start, end, text: l.text }];
  });
}

const words = new Intl.Segmenter(undefined, { granularity: 'word' });
function terms(s: string) {
  const set = new Set<string>();
  for (const w of words.segment(s.toLowerCase().normalize('NFKC'))) {
    if (w.isWordLike && (w.segment.length > 1 || /\d/u.test(w.segment))) set.add(w.segment);
  }
  return set;
}

function overlap(a: Set<string>, b: Set<string>) {
  let count = 0;
  for (const word of a) if (b.has(word)) count++;
  return count / Math.max(1, Math.sqrt(a.size * b.size));
}

export function heading(s: string) {
  const line = s.replace(/\s+/g, ' ').trim();
  return Array.from(line).slice(0, 32).join('');
}

function spacedShots(shots: Clip[], total: number, mode: Mode, count: number): Pick[] {
  const min = (mode === 'mix' ? 15 : mode) * S;
  const slots = shots.map(c => ({
    start: c.start, length: Math.min(clipLen(c), total - c.start), name: heading(c.name ?? ''), n: 0,
  })).filter(s => s.length >= min);
  for (let i = 0; i < count; i++) {
    const best = slots.reduce<typeof slots[number] | undefined>((a, b) =>
      !a || b.length / (1 + b.n) > a.length / (1 + a.n) ? b : a, undefined);
    if (!best || best.length < (best.n + 1) * min) break;
    best.n++;
  }
  const picks: Pick[] = [];
  for (const s of slots.filter(s => s.n)) {
    const lengths: Length[] = Array(s.n).fill(mode === 'mix' ? 15 : mode);
    let spare = s.length - s.n * min;
    if (mode === 'mix') {
      for (const [i, wanted] of [15, 30, 60, 30, 15].entries()) {
        if (i >= s.n) break;
        const length = wanted === 60 && spare >= 45 * S ? 60 : wanted >= 30 && spare >= 15 * S ? 30 : 15;
        lengths[i] = length;
        spare -= (length - 15) * S;
      }
    }
    let offset = s.start;
    lengths.forEach((target, i) => {
      const start = offset + Math.round(spare * i / Math.max(1, s.n - 1));
      picks.push({ start, end: start + target * S, target, title: s.name ? s.name + ' ' + (picks.length + 1) : '', checked: true, uniform: true });
      offset += target * S;
    });
  }
  return picks;
}

export function suggest(lines: Cue[], shots: Clip[], total: number, mode: Mode, count: number): Pick[] {
  const spoken = lines.length > 0;
  const rows = (spoken ? lines : shots.map(c => ({ start: c.start, end: c.start + clipLen(c), text: c.name || '' })))
    .filter(c => c.start >= 0 && c.start < total && c.end > c.start)
    .map(c => ({ ...c, end: Math.min(c.end, total), words: terms(c.text) }));
  const edges = new Set(shots.map(c => c.start));
  const breaks = rows.map((r, i) => {
    if (!i || !spoken) return 1;
    const pause = Math.max(0, r.start - rows[i - 1]!.end) / S;
    const prev = new Set(rows.slice(Math.max(i - 3, 0), i).flatMap(x => [...x.words]));
    const next = new Set(rows.slice(i, i + 3).flatMap(x => [...x.words]));
    return Math.min(1, pause) + 0.7 * (1 - overlap(prev, next)) + (edges.has(r.start) ? 0.45 : 0);
  });
  const selected: (Pick & { words: Set<string> })[] = [];
  const targets: Length[] = mode === 'mix'
    ? [...(total >= 96 * S ? [60 as const] : []), ...(total >= 55 * S ? [30 as const] : []), 15, 30, 15, 15, 15]
    : Array(5).fill(mode);
  for (const target of targets) {
    const span = target * S;
    let best: typeof selected[number] | undefined, bestScore = -Infinity;
    for (let i = 0; i < rows.length; i++) {
      const first = rows[i]!, start = first.start;
      if (selected.some(p => start >= p.start && start < p.end)) continue;
      let end = start, fit = -Infinity, last = i;
      for (let j = i; j < rows.length; j++) {
        const r = rows[j]!;
        if (j > i && (r.start - rows[j - 1]!.end > 4 * S || r.start - start >= span * 1.1)) break;
        const tail = spoken ? r.end : Math.min(r.end, start + span);
        if (tail - start > span * 1.1 || selected.some(p => start < p.end && tail > p.start)) break;
        const ratio = (tail - start) / span;
        if (ratio < 0.5 && !(target === 15 && total < span && tail - start >= 3 * S)) continue;
        const score = (breaks[j + 1] ?? 1) * 0.55 - 5 * Math.abs(1 - ratio);
        if (score > fit) { fit = score; end = tail; last = j; }
        if (!spoken && tail < r.end) break;
      }
      if (end === start) continue;
      const chunk = rows.slice(i, last + 1);
      const bag = new Set(chunk.flatMap(x => [...x.words]));
      const similar = spoken ? Math.max(0, ...selected.map(p => overlap(bag, p.words))) : 0;
      const title = heading(first.text);
      if (spoken && (similar >= 0.8 || selected.some(p => p.title === title))) continue;
      const hook = /[?!]/u.test(title.normalize('NFKC')) ? 1 : /\d/u.test(title) ? 0.55 : 0;
      const score = fit + breaks[i]! + (target === 15 ? 1.25 : 0.4) * hook - 2.5 * similar;
      if (score > bestScore) {
        bestScore = score;
        best = { start, end, target, title, words: bag, checked: true };
      }
    }
    if (best) selected.push(best);
    if (selected.length >= count) break;
  }
  if ((!spoken || !selected.length) && selected.length < count) {
    const spaced = spacedShots(shots, total, mode, count);
    if (spaced.length > selected.length) return spaced;
  }
  return selected.sort((a, b) => a.target - b.target || a.start - b.start)
    .map(({ start, end, title, target, checked }) => ({ start, end, title, target, checked }));
}

export function validPick(p: Pick, total: number) {
  return !!p.title.trim() && p.title.length <= 80 && Number.isSafeInteger(p.start) && Number.isSafeInteger(p.end)
    && p.start >= 0 && p.end <= total && p.end - p.start >= S && p.end - p.start <= 120 * S;
}

export function manualRange(shots: Clip[], picks: Pick[], target: Length) {
  const used = picks.filter(p => p.checked && p.start < p.end).sort((a, b) => a.start - b.start);
  let best: {start: number; end: number} | undefined;
  for (const c of shots) {
    let start = c.start;
    const edge = c.start + clipLen(c);
    for (const p of [...used, {start: edge, end: edge}]) {
      const end = Math.min(p.start, edge, start + target * S);
      if (end - start >= S && (!best || end - start > best.end - best.start)) best = {start, end};
      if (end - start === target * S) return best;
      start = Math.max(start, p.end);
      if (start >= edge) break;
    }
  }
  return best;
}
