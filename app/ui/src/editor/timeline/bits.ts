import type { Clip, Op, Project, Track, Us } from '../types.ts';

export const BEAT = '节拍';
const len = (c: Clip): Us => c.len ?? Math.round((c.src_out - c.src_in) / (c.speed && 'constant' in c.speed ? c.speed.constant || 1 : 1));

export function gapsOf(t: Pick<Track, 'clips'>): [Us, Us][] {
  const cs = [...t.clips].sort((a, b) => a.start - b.start);
  const out: [Us, Us][] = [];
  let end = cs[0] ? cs[0].start + len(cs[0]) : 0;
  for (const c of cs.slice(1)) {
    if (c.start > end) out.push([end, c.start]);
    end = Math.max(end, c.start + len(c));
  }
  return out;
}

export function rateOf(text: string): number | null {
  const m = /^\s*[x×]?\s*(\d+(?:\.\d+)?)\s*(%|倍|x|×)?\s*$/i.exec(text);
  if (!m) return null;
  const n = Number(m[1]) / (m[2] === '%' ? 100 : 1);
  return n > 0 && Number.isFinite(n) ? n : null;
}

export function beatOps(p: Project, c: Clip, action: 'add' | 'remove' | 'clear', at: Us): Op[] {
  if (c.source.type !== 'audio' && c.source.type !== 'video') return [];
  const src = c.source.path, end = c.start + len(c);
  let data: { marks?: { id: string; src: string; at: number }[] };
  try { data = JSON.parse(p.meta?.beats ?? '{}'); } catch { return []; }
  if (!data || typeof data !== 'object' || Array.isArray(data) || (data.marks && !Array.isArray(data.marks))) return [];
  const marks = data.marks ?? [];
  const own = (p.markers ?? []).filter((m) => {
    if (m.at < c.start || m.at >= end) return false;
    const rec = marks.find((r) => r.id === m.id);
    return rec ? rec.src === src && rec.at >= c.src_in && rec.at <= c.src_out : m.label === BEAT && m.id.startsWith('beat-' + c.id + '-');
  }).sort((a, b) => Math.abs(at - a.at) - Math.abs(at - b.at));
  const save = (next: typeof marks): Op => ({ op: 'set_project', path: '/meta/beats', value: JSON.stringify({ ...data, marks: next }) });
  if (action === 'add') {
    if (at < c.start || at >= end || own.some((m) => m.at === at)) return [];
    const id = 'beat-' + c.id + '-' + crypto.randomUUID();
    const moment = c.src_in + Math.round((c.src_out - c.src_in) * (c.reverse ? end - at : at - c.start) / len(c));
    return [{ op: 'add_marker', at, id, label: BEAT }, save([...marks, { id, src, at: moment }])];
  }
  const gone = new Set((action === 'clear' ? own : own.slice(0, 1)).map((m) => m.id));
  return gone.size ? [...Array.from(gone, (marker): Op => ({ op: 'remove_marker', marker })), save(marks.filter((r) => !gone.has(r.id)))] : [];
}

export function moveInto(c: Clip, from: Track, to: Track, at: Us, insert: boolean): Op[] {
  if (from.locked || to.locked || at < 0) return [];
  if (!to.clips.some((o) => o.id !== c.id && o.start < at + len(c) && o.start + len(o) > at)) {
    return [{ op: 'move', clip: c.id, start: at, track: to.id }];
  }
  const holding = crypto.randomUUID(), { len: _len, ...clip } = c;
  return [
    { op: 'add_track', id: holding, kind: from.kind },
    { op: 'move', clip: c.id, start: c.start, track: holding },
    { op: 'remove_track', track: holding },
    { op: insert ? 'insert_clip' : 'overwrite_clip', track: to.id, at, clip },
  ];
}

export function wordTicks(c: Clip, words: readonly { text: string; start: Us }[], zoom: number) {
  const ticks: { x: number; text: string }[] = [];
  const span = c.src_out - c.src_in;
  if (span <= 0 || c.reverse || (c.speed && 'curve' in c.speed)) return ticks;
  const scale = len(c) * zoom / (span * 1_000_000);
  let last = -Infinity;
  for (const word of words) {
    if (word.start < c.src_in || word.start >= c.src_out || !word.text.trim()) continue;
    const x = (word.start - c.src_in) * scale;
    if (x - last < 4) continue;
    ticks.push({ x, text: word.text });
    last = x;
  }
  return ticks;
}

export function savedClip(c: Clip, track: Pick<Track, 'caption_style'>): Clip {
  const { len: _len, link: _link, transition: _transition, ...clip } = c;
  if (c.source.type === 'cue') clip.caption_style = structuredClone(c.caption_style ?? track.caption_style);
  return { ...clip, start: 0, id: '' };
}
