import type { Clip, MediaItem, Op, Project, ShelfEntry } from '../api/types.ts';
import { clipLen, STILL_LEN } from '../lib/ops.ts';
import { parseTime } from '../material/timedLines.ts';
import { ignore as zhStop, particles } from '../i18n/zh/broll.ts';
import { ignore as enStop } from '../i18n/en/broll.ts';

export type ShelfLinks = { paths?: string[]; folders?: string[]; details?: Record<string, { tags?: string; collection?: string; note?: string }> };
export type Asset = { path: string; name: string; local?: MediaItem; labels: string };
export type Match = { at: number; text: string; keyword: string; choices: Asset[]; limit: number; suggested: number; frame: number };
export type Shot = { at: number; media: MediaItem; length: number };

const segmenter = new Intl.Segmenter('zh-CN', { granularity: 'word' });
const stop = new Set([...zhStop, ...enStop]);
const norm = (s: string) => s.normalize('NFKC').toLowerCase().trim();
const split = (s: string) => norm(s).split(/[\s\p{Punctuation}|]+/u).filter(Boolean);
const cjk = /\p{Script=Han}/u;

export function assets(project: Project, media: MediaItem[], entries: ShelfEntry[], links: ShelfLinks): Asset[] {
  const used = new Set(project.tracks.filter(tr => tr.main).flatMap(tr => tr.clips.map(c => c.source.path)));
  for (const m of media) if (m.from && used.has(m.path)) used.add(m.from);
  const seen = new Set<string>();
  const out: Asset[] = [];
  const add = (file: ShelfEntry | MediaItem, local?: MediaItem) => {
    if (file.missing || seen.has(file.path)) return;
    seen.add(file.path);
    if (local?.from) seen.add(local.from);
    if (used.has(file.path) || (local?.from && used.has(local.from))) return;
    if (local ? local.kind === 'audio' : !/\.(mp4|mov|m4v|mkv|avi|webm|mts|m2ts|jpg|jpeg|png|heic|webp|gif|bmp|tiff|avif|svg|ogv)$/i.test(file.path)) return;
    const meta = links.details?.[file.path] ?? (local?.from ? links.details?.[local.from] : undefined);
    out.push({ path: file.path, name: file.name, local, labels: [meta?.tags, meta?.collection, meta?.note].filter(Boolean).join(' ') });
  };
  for (const m of media) add(m, m);
  for (const file of entries) add(file);
  return out;
}

function features(text: string, custom: string[], groups: string[][]) {
  const source = norm(text).replace(/[_-]+/g, ' ');
  const tokens = new Set(Array.from(segmenter.segment(source)).filter(s => s.isWordLike).map(s => s.segment));
  const has = (word: string) => cjk.test(word) ? source.includes(word) : tokens.has(word);
  const result = new Map<string, string>();
  for (const token of tokens) {
    if (token.length >= (cjk.test(token) ? 2 : 3) && /\p{L}/u.test(token) && !stop.has(token)) result.set(token, token);
  }
  for (const run of source.match(/\p{Script=Han}+/gu) ?? []) {
    for (let i = 0; i + 2 <= run.length; i++) {
      const pair = run.slice(i, i + 2);
      if (![...pair].some(c => particles.includes(c)) && !stop.has(pair)) result.set(pair, pair);
    }
  }
  for (const words of groups) {
    const hit = words.find(has);
    if (hit) result.set('~' + words[0], hit);
  }
  for (const term of custom) if (has(term)) result.set(term, term);
  return result;
}

function wordTime(cue: Clip, keyword: string): number {
  const words = cue.source.words;
  if (!Array.isArray(words) || !words.length || cue.reverse || (cue.speed && !('constant' in cue.speed))) return cue.start;
  const joined = words.map(w => norm(w.text ?? '')).join('');
  const pos = joined.indexOf(keyword);
  if (pos < 0) return cue.start;
  let offset = 0;
  for (const word of words) {
    offset += norm(word.text ?? '').length;
    if (offset <= pos) continue;
    const at = cue.start + Math.round((word.start - (cue.src_in ?? 0)) / (cue.speed?.constant ?? 1));
    return Number.isSafeInteger(at) && at >= cue.start && at < cue.start + clipLen(cue) ? at : cue.start;
  }
  return cue.start;
}

function filmEnd(p: Project): number {
  let end = 0;
  for (const track of p.tracks) {
    if (track.kind === 'caption') continue;
    for (const c of track.clips) end = Math.max(end, c.start + clipLen(c));
  }
  return end;
}

