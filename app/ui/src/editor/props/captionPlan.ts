import type { CaptionStyle, Op, Track, WordTime } from '../types.ts';
import { replacer, type GlossaryEntry } from '../../talk/glossary.ts';

export type Scope = 'track' | 'selected' | 'all';
export type Line = 'main' | 'second' | 'both';

export function scopeOf(tracks: Track[], trackId: string, selected: string[], scope: Scope) {
  const ids = new Set(selected);
  return tracks.filter((t) => t.kind === 'caption' && (scope !== 'track' || t.id === trackId))
    .map((t) => ({ ...t, clips: t.clips.filter((c) => c.source.type === 'cue' && (scope !== 'selected' || ids.has(c.id))) }))
    .filter((t) => t.clips.length);
}

function correctedWords(words: WordTime[] | undefined, before: string, after: string): WordTime[] {
  if (!words?.length || words.map((w) => w.text).join('') !== before || [...before].length !== [...after].length) return [];
  const chars = [...after];
  let i = 0;
  return words.map((w) => ({ ...w, text: chars.slice(i, i += [...w.text].length).join('') }));
}

export function replacementPlan(tracks: Track[], entries: GlossaryEntry[], line: Line) {
  const replace = replacer(entries);
  const rows: { id: string; start: number; track: string; before: string; after: string; op: Extract<Op, {op: 'edit_cue'}> }[] = [];
  let blank = 0, reset = 0;
  for (const track of tracks) {
    if (track.locked) continue;
    for (const c of track.clips) {
      const q = c.source;
      if (q.type !== 'cue') continue;
      const text = line === 'second' ? q.text : replace(q.text);
      const second = line === 'main' || !q.second ? q.second : replace(q.second);
      if (text === q.text && second === q.second) continue;
      if (!text.trim()) { blank++; continue; }
      const op: Extract<Op, {op: 'edit_cue'}> = { op: 'edit_cue', clip: c.id };
      if (text !== q.text) {
        op.text = text;
        op.words = correctedWords(q.words, q.text, text);
        if (q.words?.length && !op.words.length) reset++;
      }
      if (second !== q.second) op.second = second;
      const show = (main: string, sub?: string) => [op.text !== undefined && main, op.second !== undefined && sub].filter(Boolean).join('\n');
      rows.push({ id: c.id, start: c.start, track: track.name || track.id, before: show(q.text, q.second), after: show(text, second), op });
    }
  }
  return { rows, blank, reset };
}

export function stylePlan(tracks: Track[], style: CaptionStyle | null | undefined, scope: Scope) {
  const ops: Op[] = [];
  let count = 0;
  if (!style) return { count, ops };
  const same = (other?: CaptionStyle | null) => JSON.stringify(other) === json;
  const json = JSON.stringify(style);
  for (const t of tracks) {
    if (t.locked) continue;
    const byTrack = scope !== 'selected' && !same(t.caption_style);
    if (byTrack) ops.push({ op: 'set_track', track: t.id, path: '/caption_style', value: style });
    for (const c of t.clips) {
      if (same(c.caption_style ?? t.caption_style)) continue;
      count++;
      if (c.caption_style || scope === 'selected') ops.push({ op: 'set', clip: c.id, path: '/caption_style', value: style });
    }
  }
  return { count, ops };
}
