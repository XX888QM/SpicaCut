import type { Clip, Op } from '../types';
import { TEMPLATES, type Tpl } from './templates.gen.ts';

export interface MediaIn { path: string; video: boolean; secs?: number }
export interface Frame { fit: 'cover' | 'contain'; x: number; y: number; zoom: number }
export interface Fill { media?: MediaIn[]; texts?: Record<string, string>; theme?: number; vars?: Record<string, string>;
   frames?: Record<string, Frame>;
   hide?: number[];
   starts?: Record<string, number> }
export type Params = { fill?: Fill } & Record<string, unknown>;

export function tplOf(c: Clip | undefined): Tpl | undefined {
  if (c?.source.type !== 'template' || paramsOf(c).make) return undefined;
  return tplById(c.source.template);
}
export function tplById(template: string): Tpl | undefined {
  const id = template.replace(/^templates\//, '').replace(/^yx-/, '');
  return Object.hasOwn(TEMPLATES, id) ? TEMPLATES[id] : undefined;
}
export const paramsOf = (c: Clip): Params => ((c.source as { params?: Params }).params ?? {}) as Params;

function tidy(p: Params, fill: Fill): Params {
  const f: Fill = { ...fill };
  for (const k of ['texts', 'vars', 'frames', 'starts'] as const) if (f[k] && !Object.keys(f[k]!).length) delete f[k];
  for (const k of ['media', 'hide'] as const) if (f[k] && !f[k]!.length) delete f[k];
  const { fill: _, ...rest } = p;
  return Object.keys(f).length ? { ...rest, fill: f } : rest;
}

export function withText(p: Params, tpl: Tpl, id: string, text: string): Params {
  const f = tpl.fields.find((x) => x.id === id);
  if (!f) return p;
  const texts = { ...p.fill?.texts };
  const v = [...text].slice(0, f.max).join('');
  if (!v.trim() || v === f.default) delete texts[id];
  else texts[id] = v;
  return tidy(p, { ...p.fill, texts });
}
export const textOf = (p: Params, tpl: Tpl, id: string) => p.fill?.texts?.[id] ?? tpl.fields.find((x) => x.id === id)?.default ?? '';

const defaults = (p: Params, tpl: Tpl) => tpl.themes?.[p.fill?.theme ?? 0] ?? tpl.vars;

export function withTheme(p: Params, tpl: Tpl, theme: number): Params {
  if (!tpl.themes?.[theme]) return p;
  const vars = { ...p.fill?.vars };
  for (const k of tpl.edit) delete vars[k];
  return tidy(p, { ...p.fill, theme, vars });
}

export function withVar(p: Params, tpl: Tpl, key: string, color: string | null): Params {
  const vars = { ...p.fill?.vars };
  if (color === null || color.toLowerCase() === (defaults(p, tpl)[key] ?? '').toLowerCase()) delete vars[key];
  else vars[key] = color;
  return tidy(p, { ...p.fill, vars });
}
export const varOf = (p: Params, tpl: Tpl, key: string) => p.fill?.vars?.[key] ?? defaults(p, tpl)[key] ?? '#000000';

export function mediaAt(p: Params, i: number): MediaIn | null {
  const m = p.fill?.media ?? [];
  return m.length ? m[i % m.length]! : null;
}
export function withMedia(p: Params, tpl: Tpl, i: number, media: MediaIn): Params {
  const n = Math.max(tpl.slots.length, p.fill?.media?.length ?? 0, i + 1);
  const list = Array.from({ length: n }, (_, j) => mediaAt(p, j)).map((m) => m ?? media);
  list[i] = media;
  const starts = { ...p.fill?.starts };
  delete starts[i];
  return tidy(p, { ...p.fill, media: list, starts });
}

export function startMax(p: Params, tpl: Tpl, i: number): number | null {
  const m = mediaAt(p, i), s = tpl.slots[i];
  if (!m?.video || !m.secs || !s || stretches(tpl)) return null;
  const max = Math.floor((m.secs - s.secs) * 10 + 1e-6) / 10;
  return max >= 0.1 ? max : null;
}
export const stretches = (tpl: Tpl) => tpl.slots.some((x) => x.video);
export const startOf = (p: Params, i: number) => p.fill?.starts?.[i] ?? 0;
export function withStart(p: Params, tpl: Tpl, i: number, secs: number | null): Params {
  const max = startMax(p, tpl, i);
  const v = secs === null || max === null || !Number.isFinite(secs) ? 0 : Math.round(Math.min(max, Math.max(0, secs)) * 10) / 10;
  const starts = { ...p.fill?.starts };
  if (v > 0) starts[i] = v;
  else delete starts[i];
  return tidy(p, { ...p.fill, starts });
}

export const FRAME0: Frame = { fit: 'cover', x: 0.5, y: 0.5, zoom: 1 };
export const frameOf = (p: Params, i: number): Frame => ({ ...FRAME0, ...p.fill?.frames?.[i] });
const clamp = (v: number, lo: number, hi: number, fallback: number) => Number.isNaN(v) ? fallback : Math.round(Math.min(hi, Math.max(lo, v)) * 1000) / 1000;
export function withFrame(p: Params, i: number, change: Partial<Frame> | null): Params {
  const frames = { ...p.fill?.frames };
  const prev = frameOf(p, i);
  const f = { ...prev, ...change };
  const next: Frame = { fit: f.fit === 'contain' ? 'contain' : 'cover', x: clamp(f.x, 0, 1, prev.x), y: clamp(f.y, 0, 1, prev.y), zoom: clamp(f.zoom, 1, 3, prev.zoom) };
  if (!change || (Object.keys(FRAME0) as (keyof Frame)[]).every((k) => next[k] === FRAME0[k])) delete frames[i];
  else frames[i] = next;
  return tidy(p, { ...p.fill, frames });
}

export const hiddenOf = (p: Params, i: number) => !!p.fill?.hide?.includes(i);
export function withHidden(p: Params, i: number, hidden: boolean): Params {
  const hide = new Set(p.fill?.hide ?? []);
  if (hidden) hide.add(i);
  else hide.delete(i);
  return tidy(p, { ...p.fill, hide: [...hide].sort((a, b) => a - b) });
}

export const setParams = (c: Clip, p: Params): Op => ({ op: 'set', clip: c.id, path: '/source/params', value: p }) as Op;
