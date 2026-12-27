import type { Clip, Dragged, Op, Project, TemplateFill, Track, Us } from '../api/types.ts';
import { sizeFor } from './canvas.ts';
import { t } from '../i18n/index.ts';

const S = 1_000_000;
export const STILL_LEN: Us = 3 * S;
const TEXT_TEMPLATE_LEN: Us = 4 * S;
export const TEXT_SPOT: Record<string, number> = { 标题: -0.3, 底部条: 0.22 };

export function clipLen(c: Clip): Us {
  if (typeof c.len === 'number' && Number.isSafeInteger(c.len) && c.len > 0) return c.len;
  const rate = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
  return Math.round((c.src_out - (c.src_in ?? 0)) / rate);
}

export const mainTrack = (p: Project) => p.tracks.find((t) => t.main);

export function mainClipAt(p: Project, at: Us): Clip | undefined {
  return mainTrack(p)?.clips.find((c) => c.start <= at && at < c.start + clipLen(c));
}

function freeTrack(p: Project, kind: Track['kind'], at: Us, len: Us): Track | undefined {
  return p.tracks.find((t) => t.kind === kind && !t.main && !t.locked && t.clips.every((c) => c.start + clipLen(c) <= at || c.start >= at + len));
}

type NewClip = { name: string; start: Us; src_in: Us; src_out: Us; source: Clip['source'] };

function onTrack(p: Project, kind: Track['kind'], clip: NewClip, newId: () => string): Op[] {
  const t = freeTrack(p, kind, clip.start, clipLen(clip as unknown as Clip));
  if (t) return [{ op: 'add_clip', track: t.id, clip }];
  const id = newId();
  return [{ op: 'add_track', kind, id }, { op: 'add_clip', track: id, clip }];
}

export function firstPictureOps(p: Project, d: Dragged): Op[] {
  if (d.from !== 'media' || d.item.kind === 'audio' || p.stage.width !== 1080 || p.stage.height !== 1920 || p.tracks.some((tr) => tr.clips.length)) return [];
  const { width, height } = d.item;
  if (!width || !height) return [];
  const ratio = width / height;
  if (!(ratio >= 0.25 && ratio <= 4)) return [];
  const common = [16 / 9, 9 / 16, 4 / 3, 3 / 4, 1].find((r) => Math.abs(ratio / r - 1) < 0.01);
  const [w, h] = sizeFor(1920, common ?? ratio);
  return w === p.stage.width && h === p.stage.height ? [] : [{ op: 'set_project', path: '/stage/width', value: w }, { op: 'set_project', path: '/stage/height', value: h }];
}