export function matchShots(p: Project, files: Asset[], input: string) {
  const clips = p.tracks.filter(t => !t.hidden).flatMap(t => t.clips).filter(c => !c.disabled);
  const cues = clips.filter(c => c.source.type === 'cue' && typeof c.source.text === 'string');
  const frame = Math.round(1e6 * p.stage.fps.den / p.stage.fps.num);
  const end = filmEnd(p);
  const custom: string[] = [];
  const groups: string[][] = [];
  const timed: { at: number; text: string }[] = [];
  let badLine = 0;
  input.split('\n').forEach((line, i) => {
    const value = norm(line);
    const [time = '', ...rest] = value.split(/\s+/);
    if (!time.includes(':') && !(rest.length && parseTime(time) !== null)) {
      if (value.includes('=')) { const same = value.split('=').map(w => w.trim()).filter(Boolean); if (same.length > 1) groups.push(same); }
      else custom.push(...split(value));
      return;
    }
    const at = Math.round((parseTime(time) ?? -1) * 1e6);
    if (!rest.length || at < 0 || at >= end) { badLine ||= i + 1; return; }
    timed.push({ at, text: rest.join(' ') });
  });
  const wanted = new Set(features(custom.join(' '), custom, groups).keys());
  const terms = [...new Set([...custom, ...timed.flatMap(v => split(v.text))])];
  const index = new Map<string, Asset[]>();
  for (const file of files) {
    const name = file.name.replace(/\.[^.]+$/, '');
    for (const key of features(name + ' ' + file.labels, terms, groups).keys()) {
      if (!index.has(key)) index.set(key, []);
      index.get(key)!.push(file);
    }
  }
  const matches = new Map<number, Match>();
  const match = (text: string, cue?: Clip, time = 0) => {
    const points = new Map<number, Map<Asset, { weight: number; keyword: string }>>();
    for (const [term, keyword] of features(text, terms, groups)) {
      if (!index.has(term) || (cue && custom.length && !wanted.has(term))) continue;
      const at = cue ? wordTime(cue, keyword) : time;
      if (at + frame > end || (cue && matches.has(at))) continue;
      if (!points.has(at)) points.set(at, new Map());
      const scores = points.get(at)!;
      for (const asset of index.get(term)!) {
        const old = scores.get(asset);
        const weight = (term.startsWith('~') ? 1 : 3) + (custom.includes(keyword) ? 2 : 0);
        scores.set(asset, { weight: (old?.weight ?? 0) + weight, keyword: old?.keyword ?? keyword });
      }
    }
    for (const [at, scores] of points) {
      const choices = [...scores.keys()].sort((a,b) => scores.get(b)!.weight - scores.get(a)!.weight);
      const keyword = scores.get(choices[0]!)!.keyword;
      const suggested = cue ? Math.min(STILL_LEN, cue.start + clipLen(cue) - at) : STILL_LEN;
      matches.set(at, { at, text, keyword, choices, limit: end - at, suggested, frame });
    }
  };
  if (!timed.length || custom.length) for (const cue of cues) match(String(cue.source.text), cue);
  for (const item of timed) match(item.text, undefined, item.at);
  const rows: Match[] = [];
  for (const row of [...matches.values()].sort((a,b) => a.at - b.at)) {
    const prev = rows.at(-1);
    if (prev && (row.at - prev.at < frame || (row.text === prev.text && row.choices[0] === prev.choices[0] && row.at < prev.at + prev.suggested))) continue;
    if (prev) prev.limit = row.at - prev.at;
    rows.push(row);
  }
  for (const row of rows) row.suggested = Math.min(row.limit, Math.max(frame, row.suggested));
  return { rows, end, badLine, hasCues: !!(cues.length || timed.length) };
}

export function maxLength(row: Match, media: MediaItem): number {
  const duration = media.kind === 'video' ? media.duration ?? 0 : media.kind === 'image' ? row.limit : 0;
  return Math.min(row.limit, duration);
}

type Batch = (paths: string[]) => Promise<MediaItem[]>;

export async function mediaBatches(paths: string[], run: Batch, stopped: () => boolean, size = 128) {
  const items: MediaItem[] = [];
  for (let i = 0; i < paths.length; i += size) {
    if (stopped()) return null;
    items.push(...await run(paths.slice(i, i + size)));
  }
  return stopped() ? null : items;
}

export async function chooseMedia(rows: Match[], probe: Batch, stopped: () => boolean) {
  const cache = new Map<string, MediaItem | null>();
  const chosen = new Map<Match, MediaItem>();
  const failed: Asset[] = [];
  let pending = rows;
  while (pending.length) {
    const needed = new Map<string, Asset>();
    pending = pending.filter(row => {
      for (const asset of row.choices) {
        const item = asset.local ?? cache.get(asset.path);
        if (item === undefined) { needed.set(asset.path, asset); return true; }
        if (!item || maxLength(row, item) < row.frame) continue;
        chosen.set(row, item);
        break;
      }
      return false;
    });
    if (!needed.size) break;
    const items = await mediaBatches([...needed.keys()], probe, stopped);
    if (!items) return null;
    for (const item of items) cache.set(item.path, item);
    for (const asset of needed.values()) if (!cache.has(asset.path)) {
      failed.push(asset);
      cache.set(asset.path, null);
    }
  }
  return { chosen, failed };
}

export function overlayOps(p: Project, shots: Shot[], id: string, name: string): Op[] {
  if (!shots.length) return [];
  const end = filmEnd(p);
  const frame = Math.round(1e6 * p.stage.fps.den / p.stage.fps.num);
  const at = p.tracks.findIndex(tr => tr.main) + 1;
  const ops: Op[] = [{ op: 'add_track', kind: 'video', at, id, name }];
  let last = 0;
  for (const shot of shots) {
    const { media, length, at: start } = shot;
    if (!Number.isSafeInteger(start) || start < last || !Number.isSafeInteger(length) || length < frame || start + length > end ||
      !media.path || media.missing ||
      (media.kind !== 'image' && !(media.kind === 'video' && (media.duration ?? 0) >= length))) return [];
    last = start + length;
    const source = media.kind === 'video' ? { type: 'video', path: media.path, duration: media.duration } : { type: 'image', path: media.path };
    ops.push({ op: 'add_clip', track: id, clip: { name: media.name, start, src_in: 0, src_out: length, source, audio: { muted: true }, visual: { fill: { type: 'cover' } } } });
  }
  return ops;
}
