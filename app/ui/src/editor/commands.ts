import { clipEnd, clipLen, findClip, frameUs, lanes, projectEnd } from './geom';
import { errText, type EditorStore, type Popup } from './store';
import { SECOND, type Clip, type Op, type Project, type Source, type Track, type Us } from './types';
import { t as tr, type Key } from '../i18n/index.ts';

export function targetsAt(p: Project, sel: readonly string[], t: Us): Clip[] {
  const inside = (c: Clip) => c.start < t && clipEnd(c) > t;
  const picked = sel.map((id) => findClip(p, id)?.clip).filter((c): c is Clip => !!c && inside(c));
  if (picked.length || sel.length) return picked;
  return lanes(p).main?.clips.filter(inside) ?? [];
}
const unlocked = (p: Project, id: string) => !findClip(p, id)?.track.locked;

export function canHold(t: Track, c: Clip): boolean {
  const s = c.source.type;
  switch (t.kind) {
    case 'video': return ['video', 'image', 'freeze', 'solid', 'template', 'compound'].includes(s);
    case 'text': return s === 'text' || s === 'template';
    case 'sticker': return s === 'sticker' || s === 'image';
    case 'effect': return s === 'effect';
    case 'audio': return s === 'audio';
    case 'caption': return s === 'cue';
  }
}

export function maskRisk(c: Clip, to: Source): 'redo' | 'manual' | 'blocked' | null {
  const m = c.face_mask;
  if (!m) return null;
  if (to.type !== 'video') return 'blocked';
  const box = c.source.type === 'freeze' && !!m.frames?.[0]?.some((r) => !r.oval);
  return m.faces === false || m.picks?.length || box ? 'manual' : 'redo';
}
export const MASK_RISK = { redo: 'editor.replace.masked', manual: 'editor.replace.maskedBox', blocked: 'editor.replace.maskedStill' } as const;

const sourceOf = (m: { path: string; kind: 'video' | 'audio' | 'image'; duration?: Us }): Source =>
  m.kind === 'image' ? { type: 'image', path: m.path } : m.kind === 'audio' ? { type: 'audio', path: m.path, duration: m.duration } : { type: 'video', path: m.path, duration: m.duration };

export const hasSound = (c: Clip) => c.source.type === 'video' || c.source.type === 'audio' || c.source.type === 'compound';
export { gapsOf } from './timeline/bits.ts';
import { gapsOf, moveInto } from './timeline/bits.ts';
import { clearVolumeOps } from './timeline/volume';
import { splitWords } from './props/captionText';

function onePerLink(p: Project, ids: readonly string[]): string[] {
  const seen = new Set<string>();
  return ids.filter((id) => {
    const l = findClip(p, id)?.clip.link;
    if (!l) return true;
    if (seen.has(l)) return false;
    seen.add(l);
    return true;
  });
}

const KIND_LABEL: Record<string, Key> = { video: 'editor.kind.video', image: 'editor.kind.image', audio: 'editor.kind.audio', freeze: 'editor.kind.freeze', text: 'editor.kind.text', cue: 'editor.kind.cue', sticker: 'editor.kind.sticker', effect: 'editor.kind.effect', template: 'editor.kind.template', solid: 'editor.kind.solid', compound: 'editor.kind.compound' };
export const kindLabel = (type: string) => (KIND_LABEL[type] ? tr(KIND_LABEL[type]) : type);
export function clipName(c: Clip): string {
  if (c.name) return c.name;
  const s = c.source as { type: string; text?: string; name?: string; template?: string; path?: string };
  const cut = (x: string) => { const t = [...x.replace(/\n/g, ' ')]; return t.length > 16 ? `${t.slice(0, 16).join('')}…` : t.join(''); };
  if (s.type === 'text' || s.type === 'cue') return cut(s.text ?? '');
  if (s.type === 'sticker' || s.type === 'effect') return s.name ?? '';
  if (s.type === 'template') return s.template ?? '';
  return s.path ? s.path.split('/').pop()! : kindLabel(s.type);
}