export function opsToAdd(p: Project, d: Dragged, at: Us, newId: () => string, fill?: TemplateFill): Op[] {
  const main = mainTrack(p);
  const still = (source: Clip['source'], name: string, len = STILL_LEN): NewClip => ({ name, start: at, src_in: 0, src_out: len, source });
  if (d.from === 'media') {
    const { clip, fam } = clipOf(p, d, at)!;
    if (fam === 'audio') return onTrack(p, 'audio', clip, newId);
    const put = main ? [{ op: 'insert_clip', track: main.id, at, clip }] : onTrack(p, 'video', clip, newId);
    return [...firstPictureOps(p, d), ...put];
  }
  const it = d.item;
  switch (it.kind) {
    case 'audio': return onTrack(p, 'audio', still({ type: 'audio', path: it.ref, duration: it.duration }, it.name, it.duration ?? STILL_LEN), newId);
    case 'text':
      if (it.ref.startsWith('text:')) {
        const y = Math.round((TEXT_SPOT[it.group] ?? 0) * p.stage.height);
        const clip = { ...still({ type: 'template', template: it.ref, params: { secs: TEXT_TEMPLATE_LEN / S }, duration: TEXT_TEMPLATE_LEN }, it.name, TEXT_TEMPLATE_LEN), ...(y ? { visual: { transform: { y } } } : {}) };
        return onTrack(p, 'text', clip, newId);
      }
      return onTrack(p, 'text', still({ type: 'text', text: t('common.ops.defaultText'), word_art: it.ref }, it.name), newId);
    case 'sticker': return onTrack(p, 'sticker', still({ type: 'sticker', name: it.ref }, it.name), newId);
    case 'effect': return onTrack(p, 'effect', still({ type: 'effect', name: it.ref }, it.name), newId);
    case 'template': {
      const clip = still({ type: 'template', template: it.ref, params: fill ? { fill } : {}, duration: it.duration }, it.name, it.duration ?? 10 * S);
      return main ? [{ op: 'insert_clip', track: main.id, at, clip }] : onTrack(p, 'video', clip, newId);
    }
    case 'filter': {
      const c = mainClipAt(p, at);
      if (!c) throw { code: 'invalid', message: t('common.ops.noPictureFilter') };
      return [{ op: 'set', clip: c.id, path: '/visual/filter', value: { name: it.ref, intensity: 1 } }];
    }
    case 'animation': {
      const slot = /^(in|out|loop)-/.exec(it.ref)?.[1];
      if (!slot) throw { code: 'invalid', message: t('common.ops.stickerAnim') };
      const c = mainClipAt(p, at);
      if (!c) throw { code: 'invalid', message: t('common.ops.noPictureAnim') };
      return [{ op: 'set', clip: c.id, path: `/visual/anim/${slot}`, value: { name: it.ref, duration: Math.min(it.duration ?? 500_000, clipLen(c)) } }];
    }
    case 'transition': {
      const clips = main?.clips ?? [];
      const c = mainClipAt(p, at);
      const target = c && clips.indexOf(c) === 0 ? clips[1] : c;
      if (!target) throw { code: 'invalid', message: t('common.ops.needTwo') };
      const prev = clips[clips.indexOf(target) - 1];
      const most = Math.min(clipLen(target), prev ? clipLen(prev) : Infinity);
      return [{ op: 'add_transition', clip: target.id, kind: it.ref, duration: Math.round(Math.min(it.duration ?? 500_000, most)) }];
    }
  }
}


export interface DropHit {
  track: string | null;
  band: 'above' | 'below' | 'body';
  clip?: { id: string; zone: 'replace' | 'before' | 'after' };
  cut?: string;
}
export type Dropped = { ops: Op[] } | { replace: { clip: string; source: Clip['source'] } };

type Fam = 'picture' | 'audio' | 'text' | 'sticker' | 'effect';
const TRACK_OF: Record<Fam, Track['kind']> = { picture: 'video', audio: 'audio', text: 'text', sticker: 'sticker', effect: 'effect' };
const holds = (t: Track, f: Fam, src: Clip['source']) => t.kind === TRACK_OF[f] || (t.kind === 'sticker' && src.type === 'image') || (t.kind === 'text' && src.type === 'template' && f === 'text');
const locked = () => ({ code: 'invalid', message: t('common.ops.locked') });
const free = (tr: Track, s: Us, len: Us) => tr.clips.every((c) => c.start + clipLen(c) <= s || c.start >= s + len);
const pictureClip = (c: Clip) => ['video', 'image', 'freeze', 'compound'].includes(c.source.type);
const onFrame = (p: Project, at: Us) => { const { num, den } = p.stage.fps; return Math.round((Math.round((at * num) / (den * S)) * den * S) / num); };

