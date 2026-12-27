
export interface Run { from: number; to: number; font?: string; size?: number; weight?: number; color?: string }
export type RunKey = 'font' | 'size' | 'weight' | 'color';
const KEYS: RunKey[] = ['font', 'size', 'weight', 'color'];
type Style = Partial<Pick<Run, RunKey>>;
export const MIXED = Symbol('mixed');

export const count = (s: string) => [...s].length;
export const charAt = (s: string, utf16: number) => [...s.slice(0, utf16)].length;

function expand(runs: readonly Run[], n: number): Style[] {
  const per: Style[] = Array.from({ length: n }, () => ({}));
  for (const r of runs) for (let i = Math.max(0, r.from); i < Math.min(n, r.to); i++) for (const k of KEYS) if (r[k] !== undefined) (per[i] as Record<string, unknown>)[k] = r[k];
  return per;
}
const same = (a: Style, b: Style) => KEYS.every((k) => a[k] === b[k]);
function compress(per: Style[]): Run[] {
  const out: Run[] = [];
  per.forEach((s, i) => {
    if (!KEYS.some((k) => s[k] !== undefined)) return;
    const last = out.at(-1);
    if (last && last.to === i && same(last, s)) last.to = i + 1;
    else out.push({ from: i, to: i + 1, ...s });
  });
  return out;
}

export function styleRuns(runs: readonly Run[], n: number, from: number, to: number, patch: Partial<Record<RunKey, unknown>>): Run[] {
  const per = expand(runs, n);
  for (let i = Math.max(0, from); i < Math.min(n, to); i++) {
    for (const [k, v] of Object.entries(patch)) {
      if (v === null || v === undefined) delete (per[i] as Record<string, unknown>)[k];
      else (per[i] as Record<string, unknown>)[k] = v;
    }
  }
  return compress(per);
}

export function runValue(runs: readonly Run[], n: number, from: number, to: number, key: RunKey): unknown {
  const per = expand(runs, n).slice(from, to);
  if (!per.length) return undefined;
  const first = per[0]![key];
  return per.every((s) => s[key] === first) ? first : MIXED;
}

export function shiftRuns(runs: readonly Run[], before: string, after: string): Run[] {
  const a = [...before], b = [...after];
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  const per = expand(runs, a.length);
  return compress([...per.slice(0, p), ...Array.from({ length: b.length - p - s }, () => ({})), ...per.slice(a.length - s)]);
}

export type Place = 'top' | 'middle' | 'bottom';
export const PLACES: Place[] = ['top', 'middle', 'bottom'];
export function placeAt(p: Place, w: number, h: number): number {
  const tall = h > w;
  return p === 'middle' ? 0.5 : p === 'top' ? (tall ? 0.18 : 0.1) : tall ? 0.72 : 0.88;
}
export const yOfHeight = (pct: number, h: number) => Math.round((pct / 100 - 0.5) * h);
export const heightOfY = (y: number, h: number) => +((y / h + 0.5) * 100).toFixed(1);
export const placeOf = (y: number, w: number, h: number): Place | null => PLACES.find((p) => Math.abs(heightOfY(y, h) - placeAt(p, w, h) * 100) < 0.5) ?? null;

export const LANGS: [string, string][] = [
  ['en', 'English'], ['zh', '简体中文'], ['zh-TW', '繁體中文'], ['ja', '日本語'], ['ko', '한국어'], ['es', 'Español'], ['fr', 'Français'], ['de', 'Deutsch'],
  ['pt', 'Português'], ['ru', 'Русский'], ['ar', 'العربية'], ['hi', 'हिन्दी'], ['id', 'Bahasa Indonesia'], ['vi', 'Tiếng Việt'], ['th', 'ไทย'], ['it', 'Italiano'],
];

import type { Clip, Op, Us } from '../types.ts';

export function splitWords(c: Clip, track: string, text: string, caret: number, frame: Us, id: string, splitAt?: Us): Op[] {
  const q = c.source, left = text.slice(0, caret).trim(), right = text.slice(caret).trim();
  if (q.type !== 'cue' || !left || !right || c.link || c.src_out - c.src_in < frame * 2) return [];
  const ratio = count(left) / (count(left) + count(right));
  const words = text === q.text ? q.words ?? [] : [];
  let mid = c.src_in + Math.round((c.src_out - c.src_in) * ratio);
  let cut = 0;
  if (words.length && words.map((w) => w.text).join('') === text) {
    let n = 0;
    for (const w of words) {
      n += w.text.length;
      if (n > caret) break;
      cut++;
      if (n === caret && cut < words.length) { mid = words[cut]!.start; break; }
    }
    if (n !== caret) cut = 0;
  }
  if (splitAt !== undefined) mid = c.src_in + splitAt - c.start;
  mid = Math.max(c.src_in + frame, Math.min(mid, c.src_out - frame));
  const at = c.start + mid - c.src_in;
  const other = [...(q.second ?? '')], across = Math.round(other.length * ratio);
  const { len: _len, transition: _tr, ...base } = c;
  return [
    { op: 'trim', clip: c.id, edge: 'end', to: at, ripple: false },
    { op: 'edit_cue', clip: c.id, text: left, words: words.slice(0, cut), second: other.slice(0, across).join('') },
    { op: 'add_clip', track, clip: { ...base, id, start: at, src_in: mid, source: { type: 'cue', text: right, words: cut ? words.slice(cut) : [], second: other.slice(across).join('') || undefined } } },
  ];
}

export function spokenLines(clips: Clip[]) {
  const sorted = clips.filter((c) => (c.source.type === 'cue' || c.source.type === 'text') && c.source.text.trim()).sort((a, b) => a.start - b.start);
  return { at: sorted[0]?.start, text: sorted.map((c) => 'text' in c.source ? c.source.text.trim() : '').join('\n') };
}