const clipboards = new WeakMap<EditorStore, { track: string; clips: Clip[] }>();

const looks = new WeakMap<EditorStore, Clip>();
export const LOOK_GROUPS: { id: string; label: Key; paths: string[] }[] = [
  { id: 'transform', label: 'editor.lookGroup.transform', paths: ['/visual/transform'] },
  { id: 'blend', label: 'editor.lookGroup.blend', paths: ['/visual/opacity', '/visual/blend'] },
  { id: 'look', label: 'editor.lookGroup.appearance', paths: ['/visual/stroke', '/visual/shadow', '/visual/inner_shadow', '/visual/backdrop_blur', '/visual/fade', '/visual/fill'] },
  { id: 'mask', label: 'editor.lookGroup.mask', paths: ['/visual/mask', '/visual/mask_stroke'] },
  { id: 'volume', label: 'editor.lookGroup.volume', paths: ['/audio/volume'] },
  { id: 'fade', label: 'editor.lookGroup.fade', paths: ['/audio/fade_in', '/audio/fade_out'] },
  { id: 'crop', label: 'editor.lookGroup.crop', paths: ['/visual/crop'] },
  { id: 'adjust', label: 'editor.lookGroup.adjust', paths: ['/visual/adjust'] },
  { id: 'filter', label: 'editor.lookGroup.filter', paths: ['/visual/filter', '/visual/lut'] },
  { id: 'effects', label: 'editor.lookGroup.effects', paths: ['/visual/effects'] },
  { id: 'anim', label: 'editor.lookGroup.anim', paths: ['/visual/anim'] },
  { id: 'text', label: 'editor.lookGroup.text', paths: ['/source/style', '/source/word_art'] },
];
const ptrGet = (o: unknown, path: string) => path.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);
export const lookFits = (g: (typeof LOOK_GROUPS)[number], a: string, b: Clip) => {
  if (g.id === 'volume' || g.id === 'fade') return ['audio', 'video', 'compound'].includes(a) && hasSound(b);
  return a !== 'audio' && b.source.type !== 'audio' && (g.id !== 'text' || (a === 'text' && b.source.type === 'text'));
};
const PER_CLIP = ['cutout', 'reshape'];
const effectsOf = (c: Clip, own: boolean) => ((ptrGet(c, '/visual/effects') as { name: string }[] | undefined) ?? []).filter((e) => PER_CLIP.includes(e.name) === own);
export interface Look { id?: string; type: string; has: (path: string) => boolean; get: (path: string) => unknown }
export const lookOf = (c: Clip): Look => ({ id: c.id, type: c.source.type, has: () => true, get: (path) => (path === '/visual/effects' ? effectsOf(c, false) : path === '/visual/backdrop_blur' ? ptrGet(c, path) ?? 0 : ptrGet(c, path)) });
export function lookOps(from: Look, groups: readonly string[], to: Clip[]): Op[] {
  const ops: Op[] = [];
  for (const c of to) {
    if (c.id === from.id) continue;
    for (const g of LOOK_GROUPS) {
      if (!groups.includes(g.id) || !lookFits(g, from.type, c)) continue;
      for (const path of g.paths) {
        if (!from.has(path)) continue;
        const fx = path === '/visual/effects';
        const value = fx ? [...((from.get(path) as unknown[] | undefined) ?? []), ...effectsOf(c, true)] : from.get(path) ?? null;
        const now = fx ? effectsOf(c, false).concat(effectsOf(c, true)) : ptrGet(c, path) ?? null;
        if (JSON.stringify(value) !== JSON.stringify(now)) ops.push({ op: 'set', clip: c.id, path, value });
      }
    }
  }
  return ops;
}

export function compare(store: EditorStore, on: boolean): Promise<void> | void {
  if (on === store.state.comparing) return;
  const send = store.backend.preview?.compare;
  if (!send) { if (on) store.say(tr('editor.cmd.compareApp')); return; }
  const sel = store.state.selection;
  store.set({ comparing: on });
  return send(on, on && sel.length === 1 ? sel[0] : undefined).catch((e) => {
    store.set({ comparing: false });
    store.say(typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));
  });
}