function clipOf(p: Project, d: Dragged, at: Us): { fam: Fam; clip: NewClip & { visual?: unknown } } | null {
  const still = (source: Clip['source'], name: string, len = STILL_LEN): NewClip => ({ name, start: at, src_in: 0, src_out: len, source });
  if (d.from === 'media') {
    const m = d.item;
    if (m.kind === 'image') return { fam: 'picture', clip: still({ type: 'image', path: m.path }, m.name) };
    const duration = m.duration && m.duration > 0 && Number.isSafeInteger(m.duration) ? m.duration : undefined;
    const clip = still({ type: m.kind, path: m.path, duration }, m.name, duration);
    return { fam: m.kind === 'audio' ? 'audio' : 'picture', clip };
  }
  const it = d.item;
  switch (it.kind) {
    case 'audio': return { fam: 'audio', clip: still({ type: 'audio', path: it.ref, duration: it.duration }, it.name, it.duration ?? STILL_LEN) };
    case 'text': {
      if (!it.ref.startsWith('text:')) return { fam: 'text', clip: still({ type: 'text', text: t('common.ops.defaultText'), word_art: it.ref }, it.name) };
      const y = Math.round((TEXT_SPOT[it.group] ?? 0) * p.stage.height);
      return { fam: 'text', clip: { ...still({ type: 'template', template: it.ref, params: { secs: TEXT_TEMPLATE_LEN / S }, duration: TEXT_TEMPLATE_LEN }, it.name, TEXT_TEMPLATE_LEN), ...(y ? { visual: { transform: { y } } } : {}) } };
    }
    case 'sticker': return { fam: 'sticker', clip: still({ type: 'sticker', name: it.ref }, it.name) };
    case 'effect': return { fam: 'effect', clip: still({ type: 'effect', name: it.ref }, it.name) };
    case 'template': return { fam: 'picture', clip: still({ type: 'template', template: it.ref, params: {}, duration: it.duration }, it.name, it.duration ?? 10 * S) };
    default: return null;
  }
}

export function dropOps(p: Project, d: Dragged, at: Us, hit: DropHit, newId: () => string): Dropped {
  at = Math.max(0, onFrame(p, at));
  const all = p.tracks.flatMap((tr) => tr.clips.map((c) => ({ c, tr })));
  const under = hit.clip && all.find((x) => x.c.id === hit.clip!.id);
  if (d.from === 'library' && (d.item.kind === 'filter' || d.item.kind === 'animation')) {
    const it = d.item;
    if (!under || !pictureClip(under.c)) throw { code: 'invalid', message: t('common.ops.dropOnPicture') };
    if (under.tr.locked) throw locked();
    if (it.kind === 'filter') return { ops: [{ op: 'set', clip: under.c.id, path: '/visual/filter', value: { name: it.ref, intensity: 1 } }] };
    const slot = /^(in|out|loop)-/.exec(it.ref)?.[1];
    if (!slot) throw { code: 'invalid', message: t('common.ops.stickerAnim') };
    return { ops: [{ op: 'set', clip: under.c.id, path: `/visual/anim/${slot}`, value: { name: it.ref, duration: Math.min(it.duration ?? 500_000, clipLen(under.c)) } }] };
  }
  if (d.from === 'library' && d.item.kind === 'transition') {
    const next = hit.cut && all.find((x) => x.c.id === hit.cut);
    if (!next || next.tr.kind !== 'video' || next.tr.id !== hit.track || next.tr.clips.indexOf(next.c) < 1) throw { code: 'invalid', message: t('common.ops.dropOnCut') };
    if (next.tr.locked) throw locked();
    const i = next.tr.clips.indexOf(next.c), prev = next.tr.clips[i - 1];
    const most = Math.min(clipLen(next.c), prev ? clipLen(prev) : Infinity);
    return { ops: [{ op: 'add_transition', clip: next.c.id, kind: d.item.ref, duration: Math.round(Math.min(d.item.duration ?? 500_000, most)) }] };
  }
  const result = placed(p, d, at, hit, newId, under);
  if ('ops' in result) result.ops.unshift(...firstPictureOps(p, d));
  return result;
}