export function commands(store: EditorStore) {
  const st = () => store.state;
  const proj = () => st().project;
  const selected = (includeLocked = false): Clip[] => {
    const p = proj();
    return p ? st().selection.flatMap((id) => {
      const hit = findClip(p, id);
      return hit && (includeLocked || !hit.track.locked) ? [hit.clip] : [];
    }) : [];
  };
  const each = (mk: (c: Clip) => Op | null) => {
    const p = proj();
    if (!p) return;
    return store.apply(onePerLink(p, selected().map((c) => c.id)).map((id) => mk(findClip(p, id)!.clip)).filter((o): o is Op => !!o));
  };
  const lookChoices = () => {
    const from = looks.get(store);
    const to = selected().filter((c) => c.id !== from?.id);
    return from ? LOOK_GROUPS.filter((g) => (g.id !== 'mask' || from.visual?.mask) && to.some((c) => lookFits(g, from.source.type, c))) : [];
  };
  const applySelectNew = async (ops: Op[]) => {
    const old = new Set(proj()?.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    await store.apply(ops);
    const fresh = proj()?.tracks.flatMap((t) => t.clips.map((c) => c.id)).filter((id) => !old.has(id)) ?? [];
    if (fresh.length) store.set({ selection: fresh });
  };
  const replaceSeen = async (seen: Project, clip: string, source: Source, at: { x: number; y: number }) => {
    const busy = st().running?.label;
    const why = proj() !== seen || st().live ? tr('editor.replace.changed') : busy ? tr('editor.replace.busy', { label: busy }) : null;
    if (why) {
      store.say(why);
      if (!st().popup && proj() && findClip(proj()!, clip)) store.set({ popup: { kind: 'replace', clip, source, x: at.x, y: at.y } });
      return;
    }
    const c = findClip(seen, clip)?.clip;
    if (!c) return;
    if (maskRisk(c, source) === 'blocked') return store.say(tr('editor.replace.maskedStill'));
    await store.applyChecked([{ op: 'replace_source', clip, source }], seen);
  };

  return settled(store, {
    hasSelection: () => selected().length > 0,
    splitAt(t = st().playhead) {
      const p = proj();
      if (!p) return;
      const cs = onePerLink(p, targetsAt(p, st().selection, t).filter((c) => unlocked(p, c.id)).map((c) => c.id));
      if (!cs.length) return store.say(tr('editor.cmd.nothingToSplit'));
      return store.apply(cs.map((clip) => ({ op: 'split', clip, at: t })));
    },
    trimTo(edge: 'start' | 'end') {
      const p = proj();
      if (!p) return;
      const t = st().playhead;
      const cs = targetsAt(p, st().selection, t).filter((c) => unlocked(p, c.id));
      if (!cs.length) return store.say(tr('editor.cmd.splitMiddle'));
      return store.apply(onePerLink(p, cs.map((c) => c.id)).map((clip) => ({ op: 'trim', clip, edge, to: t, ripple: true })));
    },
    remove(ripple = false) {
      const p = proj();
      if (!p) return;
      const ids = onePerLink(p, selected().map((c) => c.id));
      const g = st().gap;
      if (!st().selection.length && g) return commands(store).closeGaps(g.track, g.from);
      if (!ids.length && st().selection.length) return store.say(tr('editor.store.locked'));
      if (!ids.length) return;
      return store.apply([{ op: 'delete', clips: ids, ripple }]);
    },
    freeze: () => each((c) => (c.source.type === 'video' && c.start <= st().playhead && clipEnd(c) > st().playhead ? { op: 'freeze', clip: c.id, at: st().playhead } : null)),
    reverse: () => each((c) => (c.source.type === 'video' || c.source.type === 'audio' ? { op: 'reverse', clip: c.id } : null)),
    mirror: () => each((c) => c.source.type === 'audio' ? null : { op: 'mirror', clip: c.id }),
    rotate: () => each((c) => c.source.type === 'audio' ? null : { op: 'rotate', clip: c.id, degrees: 90 }),
    crop() { if (selected()[0]) store.set({ focus: 'crop' }); },
    marker() {
      const p = proj(), at = st().playhead;
      const m = p?.markers?.find((m) => Math.abs(m.at - at) < frameUs(p) / 2);
      if (m) return store.set({ popup: { kind: 'marker', id: m.id, x: innerWidth / 2 - 140, y: innerHeight / 2 - 100 } });
      return store.apply([{ op: 'add_marker', at }]);
    },
    rangeOfSelection() {
      const cs = selected();
      if (!cs.length) return store.say(tr('editor.cmd.selectOne'));
      store.setRange(Math.min(...cs.map((c) => c.start)), Math.max(...cs.map(clipEnd)));
    },
    link: () => { const ids = selected().map((c) => c.id); if (ids.length > 1) return store.apply([{ op: 'link', clips: ids }]); },
    unlink: () => store.apply([{ op: 'unlink', clips: selected().map((c) => c.id) }]),
    toggleDisabled: () => each((c) => ({ op: 'set', clip: c.id, path: '/disabled', value: !c.disabled })),
    setting: (key: 'magnet' | 'linkage', on: boolean) => store.apply([{ op: 'set_project', path: `/settings/${key}`, value: on }]),
    selectAll() { const p = proj(); if (p) store.set({ selection: p.tracks.filter((t) => !t.locked).flatMap((t) => t.clips.map((c) => c.id)) }); },
    jump(dir: 1 | -1) {
      const p = proj();
      if (!p) return;
      const t = st().playhead;
      const pts = [...new Set([0, projectEnd(p), ...p.tracks.flatMap((tr) => tr.clips.flatMap((c) => [c.start, clipEnd(c)]))])].sort((a, b) => a - b);
      const to = dir > 0 ? pts.find((x) => x > t + 1) : pts.reverse().find((x) => x < t - 1);
      if (to !== undefined) store.seek(to);
    },
    nudge(dir: 1 | -1) {
      const p = proj();
      if (!p) return;
      const f = frameUs(p);
      const cs = onePerLink(p, selected().filter((c) => !(findClip(p, c.id)!.track.main && p.settings.magnet)).map((c) => c.id)).map((id) => findClip(p, id)!.clip);
      if (!cs.length) return store.say(tr(selected().length ? 'editor.cmd.magnetNudge' : 'editor.cmd.selectFirst'));
      cs.sort((a, b) => (a.start - b.start) * -dir);
      return store.apply(cs.map((c) => ({ op: 'move', clip: c.id, start: Math.max(0, c.start + dir * f) })));
    },
    toTrack(dir: 1 | -1) {
      const p = proj();
      const c = selected()[0];
      if (!p || !c) return;
      const from = findClip(p, c.id)!.track;
      const { above, main, below } = lanes(p);
      const rows = [...above, ...(main ? [main] : []), ...below];
      const i = rows.indexOf(from);
      for (let j = i + dir; j >= 0 && j < rows.length; j += dir) {
        const next = rows[j]!;
        if (!canHold(next, c)) continue;
        if (next.locked) return store.say(tr('common.ops.locked'));
        return store.apply(moveInto(c, from, next, c.start, false));
      }
      if ((dir < 0) === (from.kind !== 'audio')) {
        const id = `t${Date.now().toString(36)}`;
        return store.apply([{ op: 'add_track', kind: from.kind, id }, { op: 'move', clip: c.id, start: c.start, track: id }]);
      }
      store.say(tr('editor.cmd.noTrack'));
    },
    copy(includeLocked = true) {
      const p = proj();
      const cs = selected(includeLocked);
      if (!p || !cs.length) return;
      clipboards.set(store, { track: findClip(p, cs[0]!.id)!.track.id, clips: structuredClone(cs) });
      store.say(tr('editor.cmd.copied', { n: cs.length }));
    },
    paste() {
      const p = proj();
      const cb = clipboards.get(store);
      if (!p || !cb) return store.say(tr('editor.cmd.nothingCopied'));
      const track = p.tracks.some((t) => t.id === cb.track) ? cb.track : (lanes(p).main?.id ?? p.tracks[0]!.id);
      return applySelectNew([{ op: 'paste', track, at: st().playhead, clips: cb.clips }]);
    },
    duplicate() {
      const p = proj();
      const ids = p ? onePerLink(p, selected().map((c) => c.id)) : [];
      if (ids.length) return applySelectNew([{ op: 'duplicate', clips: ids }]);
    },
    detachAudio() {
      const vs = selected().filter((c) => c.source.type === 'video');
      if (!vs.length) return store.say(tr('editor.cmd.pickVideo'));
      return store.apply(vs.map((c) => ({ op: 'detach_audio', clip: c.id })));
    },
    async replace(id = st().selection[0], at = { x: 0, y: 0 }) {
      const c = selected().find((clip) => clip.id === id), seen = proj();
      if (!c || !seen) return;
      const fail = (e: unknown) => { store.say(errText(e)); return null; };
      if (c.face_mask) {
        const path = await store.backend.pickVideo?.().catch(fail);
        if (path) store.set({ popup: { kind: 'replace', clip: c.id, source: { type: 'video', path }, fresh: true, ...at } });
        return;
      }
      const m = await store.backend.pickMedia?.().catch(fail);
      if (m) return replaceSeen(seen, c.id, sourceOf(m), at);
    },
    async confirmReplace(at: Extract<Popup, { kind: 'replace' }>) {
      store.set({ popup: null });
      const seen = proj();
      let source = at.source;
      if (at.fresh && 'path' in source) {
        const m = await store.backend.importMedia?.(source.path).catch((e: unknown) => { store.say(errText(e)); return null; });
        if (!m) return;
        source = sourceOf(m);
      }
      if (seen) return replaceSeen(seen, at.clip, source, at);
    },
    canCompound() {
      const p = proj(), cs = selected();
      if (!p || !cs.length) return false;
      const low = Math.min(...cs.map((c) => p.tracks.indexOf(findClip(p, c.id)!.track)));
      return p.tracks[low]!.kind === 'video';
    },
    compound() { const ids = selected().map((c) => c.id); if (ids.length) return applySelectNew([{ op: 'make_compound', clips: ids }]); },
    breakCompound: () => each((c) => (c.source.type === 'compound' ? { op: 'break_compound', clip: c.id } : null)),
    copyLook() {
      const c = selected(true)[0];
      if (!c) return store.say(tr('editor.cmd.selectOne'));
      looks.set(store, structuredClone(c));
      store.say(tr('editor.cmd.lookCopied'));
    },
    hasLook: () => looks.has(store),
    lookChoices,
    openLook(x = innerWidth / 2 - 140, y = innerHeight / 2 - 140) {
      if (!looks.has(store)) return store.say(tr('editor.cmd.noLook'));
      if (!lookChoices().length) return store.say(tr('editor.cmd.pickTargets'));
      store.set({ popup: { kind: 'look', x, y } });
    },
    pasteLook(groups: string[]) {
      const from = looks.get(store);
      if (!from) return store.say(tr('editor.cmd.noLook'));
      const ops = lookOps(lookOf(from), groups, selected());
      if (!ops.length) return store.say(tr('editor.cmd.sameLook'));
      return store.apply(ops);
    },
    refer() {
      const p = proj();
      const cs = p ? st().selection.map((id) => findClip(p, id)?.clip).filter((c): c is Clip => !!c) : [];
      if (!cs.length) return store.say(tr('editor.cmd.referFirst'));
      store.onAction({ kind: 'refer', clips: cs.map((c) => ({ id: c.id, name: clipName(c), kind: kindLabel(c.source.type), start: c.start, end: clipEnd(c) })) });
    },
    selectSide(right: boolean) {
      const p = proj();
      if (!p) return;
      const t = st().playhead;
      store.set({ selection: p.tracks.filter((tr) => !tr.locked).flatMap((tr) => tr.clips.filter((c) => (right ? clipEnd(c) > t : c.start < t)).map((c) => c.id)) });
    },
    toMarker(dir: 1 | -1) {
      const p = proj();
      const t = st().playhead;
      const ats = [...new Set((p?.markers ?? []).map((m) => m.at))].sort((a, b) => a - b);
      const to = dir > 0 ? ats.find((x) => x > t + 1) : ats.reverse().find((x) => x < t - 1);
      if (to === undefined) return store.say(tr(dir > 0 ? 'editor.cmd.noNext' : 'editor.cmd.noPrev'));
      store.seek(to);
    },
    renameMarker(id: string, label: string) {
      const m = proj()?.markers?.find((x) => x.id === id);
      if (!m || (m.label ?? '') === label) return;
      return store.apply([{ op: 'rename_marker', marker: id, label }]);
    },
    removeMarker: (id: string) => store.apply([{ op: 'remove_marker', marker: id }]),
    feature(name: string, input: Record<string, unknown>, label: string) {
      const key = `tl:${name}`;
      store.dropNote(key);
      return store.runFeature(name, input, label, key, ({ lines }) => {
        const warn = lines.find((l) => /^(不够长的|没加的|✗)/.test(l));
        return { key, lines: lines.filter((l) => l !== warn), tone: warn ? 'warn' : 'ok', ...(warn ? { warn } : {}) };
      });
    },
    compare: (on: boolean) => compare(store, on),
    toEdge(end: boolean) { const p = proj(); if (p) store.seek(end ? projectEnd(p) : 0); },

    toggleMute() {
      const cs = selected().filter(hasSound);
      if (!cs.length) return store.say(tr('editor.cmd.pickSound'));
      const on = cs.some((c) => !c.audio?.muted);
      return store.apply(cs.map((c) => ({ op: 'set', clip: c.id, path: '/audio/muted', value: on })));
    },
    cutClips() {
      if (!selected().length) return;
      const c = commands(store);
      c.copy(false);
      return c.remove();
    },
    splitAll(t = st().playhead) {
      const p = proj();
      if (!p) return;
      const cs = onePerLink(p, p.tracks.filter((tr) => !tr.locked).flatMap((tr) => tr.clips.filter((c) => c.start < t && clipEnd(c) > t).map((c) => c.id)));
      if (!cs.length) return store.say(tr('editor.cmd.nothingToSplit'));
      return store.apply(cs.map((clip) => ({ op: 'split', clip, at: t })));
    },
    closeGaps(track: string, at?: Us) {
      const p = proj();
      const tk = p?.tracks.find((x) => x.id === track);
      if (!p || !tk) return;
      if (tk.locked) return store.say(tr('common.ops.locked'));
      const gaps = gapsOf(tk).filter(([a, b]) => at === undefined || (at >= a && at < b));
      if (!gaps.length) return store.say(tr('editor.cmd.noGap'));
      const ops: Op[] = [];
      const seen = new Set<string>();
      for (const c of tk.clips) {
        const by = gaps.filter(([, b]) => b <= c.start).reduce((n, [a, b]) => n + b - a, 0);
        if (!by || (c.link && seen.has(c.link))) continue;
        if (c.link) seen.add(c.link);
        ops.push({ op: 'move', clip: c.id, start: c.start - by });
      }
      return store.apply(ops);
    },
    addCaption(at = st().playhead) {
      const p = proj();
      if (!p) return;
      const cap = p.tracks.find((x) => x.kind === 'caption' && !x.locked);
      if (cap?.clips.some((c) => c.start <= at && clipEnd(c) > at)) return store.say(tr('editor.cmd.cueHere'));
      const next = cap?.clips.filter((c) => c.start > at).sort((a, b) => a.start - b.start)[0];
      const end = Math.min(at + 2 * SECOND, next?.start ?? Infinity);
      if (end - at < frameUs(p)) return store.say(tr('editor.cmd.cueHere'));
      const track = cap?.id ?? `t${Date.now().toString(36)}`;
      return applySelectNew([...(cap ? [] : [{ op: 'add_track', kind: 'caption', id: track } as Op]), { op: 'add_cue', track, cue: { start: at, end, text: tr('editor.cmd.newCue') } }]);
    },
    splitCue(id: string, t = st().playhead) {
      const p = proj(), hit = p && findClip(p, id);
      if (!p || !hit || hit.clip.source.type !== 'cue' || !(hit.clip.start < t && clipEnd(hit.clip) > t)) return store.say(tr('editor.cmd.splitCueHere'));
      const c = hit.clip, src = hit.clip.source, chars = [...src.text];
      const mid = c.src_in + t - c.start;
      const timed = src.words?.filter((w) => (w.start + w.end) / 2 < mid).map((w) => w.text).join('');
      const n = timed && src.text.startsWith(timed) ? [...timed].length : Math.round(chars.length * (t - c.start) / clipLen(c));
      const caret = chars.slice(0, Math.max(1, Math.min(chars.length - 1, n))).join('').length;
      const ops = splitWords(c, hit.track.id, src.text, caret, frameUs(p), crypto.randomUUID(), t);
      if (!ops.length) return store.say(tr('editor.cmd.splitCueHere'));
      return store.apply(ops);
    },
    clearVolumeKeys() {
      const ops = selected().flatMap((c) => clearVolumeOps(c, clipLen(c), st().playhead));
      if (!ops.length) return store.say(tr('editor.cmd.noVolumeKeys'));
      return store.apply(ops);
    },
    markClip(id: string) {
      const p = proj();
      const c = p ? findClip(p, id)?.clip : undefined;
      if (!c) return;
      const t = st().playhead;
      return store.apply([{ op: 'add_marker', at: t >= c.start && t < clipEnd(c) ? t : c.start }]);
    },
    pasteAt(at: Us, track?: string) {
      const p = proj();
      const cb = clipboards.get(store);
      if (!p || !cb) return store.say(tr('editor.cmd.nothingCopied'));
      const to = track && p.tracks.some((x) => x.id === track) ? track : p.tracks.some((x) => x.id === cb.track) ? cb.track : (lanes(p).main?.id ?? p.tracks[0]!.id);
      return applySelectNew([{ op: 'paste', track: to, at, clips: cb.clips }]);
    },
    canPaste: () => clipboards.has(store),
    fillGaps() {
      const p = proj();
      if (!p) return;
      const ops: Op[] = [];
      for (const c of selected()) {
        const tk = findClip(p, c.id)!.track;
        const next = tk.clips.filter((x) => x.start >= clipEnd(c) && x.id !== c.id).sort((a, b) => a.start - b.start)[0];
        if (!next || next.start - clipEnd(c) < frameUs(p)) continue;
        const dur = 'duration' in c.source ? c.source.duration : undefined, speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
        const room = c.source.type === 'video' || c.source.type === 'audio' ? (c.reverse ? 0 : dur ? (dur - c.src_out) / speed : 0) : Infinity;
        const to = Math.min(next.start, clipEnd(c) + Math.floor(room));
        if (to > clipEnd(c)) ops.push({ op: 'trim', clip: c.id, edge: 'end', to });
      }
      if (!ops.length) return store.say(tr('editor.cmd.noGap'));
      return store.apply(ops);
    },
    canFill() {
      const p = proj();
      return !!p && selected().some((c) => findClip(p, c.id)!.track.clips.some((x) => x.id !== c.id && x.start >= clipEnd(c) + frameUs(p)));
    },
    pasteClips: (before: Op[], track: string, at: Us, clips: Clip[]) => applySelectNew([...before, { op: 'paste', track, at: Math.max(0, at), clips: structuredClone(clips) }]),
  });
}
export type Commands = ReturnType<typeof commands>;

const ASKS = /^(can|has)[A-Z]|^lookChoices$/;
function settled<T extends object>(store: EditorStore, all: T): T {
  const out = all as Record<string, unknown>;
  for (const [name, f] of Object.entries(out)) {
    if (typeof f !== 'function' || ASKS.test(name)) continue;
    out[name] = (...a: unknown[]) => {
      store.settle();
      return (f as (...a: unknown[]) => unknown)(...a);
    };
  }
  return all;
}