function placed(p: Project, d: Dragged, at: Us, hit: DropHit, newId: () => string, under: { c: Clip; tr: Track } | undefined): Dropped {
  const made = clipOf(p, d, at);
  if (!made) throw { code: 'invalid', message: t('editor.tl.cantDrop') };
  const { fam, clip } = made;
  if (d.from === 'media' && d.range && d.item.kind !== 'image') {
    const [a, b] = d.range;
    if (!Number.isSafeInteger(a) || !Number.isSafeInteger(b) || a < 0 || b <= a || (d.item.duration != null && b > d.item.duration)) throw { code: 'invalid', message: t('editor.tl.cantDrop') };
    clip.src_in = a;
    clip.src_out = b;
  }
  const len = clipLen(clip as unknown as Clip);
  const add = (tr: Track, start = at): Op[] => [{ op: 'add_clip', track: tr.id, clip: { ...clip, start } }];
  const fresh = (pos?: number): Op[] => { const id = newId(); return [{ op: 'add_track', kind: TRACK_OF[fam], id, ...(pos === undefined ? {} : { at: pos }) }, { op: 'add_clip', track: id, clip }]; };
  const main = mainTrack(p);
  const magnet = !!(p.settings as { magnet?: boolean } | undefined)?.magnet;
  const own = (): Op[] => {
    if (fam === 'picture' && main && !main.locked && (magnet || free(main, at, len))) return add(main);
    const spare = p.tracks.find((tr) => !tr.main && !tr.locked && holds(tr, fam, clip.source) && tr.kind !== 'caption' && free(tr, at, len));
    return spare ? add(spare) : fresh();
  };
  const row = hit.track ? p.tracks.find((tr) => tr.id === hit.track) : undefined;
  if (hit.track && !row || under && under.tr !== row) throw { code: 'invalid', message: t('editor.tl.cantDrop') };
  const sound = (tr: Track) => tr.kind === 'audio';
  if (under && hit.clip!.zone === 'replace' && row && ((d.from === 'media' && !d.range) || (d.from === 'library' && d.item.kind === 'audio'))) {
    const src = clip.source as { type: string; path?: string; duration?: Us };
    const target = under.c.source as { type: string; path?: string };
    const pic = ['video', 'image', 'freeze'].includes(target.type) && fam === 'picture';
    const snd = target.type === 'audio' && (fam === 'audio' || src.type === 'video');
    if (pic || snd) {
      if (under.tr.locked) throw locked();
      if (src.path === target.path) throw { code: 'invalid', message: t('common.ops.sameFile') };
      return { replace: { clip: under.c.id, source: (snd ? { type: 'audio', path: src.path, duration: src.duration } : src) as Clip['source'] } };
    }
  }
  if (!row) {
    if (hit.band === 'above' && fam !== 'audio') return { ops: fresh() };
    if (hit.band === 'below' && fam === 'audio') return { ops: fresh() };
    return { ops: own() };
  }
  const idx = p.tracks.indexOf(row);
  const same = holds(row, fam, clip.source) && row.kind !== 'caption';
  if (under && hit.band === 'body' && (hit.clip!.zone === 'before' || hit.clip!.zone === 'after') && same && !(row.main && fam !== 'picture')) {
    if (row.locked) throw locked();
    return { ops: [{ op: 'insert_clip', track: row.id, at: hit.clip!.zone === 'before' ? under.c.start : under.c.start + clipLen(under.c), clip }] };
  }
  if (hit.band !== 'body') {
    if (sound(row) !== (fam === 'audio')) return { ops: own() };
    if (fam === 'audio') return { ops: fresh(hit.band === 'above' ? idx : idx + 1) };
    return { ops: fresh(hit.band === 'below' && !row.main ? idx : idx + 1) };
  }
  if (!same || (row.main && fam !== 'picture')) return { ops: own() };
  if (row.locked) throw locked();
  if (row.main && magnet) return { ops: add(row) };
  if (free(row, at, len)) return { ops: add(row) };
  return { ops: fresh(idx + 1) };
}
