import type { Clip, EditStep, EditorBackend, FeatureInfo, Levels, FeatureProgress, Op, Project, ProjectChanged, Timeline, Track, Us } from '../types';
import { checkFeature, checkOp } from './contract';
import { canHold } from '../commands';
import { FEATURES } from './contract.gen.ts';
import type { CoreTextStyle } from '../props/coreStyle';

const S = 1_000_000;
const sp = (c: Clip) => (c.speed && 'constant' in c.speed ? c.speed.constant : 1);
const len = (c: Clip) => c.len ?? Math.round((c.src_out - c.src_in) / sp(c));
const end = (c: Clip) => c.start + len(c);
const fail = (code: string, message: string) => { throw { code, message }; };

function find(p: Project, id: string): { c: Clip; t: Track; i: number } {
  for (const t of p.tracks) { const i = t.clips.findIndex((c) => c.id === id); if (i >= 0) return { c: t.clips[i]!, t, i }; }
  return fail('not_found', `找不到片段 ${id}`);
}
function setPtr(o: Record<string, unknown>, path: string, v: unknown) {
  const ks = path.split('/').slice(1);
  let x = o;
  for (const k of ks.slice(0, -1)) { if (x[k] == null || typeof x[k] !== 'object') x[k] = {}; x = x[k] as Record<string, unknown>; }
  x[ks.at(-1)!] = v;
}
const name = (c: Clip) => c.name || (c.source.type === 'text' || c.source.type === 'cue' ? c.source.text : c.id);
const sort = (t: Track) => t.clips.sort((a, b) => a.start - b.start);
function checkOverlap(t: Track) {
  sort(t);
  for (let i = 1; i < t.clips.length; i++) if (t.clips[i]!.start < end(t.clips[i - 1]!) - 1) fail('overlap', `放不下：和「${name(t.clips[i - 1]!)}」重叠了`);
}
const pack = (t: Track) => { let x = 0; for (const c of sort(t)) { c.start = x; x += len(c); } };
const shiftAfter = (t: Track, at: Us, by: Us, skip?: Clip) => { for (const c of t.clips) if (c !== skip && c.start >= at - 1) c.start += by; };

export function applyOps(p0: Project, ops: Op[]): { project: Project; created: string[] } {
  const p: Project = structuredClone(p0);
  const created: string[] = [];
  const nid = (pre: string) => { let n = (p as unknown as { next_id: number }).next_id ?? 1000; let id; do id = `${pre}${n++}`; while (JSON.stringify(p).includes(`"${id}"`)); (p as unknown as { next_id: number }).next_id = n; created.push(id); return id; };
  const magnetMain = (t: Track) => !!t.main && !!p.settings.magnet;
  for (let op of ops) {
    const bad = checkOp(p, op);
    if (bad) fail('invalid', bad);
    if ('clip' in op && typeof op.clip === 'string' && op.op !== 'set') { const { t } = find(p, op.clip); if (t.locked) fail('locked', '轨道锁着，先解锁'); }
    const x = op as unknown as { op: string; clip: string };
    if (x.op === 'remove_transition') { delete find(p, x.clip).c.transition; continue; }
    const tl = timelineOp(p, op, nid, created);
    if (tl === true) continue;
    if (tl) op = tl;
    switch (op.op) {
      case 'split': {
        const { c, t, i } = find(p, op.clip);
        if (op.at <= c.start || op.at >= end(c)) fail('invalid', '要在片段中间才能分割');
        splitClip(c, t, i, op.at);
        break;
      }
      case 'delete': {
        for (const id of op.clips) {
          const { c, t, i } = find(p, id);
          t.clips.splice(i, 1);
          if (op.ripple || magnetMain(t)) shiftAfter(t, end(c), -len(c));
        }
        break;
      }
      case 'trim': {
        const { c, t } = find(p, op.clip);
        const still = !('duration' in c.source);
        const dur = 'duration' in c.source && c.source.duration ? c.source.duration : Infinity;
        const oldEnd = end(c);
        const ripple = op.ripple || magnetMain(t);
        if (op.edge === 'start') {
          const d = op.to - c.start;
          const nin = c.src_in + Math.round(d * sp(c));
          if (nin >= c.src_out || (!still && nin < 0)) fail('invalid', '裁过头了');
          if (still) { c.src_out -= Math.round(d * sp(c)); } else c.src_in = nin;
          delete c.len;
          if (ripple) shiftAfter(t, oldEnd, -d, c); else c.start = op.to;
        } else {
          const nout = c.src_in + Math.round((op.to - c.start) * sp(c));
          if (nout <= c.src_in || nout > dur) fail('invalid', '素材没那么长');
          c.src_out = nout;
          delete c.len;
          if (ripple) shiftAfter(t, oldEnd, end(c) - oldEnd, c);
        }
        checkOverlap(t);
        break;
      }
      case 'move': {
        const { c, t, i } = find(p, op.clip);
        const to = op.track ? p.tracks.find((x) => x.id === op.track) ?? fail('not_found', '找不到轨道') : t;
        if (to.locked) fail('locked', '目标轨道锁着');
        t.clips.splice(i, 1);
        if (magnetMain(t) && to !== t) shiftAfter(t, end(c), -len(c));
        if (magnetMain(to)) {
          const rest = sort(to).filter((x) => x !== c);
          const k = rest.findIndex((x) => x.start + len(x) / 2 > op.start);
          rest.splice(k < 0 ? rest.length : k, 0, c);
          to.clips = rest;
          let x = 0; for (const y of rest) { y.start = x; x += len(y); }
        } else { c.start = Math.max(0, op.start); to.clips.push(c); checkOverlap(to); }
        break;
      }
      case 'set': { const { c } = find(p, op.clip); setPtr(c as unknown as Record<string, unknown>, op.path, op.value); break; }
      case 'set_track': { const t = p.tracks.find((x) => x.id === op.track)!; if (t.locked && op.path !== '/locked') fail('locked', '轨道锁着'); setPtr(t as unknown as Record<string, unknown>, op.path, op.value); break; }
      case 'set_project': {
        if (op.path.startsWith('/meta/')) {
          const key = op.path.slice('/meta/'.length).replaceAll('~1', '/').replaceAll('~0', '~');
          p.meta = { ...p.meta, [key]: op.value as string };
        } else setPtr(p as unknown as Record<string, unknown>, op.path, op.value);
        if (op.path === '/settings/magnet' && op.value) p.tracks.filter((t) => t.main).forEach(pack);
        break;
      }
      case 'set_speed': {
        const { c, t } = find(p, op.clip);
        const oldEnd = end(c);
        c.speed = op.speed;
        if ('curve' in op.speed) {
          const pts = op.speed.curve; let sum = 0;
          for (let k = 0; k < 240; k++) { const u = (k + 0.5) / 240; let v = pts.at(-1)![1]; for (let j = 0; j + 1 < pts.length; j++) if (u <= pts[j + 1]![0]) { const x = (u - pts[j]![0]) / (pts[j + 1]![0] - pts[j]![0]); v = pts[j]![1] * Math.pow(pts[j + 1]![1] / pts[j]![1], x * x * (3 - 2 * x)); break; } sum += 1 / v; }
          c.len = Math.round(((c.src_out - c.src_in) * sum) / 240);
        } else delete c.len;
        if (op.ripple || magnetMain(t)) shiftAfter(t, oldEnd, end(c) - oldEnd, c);
        checkOverlap(t);
        break;
      }
      case 'slip': {
        const { c } = find(p, op.clip);
        const group = c.link ? p.tracks.flatMap((t) => t.clips).filter((x) => x.link === c.link) : [c];
        for (const x of group) {
          const s = x.source;
          if (s.type !== 'video' && s.type !== 'audio') { if (x === c) fail('invalid', `片段 ${x.id} 不是视频或音频，没有别的段可选`); continue; }
          if (x.src_in + op.by < 0 || (s.duration && x.src_out + op.by > s.duration)) fail('invalid', `片段 ${x.id} 挪 ${op.by} 就出了素材`);
          x.src_in += op.by; x.src_out += op.by;
        }
        break;
      }
      case 'set_keyframe': case 'remove_keyframe': {
        const { c } = find(p, op.clip);
        const at = c.src_in + Math.round((op.at - c.start) * sp(c));
        const list = (c.keyframes ??= {})[op.prop] ??= [];
        const k = list.findIndex((x) => Math.abs(x.at - at) < S / 60);
        if (op.op === 'remove_keyframe') { if (k >= 0) list.splice(k, 1); }
        else if (k >= 0) list[k]!.value = op.value; else { list.push({ at, value: op.value }); list.sort((a, b) => a.at - b.at); }
        break;
      }
      case 'freeze': {
        const { c, t } = find(p, op.clip);
        const dur = op.duration ?? 3 * S;
        if (c.source.type !== 'video') fail('invalid', '只有视频能定格');
        const srcAt = c.src_in + Math.round((op.at - c.start) * sp(c));
        const path = (c.source as { path: string }).path;
        const rightStart = op.at;
        if (op.at > c.start && op.at < end(c)) splitClip(c, t, t.clips.indexOf(c), op.at);
        shiftAfter(t, rightStart, dur);
        t.clips.push({ id: nid('c'), name: '定格', source: { type: 'freeze', path, at: srcAt }, start: op.at, src_in: 0, src_out: dur, visual: structuredClone(c.visual) });
        sort(t);
        break;
      }
      case 'reverse': { const { c } = find(p, op.clip); c.reverse = !c.reverse; break; }
      case 'mirror': { const { c } = find(p, op.clip); const k = op.vertical ? 'flip_v' : 'flip_h'; c.visual!.transform[k] = !c.visual!.transform[k]; break; }
      case 'rotate': { const { c } = find(p, op.clip); const r = (((c.visual!.transform.rotation + op.degrees) % 360) + 360) % 360; c.visual!.transform.rotation = r > 180 ? r - 360 : r; break; }
      case 'crop': { const { c } = find(p, op.clip); c.visual!.crop = op.crop; break; }
      case 'add_marker': (p.markers ??= []).push({ id: op.id || nid('m'), at: op.at, label: op.label ?? '' }); break;
      case 'remove_marker': p.markers = (p.markers ?? []).filter((m) => m.id !== op.marker); break;
      case 'rename_marker': { const m = (p.markers ?? []).find((x) => x.id === op.marker) ?? fail('not_found', `找不到标记 ${op.marker}`); m.label = op.label; break; }
      case 'set_marker': {
        const m = p.markers?.find((x) => x.id === op.marker) ?? fail('not_found', `找不到标记 ${op.marker}`);
        if (op.at != null) m.at = Math.max(0, op.at);
        if (op.color != null) m.color = op.color;
        break;
      }
      case 'add_cue': {
        const t = p.tracks.find((tr) => tr.id === op.track) ?? fail('not_found', '找不到轨道');
        if (t.locked) fail('locked', '轨道锁着，先解锁');
        if (t.kind !== 'caption') fail('invalid', '字幕要放在字幕轨');
        const { start, end: stop, text, second, words } = op.cue;
        if (start < 0 || stop <= start) fail('invalid', '字幕开始和结束时间不对');
        const id = op.id || nid('c');
        if (op.id) {
          if (p.tracks.some((tr) => tr.clips.some((c) => c.id === op.id))) fail('invalid', '片段 id 已有');
          created.push(id);
        }
        const relative = words?.map((w) => ({ ...w, start: w.start - start, end: w.end - start }));
        t.clips.push({ id, start, src_in: 0, src_out: stop - start, source: { type: 'cue', text, second, words: relative }, visual: structuredClone(DEFAULT_V) });
        checkOverlap(t);
        break;
      }
      case 'edit_cue': {
        const { c } = find(p, op.clip);
        if (c.source.type !== 'cue') return fail('invalid', '这段不是字幕');
        if (op.text !== undefined) c.source.text = op.text;
        if (op.words !== undefined) c.source.words = op.words;
        if (op.second !== undefined) c.source.second = op.second || undefined;
        break;
      }
      case 'link': { const g = nid('g'); for (const id of op.clips) find(p, id).c.link = g; break; }
      case 'unlink': for (const id of op.clips) delete find(p, id).c.link; break;
      case 'add_track': { const t: Track = { id: op.id ?? nid('t'), kind: op.kind, name: op.name ?? '', clips: [] }; if (op.id) created.push(op.id); p.tracks.splice(op.at ?? p.tracks.length, 0, t); break; }
      case 'add_clip': case 'insert_clip': case 'overwrite_clip': {
        const t = p.tracks.find((x) => x.id === op.track) ?? fail('not_found', '找不到轨道');
        if (t.locked) fail('locked', '轨道锁着，先解锁');
        if (op.clip.id) created.push(op.clip.id);
        const c = { ...structuredClone(op.clip), id: op.clip.id || nid('c'), visual: op.clip.visual ?? structuredClone(DEFAULT_V), audio: op.clip.audio ?? { volume: 1, fade_in: 0, fade_out: 0, denoise: false } } as Clip;
        if (op.op === 'insert_clip') {
          c.start = op.at;
          const hit = t.clips.find((x) => x.start < op.at && end(x) > op.at);
          if (hit) splitClip(hit, t, t.clips.indexOf(hit), op.at);
          shiftAfter(t, op.at, len(c));
        }
        if (op.op === 'overwrite_clip') {
          c.start = magnetMain(t) ? Math.min(op.at, Math.max(0, ...t.clips.map(end))) : op.at;
          const finish = end(c);
          const bound = (old: Clip, start: Us, stop: Us): Clip => {
            const cutLeft = Math.round((start - old.start) * sp(old)), cutRight = Math.round((end(old) - stop) * sp(old));
            return { ...old, start, len: undefined, src_in: old.src_in + (old.reverse ? cutRight : cutLeft), src_out: old.src_out - (old.reverse ? cutLeft : cutRight) };
          };
          t.clips = t.clips.flatMap((old) => {
            const stop = end(old);
            if (old.start >= finish || stop <= c.start) return [old];
            if (old.start < c.start && stop > finish) return [bound(old, old.start, c.start), { ...bound(old, finish, stop), id: nid('c'), link: undefined }];
            if (old.start < c.start) return [bound(old, old.start, c.start)];
            if (stop > finish) return [bound(old, finish, stop)];
            return [];
          });
        }
        t.clips.push(c);
        if (op.op !== 'overwrite_clip' && magnetMain(t)) pack(t); else checkOverlap(t);
        break;
      }
      case 'replace_source': {
        const { c, t } = find(p, op.clip);
        const s = op.source, still = (x: Clip['source']) => !['video', 'audio', 'compound', 'template'].includes(x.type);
        if (!canHold(t, { ...c, source: s })) fail('invalid', `${t.kind} 轨上不能放 ${s.type}`);
        if (c.face_mask && s.type !== 'video' && s.type !== 'freeze') fail('invalid', `片段 ${c.id} 打过码，换成 ${s.type} 就挡不住了`);
        const n = len(c), used = c.src_out - c.src_in, d = 'duration' in s ? s.duration : undefined;
        if (still(s)) { c.src_in = 0; c.src_out = n; delete c.speed; delete c.len; } else {
          if (still(c.source) || c.src_in < 0) { c.src_in = 0; c.src_out = used; }
          if (d != null && used > d) fail('invalid', '新素材不够长');
          if (d != null && c.src_out > d) { c.src_in = 0; c.src_out = used; }
        }
        c.source = structuredClone(s);
        if (c.face_mask?.faces === false) delete c.face_mask;
        else if (c.face_mask) Object.assign(c.face_mask, { frames: [], picks: [], ok: false, leaks: [] });
        for (const k of ['steady', 'matte', 'face_points']) delete (c as unknown as Record<string, unknown>)[k];
        break;
      }
      case 'add_transition': { const { c } = find(p, op.clip); c.transition = { kind: op.kind, duration: op.duration }; break; }
      case 'move_track': {
        const index = p.tracks.findIndex((track) => track.id === op.track);
        if (index < 0) fail('not_found', '找不到轨道');
        const [track] = p.tracks.splice(index, 1);
        p.tracks.splice(op.to, 0, track!);
        break;
      }
      case 'remove_track': p.tracks = p.tracks.filter((t) => t.id !== op.track || t.main); break;
      default: fail('invalid', `假后端还不会 ${(op as Op).op}`);
    }
  }
  p.tracks = p.tracks.filter((t) => t.main || t.clips.length || created.includes(t.id) || !ops.some((o) => o.op === 'move'));
  return { project: p, created };
  function splitClip(c: Clip, t: Track, i: number, at: Us) {
    const r: Clip = structuredClone(c);
    r.id = nid('c');
    const cut = c.src_in + Math.round((at - c.start) * sp(c));
    delete c.len; delete r.len;
    c.src_out = cut; r.src_in = cut; r.start = at;
    t.clips.splice(i + 1, 0, r);
  }
}

type Body = { stage: Project['stage']; settings: Project['settings']; tracks: Track[]; markers: Project['markers']; cover: Project['cover'] };
const numbered = (n: number) => `时间线${String(n).padStart(2, '0')}`;
function takeBody(p: Project): Body { const b = { stage: p.stage, settings: p.settings, tracks: p.tracks, markers: p.markers ?? [], cover: p.cover ?? null }; p.tracks = []; p.markers = []; p.cover = null; return b; }
function putBody(p: Project, b: Body) { Object.assign(p, { stage: b.stage, settings: b.settings, tracks: b.tracks, markers: b.markers, cover: b.cover }); }
function refresh(tracks: Track[], id: string, now: Track[]) {
  for (const c of tracks.flatMap((t) => t.clips)) {
    if (c.timeline === id) c.source = { type: 'compound', tracks: structuredClone(now) };
    else if (c.source.type === 'compound') refresh(c.source.tracks, id, now);
  }
}
function switchTo(p: Project, j: number) {
  const list = p.timelines!, a = list.findIndex((t) => !t.body);
  if (a < 0 || a === j) return;
  const id = list[a]!.id;
  for (const ts of [p.tracks, ...list.filter((t) => t.body).map((t) => t.body!.tracks)]) refresh(ts, id, p.tracks);
  const mine = takeBody(p);
  putBody(p, list[j]!.body as unknown as Body);
  list[j]!.body = null;
  list[a]!.body = mine as unknown as Timeline['body'];
}
function untag(tracks: Track[], id: string) { for (const c of tracks.flatMap((t) => t.clips)) { if (c.timeline === id) c.timeline = null; if (c.source.type === 'compound') untag(c.source.tracks, id); } }
function timelineOp(p: Project, op: Op, nid: (pre: string) => string, created: string[]): true | Op | null {
  const o = op as unknown as { op: string; timeline?: string; name?: string; id?: string; to?: number; at?: number; track?: string };
  if (o.op !== 'open_compound' && !/_timeline$/.test(o.op)) return null;
  const n0 = created.length;
  const made = (id: string) => { created.length = n0; created.push(id); return id; };
  const ensure = () => { if (!p.timelines?.length) { p.timelines = [{ id: nid('tl'), name: numbered(1), body: null }]; created.length = n0; } return p.timelines!; };
  const idx = (id?: string) => { const j = (p.timelines ?? []).findIndex((t) => t.id === id); return j >= 0 ? j : fail('not_found', `找不到时间线 ${id}`); };
  const newId = () => made(o.id || nid('tl'));
  const names = () => (p.timelines ?? []).map((t) => t.name);
  if ((p.timelines?.length ?? 1) >= 20 && (o.op === 'open_compound' || o.op === 'add_timeline' || o.op === 'duplicate_timeline')) fail('invalid', '一个草稿最多 20 条时间线');
  switch (o.op) {
    case 'open_compound': {
      const { c, t } = find(p, (op as { clip: string }).clip);
      if (t.locked) return fail('locked', '轨道锁着，先解锁');
      if (c.timeline || c.source.type !== 'compound') return fail('invalid', '只能打开普通复合片段');
      const list = ensure();
      const id = newId();
      if (list.some((x) => x.id === id)) return fail('invalid', '时间线 id 重复');
      const body: Body = { stage: structuredClone(p.stage), settings: structuredClone(p.settings), tracks: structuredClone(c.source.tracks), markers: [], cover: null };
      const main = body.tracks.find((track) => track.kind === 'video');
      if (main && !body.tracks.some((track) => track.main)) main.main = true;
      c.source.tracks = structuredClone(body.tracks);
      c.timeline = id;
      list.push({ id, name: (c.name?.trim() || '复合片段').slice(0, 40), body });
      switchTo(p, list.length - 1);
      return true;
    }
    case 'add_timeline': {
      const list = ensure();
      const name = o.name?.trim() || Array.from({ length: 99 }, (_, i) => numbered(list.length + 1 + i)).find((n) => !names().includes(n))!;
      const body: Body = { stage: structuredClone(p.stage), settings: structuredClone(p.settings), tracks: [{ id: nid('t'), kind: 'video', main: true, name: '', clips: [] }], markers: [], cover: null };
      list.push({ id: newId(), name, body: body as unknown as Timeline['body'] });
      switchTo(p, list.length - 1);
      return true;
    }
    case 'duplicate_timeline': {
      const list = ensure();
      const j = o.timeline ? idx(o.timeline) : list.findIndex((t) => !t.body);
      const src = list[j]!.body ? structuredClone(list[j]!.body as unknown as Body) : structuredClone({ stage: p.stage, settings: p.settings, tracks: p.tracks, markers: p.markers ?? [], cover: p.cover ?? null });
      const links = new Map<string, string>();
      const walk = (ts: Track[]) => { for (const t of ts) { t.id = nid('t'); for (const c of t.clips) { c.id = nid('c'); if (c.link) c.link = links.get(c.link) ?? (links.set(c.link, nid('g')), links.get(c.link)!); if (!c.timeline && c.source.type === 'compound') walk(c.source.tracks); } } };
      walk(src.tracks);
      for (const m of src.markers ?? []) m.id = nid('m');
      const copy = `${list[j]!.name} 副本`;
      const name = o.name?.trim() || (names().includes(copy) ? Array.from({ length: 98 }, (_, i) => `${copy} ${String(i + 2).padStart(2, '0')}`).find((n) => !names().includes(n))! : copy);
      list.push({ id: newId(), name: name.slice(0, 40), body: src as unknown as Timeline['body'] });
      switchTo(p, list.length - 1);
      return true;
    }
    case 'rename_timeline': {
      const name = (o.name ?? '').trim();
      if (!name) fail('invalid', '时间线要有个名字');
      const j = o.timeline ? idx(o.timeline) : (ensure(), p.timelines!.findIndex((t) => !t.body));
      p.timelines![j]!.name = name.slice(0, 40);
      return true;
    }
    case 'remove_timeline': {
      const j = idx(o.timeline), list = p.timelines!;
      if (list.length < 2) fail('invalid', '只剩这一条时间线，不能删');
      if (!list[j]!.body) switchTo(p, j + 1 < list.length ? j + 1 : j - 1);
      const [gone] = list.splice(j, 1);
      for (const ts of [p.tracks, ...list.filter((t) => t.body).map((t) => t.body!.tracks)]) untag(ts, gone!.id);
      return true;
    }
    case 'switch_timeline': switchTo(p, idx(o.timeline)); return true;
    case 'move_timeline': { const j = idx(o.timeline), list = p.timelines!; const [t] = list.splice(j, 1); list.splice(Math.min(o.to ?? 0, list.length), 0, t!); return true; }
    case 'nest_timeline': {
      const j = idx(o.timeline), list = p.timelines!, me = list.find((t) => !t.body)!, it = list[j]!;
      if (!it.body) fail('invalid', '时间线不能放进它自己里面');
      const tracksOf = (id: string) => { const t = list.find((x) => x.id === id); return t ? (t.body ? t.body.tracks : p.tracks) : []; };
      const reaches = (ts: Track[], seen: Set<string>): boolean => ts.some((t) => t.clips.some((c) => c.timeline === me.id || (c.timeline ? !seen.has(c.timeline) && !!seen.add(c.timeline) && reaches(tracksOf(c.timeline), seen) : c.source.type === 'compound' && reaches(c.source.tracks, seen))));
      if (reaches(it.body!.tracks, new Set())) fail('invalid', `「${it.name}」里（某一层）放着眼前这条「${me.name}」，再放进来就套成圈了`);
      const len = Math.max(0, ...it.body!.tracks.flatMap((t) => t.clips.map(end)));
      if (len <= 0) fail('invalid', `时间线「${it.name}」是空的，没东西可放`);
      const track = o.track ?? p.tracks.find((t) => t.main)?.id ?? fail('invalid', '眼前这条时间线没有主轨，给个 track');
      return { op: 'add_clip', track, clip: { id: o.id ?? '', name: it.name, source: { type: 'compound', tracks: structuredClone(it.body!.tracks) }, start: Math.max(0, o.at ?? 0), src_in: 0, src_out: len, timeline: it.id } } as unknown as Op;
    }
  }
  return fail('invalid', `假后端还不会 ${o.op}`);
}

export function mockBackend(initial: Project, native = false) {
  let project = initial, revision = 0;
  let applying = 0;
  const undo: Project[] = [], redo: Project[] = [];
  const subs = new Set<(e: ProjectChanged) => void>();
  const emit = (e: ProjectChanged) => {
    applying++;
    setTimeout(() => {
      try { subs.forEach(f => f(e)); }
      finally { applying--; }
    }, 0);
    return e;
  };
  const changed = (by: ProjectChanged['by'], created: string[] = [], ops?: Op[], notes?: (string | null)[]): ProjectChanged =>
    ({ id: 'demo', revision, project, created, canUndo: undo.length > 0, canRedo: redo.length > 0, by, ops, notes });
  const wait = () => new Promise((r) => setTimeout(r, 4));
  const steps: Op[][] = [], rejected: { ops: Op[]; message: string }[] = [];
  function run(ops: Op[], by: ProjectChanged['by'], notes?: (string | null)[]) {
    let r;
    try { r = applyOps(project, ops); } catch (e) { rejected.push({ ops, message: (e as { message: string }).message }); throw e; }
    steps.push(structuredClone(ops));
    undo.push(project); redo.length = 0; project = r.project; revision++;
    names.push({ label: ops.length > 1 ? `${ops[0]!.op} 等 ${ops.length} 步` : ops[0]?.op ?? '', op: ops[0]?.op, count: Math.max(1, ops.length) }); redoNames.length = 0;
    return emit({ ...changed(by, r.created, ops, notes), undoStep: true });
  }
  const names: EditStep[] = [], redoNames: EditStep[] = [];
  const back = () => { const u = undo.pop(); if (u) { redo.push(project); project = u; revision++; redoNames.push(names.pop()!); } return !!u; };
  const forth = () => { const r = redo.pop(); if (r) { undo.push(project); project = r; revision++; names.push(redoNames.pop()!); } return !!r; };
  const pv: string[] = [];
  const sprite = { src: '/mock/car-strip.jpg', n: 15, step: 2 };
  const backend: EditorBackend & { ai: (ops: Op[], notes?: (string | null)[]) => ProjectChanged; get: () => Project; log: Op[][]; pv: string[]; pvError: string | null; steps: Op[][]; rejected: typeof rejected; first: Project } = {
    pvError: null,
    steps,
    rejected,
    first: structuredClone(initial),
    log: [],
    pv,
    get: () => project,
    async open() { await wait(); return changed('open'); },
    async apply(ops) {
      applying++;
      try { await wait(); backend.log.push(ops); return run(ops, 'ui'); }
      finally { applying--; }
    },
    async undo() { await wait(); back(); return emit(changed('undo')); },
    async redo() { await wait(); forth(); return emit(changed('redo')); },
    async editSteps() { await wait(); return { steps: [...names, ...[...redoNames].reverse()], at: names.length }; },
    async editStepsGo(at) {
      await wait();
      if (at > names.length + redoNames.length) throw { code: 'invalid', message: `一共只有 ${names.length + redoNames.length} 步` };
      const by = at < names.length ? 'undo' : 'redo';
      while (names.length > at && back());
      while (names.length < at && forth());
      return emit(changed(by));
    },
    async snapPoints(p, exclude) {
      const skip = new Set(exclude);
      return [0, ...p.tracks.flatMap((t) => t.clips.filter((c) => !skip.has(c.id)).flatMap((c) => [c.start, end(c)])), ...(p.markers ?? []).map((m) => m.at)];
    },
    async thumbs() { await wait(); return { path: sprite.src, src: sprite.src, thumbW: 40, thumbH: 72, times: Array.from({ length: sprite.n }, (_, i) => i * sprite.step) }; },
    async waveform(path, perSec) {
      await wait();
      const secs = path.includes('music') ? 120 : 30;
      let seed = path.length * 7919;
      const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
      const peaks: [number, number][] = Array.from({ length: Math.ceil(secs * perSec) }, (_, i) => {
        const t = i / perSec, env = path.includes('music') ? 0.55 + 0.25 * Math.sin(t * 2.1) : Math.max(0.05, Math.sin(t * 3.1) * 0.5 + 0.45 * Math.sin(t * 0.7));
        const v = Math.min(1, Math.abs(env) * (0.5 + rnd() * 0.6)) * 32767;
        return [-v, v];
      });
      return { peaks, perSec };
    },
    onChanged(cb) { subs.add(cb); return () => subs.delete(cb); },
    ai: (ops, notes) => run(ops, 'ai', notes),
  };
  if (native) backend.preview = fakePreview(() => project, pv, backend);
  backend.coverDoc = async () => ({ designs: project.cover?.designs ?? [], main: project.cover?.main ?? 0 });
  backend.pickFile = async (kinds) => { pv.push(`pick ${kinds.join(',')}`); return kinds.includes('cube') ? 'assets/暖色.cube' : null; };
  const featSubs = new Set<(p: FeatureProgress) => void>();
  let busy = false, stop = false;
  const featureCalls: { name: string; input: Record<string, unknown> }[] = [];
  const featureRejected: { name: string; input: unknown; message: string }[] = [];
  Object.assign(backend, { featureCalls, featureRejected });
  backend.feature = {
    list: async () => [{ id: 'yunxin.pic-mask', title: '打码', description: '', effects: 'write' }, { id: 'yunxin.motion-edit', title: '曲线变速、补帧、防抖', description: '', effects: 'write' }, { id: 'yunxin.voice', title: '降噪 / 人声分离 / 变声', description: '', effects: 'write' }, { id: 'yunxin.beats', title: '踩点', description: '', effects: 'write' }, { id: 'yunxin.duck', title: '配乐自动变小', description: '', effects: 'write' }, { id: 'yunxin.even', title: '响度统一', description: '', effects: 'write' },
      ...[['yunxin.speed-all', '整片变速'], ['yunxin.pic-shots', '按镜头切开'], ['yunxin.beat-arrange', '按拍子排画面'], ['yunxin.beat-fx', '卡点特效'], ['yunxin.pic-split', '分屏'],
        ['yunxin.cover-auto', 'AI 做封面'], ['yunxin.pic-face', '识别人脸']].map(([id, title]) => ({ id: id!, title: title!, description: '', effects: 'write', input: FEATURES[id!] as FeatureInfo['input'] }))],
    cancel: async () => { pv.push('feature_cancel'); stop = true; },
    onProgress: (cb) => { featSubs.add(cb); return () => { featSubs.delete(cb); }; },
    run: async (name, input) => {
      pv.push(`feature ${name} ${JSON.stringify(input)}`);
      if (busy) throw { code: 'busy', message: '正在做别的' };
      const bad = checkFeature(name, input);
      if (bad) { featureRejected.push({ name, input, message: bad }); throw { code: 'invalid', message: bad }; }
      featureCalls.push({ name, input: structuredClone(input) });
      if (name === 'yunxin.voice' && input.mode === 'vocals') throw { code: 'invalid', message: '这台电脑上还没装人声分离的模型，先到模型管理里下载' };
      busy = true; stop = false;
      try {
        const steps = name === 'yunxin.motion-edit' ? 20 : 5;
        for (let i = 1; i <= steps; i++) {
          await new Promise((r) => setTimeout(r, 120));
          if (stop) throw { code: 'cancelled', message: '已取消' };
          featSubs.forEach((f) => f({ name, task: name, done: i, total: steps, message: `第 ${i}/${steps} 段` }));
        }
      } finally { busy = false; }
      if (name === 'yunxin.pic-mask' && input.kind === 'faces' && (input.clips as string[]).includes('v2')) return { lines: ['「验收口播」第 1.2–2.0 秒（素材 4.6–5.4 秒）还露脸：侧脸没认出来', '打好了 2 张脸'], data: { ok: false, checked: true } };
      if (name === 'yunxin.pic-mask' && input.kind === 'box') return { lines: ['框住了，跟到第 3.4 秒'], data: { ok: true, checked: false } };
      if (name === 'yunxin.pic-mask') return { lines: ['挡好了：3 张脸，逐帧查过'], data: { ok: true, checked: true } };
      if (name === 'yunxin.pic-cutout') {
        const mode = Number(input.mode ?? 1);
        const ids = (input.clips as string[] | undefined) ?? [];
        const fx = (c: Clip) => (c.visual as { effects?: { name: string; params?: Record<string, number> }[] } | undefined)?.effects ?? [];
        const ops: Op[] = ids.map((id) => find(project, id).c).map((c) => {
          const old = fx(c).find((e) => e.name === 'cutout');
          return { op: 'set', clip: c.id, path: '/visual/effects', value: [...fx(c).filter((e) => e.name !== 'cutout'), { name: 'cutout', params: { ...old?.params, mode } }] };
        });
        if (ops.length) run(ops, 'ui');
        for (const id of ids) { const { c } = find(project, id); Object.assign(c, { matte: mode === 3 ? [] : [{ from: c.src_in, to: c.src_out, file: `.yunxin/matte/k/${c.src_in}-${c.src_out}.mp4` }] }); }
        return { lines: [mode === 3 ? `已给 ${ids.length} 段开启色度抠像` : `抠好了 ${ids.length} 段：人留下，背景透明了`], data: { clips: ids, mode } };
      }
      if (name === 'yunxin.cover-save') {
        const cover = input.cover as NonNullable<Project['cover']>;
        run([{ op: 'set_project', path: '/cover/designs', value: cover.designs }, { op: 'set_project', path: '/cover/main', value: cover.main }], 'ui');
        return { lines: ['封面做好了'], data: { exports: cover.designs!.map((d) => `/x/导出/验收口播-封面-${d.width}x${d.height}.jpg`), warnings: [] } };
      }
      if (name === 'yunxin.cover-auto') {
        const main = project.tracks.find((t) => t.main)!.clips;
        const frames = main.slice(0, 3).map((c, i) => ({ at: c.start + 500_000, score: 0.9 - i * 0.1, why: i ? '清楚、亮' : '清楚、亮、有脸', face: i ? null : 0.2 }));
        const designs = [{ style: 'pop', title: '租车省钱看这里', sub: '提前三天订更划算', why: '口播第一句的意思' }, { style: 'tag-red', title: '一天只要88块', sub: '', why: '片子里说的价格' }, { style: 'classic', title: '取车先拍照', sub: '还车加满油', why: '两条小窍门' }];
        const d = designs[0]!;
        if (input.save !== false) run([{ op: 'set_project', path: '/cover', value: { at: frames[0]!.at, text: d.title, sub: d.sub, style: d.style } }], 'ui');
        return { lines: [`封面做好了：标题「${d.title}」`], data: { at: frames[0]!.at, title: d.title, sub: d.sub, style: d.style, image: '/x/导出/验收口播-封面.jpg', ai: true, faces: true, candidates: frames, designs, warnings: [] } };
      }
      if (name === 'yunxin.pic-face') {
        const ids = (input.clips as string[]) ?? [];
        undo.push(project); project = structuredClone(project); revision++;
        for (const id of ids) Object.assign(find(project, id).c, { face_points: '.yunxin/faces/k-1.json' });
        emit(changed('ui'));
        return { lines: [`识别好了 ${ids.length} 段的人脸（478 点）`], data: { clips: ids, noFace: [], mesh: true } };
      }
      if (name === 'yunxin.pic-reshape') {
        const ids = (input.clips as string[]) ?? [];
        for (const id of ids) Object.assign(find(project, id).c, { face_points: '.yunxin/faces/k-0.json' });
        const fx = (c: Clip) => ((c.visual as { effects?: { name: string }[] } | undefined)?.effects ?? []);
        const ops: Op[] = ids.map((id) => find(project, id).c).filter((c) => !fx(c).some((e) => e.name === 'reshape'))
          .map((c) => ({ op: 'set', clip: c.id, path: '/visual/effects', value: [...fx(c), { name: 'reshape', params: { slim: 0.4, eyes: 0.3 } }] }) as Op);
        if (ops.length) run(ops, 'ui');
        return { lines: [`美型开好了 ${ids.length} 段`], data: { clips: ids, noFace: [] } };
      }
      return { lines: ['做好了'], data: {} };
    },
  };
  const voiceSubs = new Set<(p: { done: number; total: number; message: string }) => void>();
  backend.voice = {
    list: async () => [{ id: 'yun:xiaoyun', name: '知性女声', gender: 'female', sample: '/mock/car-strip.jpg', engine: 'yun' }, { id: 'yun:xiaogang', name: '沉稳男声', engine: 'yun' }, { id: 'say:Tingting', name: '电脑自带·婷婷', engine: 'say' }],
    speak: async ({ text, voice, at, captions }) => {
      pv.push(`speak ${voice} ${at ?? '-'} ${captions}`);
      for (let i = 1; i <= 3; i++) { await new Promise((r) => setTimeout(r, 120)); voiceSubs.forEach((f) => f({ done: i, total: 3, message: `第 ${i}/3 句` })); }
      const len = Math.max(1, text.length) * 250_000, tid = 'tVoice';
      const ops: Op[] = [...(project.tracks.some((t) => t.id === tid) ? [] : [{ op: 'add_track' as const, kind: 'audio' as const, id: tid, name: '配音', at: 0 }]),
        { op: 'add_clip', track: tid, clip: { name: '配音', source: { type: 'audio', path: 'media/配音.m4a', duration: len }, start: at ?? 0, src_in: 0, src_out: len } }];
      run(ops, 'ui');
      return { lines: [`念好了：${text.slice(0, 12)}`] };
    },
    sampleSrc: (x) => x,
    onProgress: (cb) => { voiceSubs.add(cb); return () => { voiceSubs.delete(cb); }; },
  };
  return Object.assign(backend, { pendingEdits: () => applying });
}


const DEFAULT_V = { transform: { x: 0, y: 0, scale_x: 1, scale_y: 1, rotation: 0, flip_h: false, flip_v: false }, crop: { left: 0, top: 0, right: 0, bottom: 0 }, corner_radius: 0, opacity: 1, blend: 'normal', adjust: {}, anim: {} };
const V = () => ({ transform: { x: 0, y: 0, scale_x: 1, scale_y: 1, rotation: 0, flip_h: false, flip_v: false }, crop: { left: 0, top: 0, right: 0, bottom: 0 }, corner_radius: 0, opacity: 1, blend: 'normal', adjust: {}, anim: {} });
const A = () => ({ volume: 1, fade_in: 0, fade_out: 0, denoise: false });
const TS = (): CoreTextStyle => ({ font: '', size: 64, weight: 400, italic: false, underline: false, align: 'center', vertical: false, letter_spacing: 0, line_height: 1.2, fill: { solid: '#FFFFFF' } });

export function demoProject(many = 0): Project {
  const talk = { type: 'video' as const, path: 'media/验收口播.mp4', duration: 29_700_000 };
  const lens = many ? Array.from({ length: many }, (_, i) => 0.4 + ((i * 37) % 10) / 10) : [3.4, 4.2, 2.9, 4.3, 2.0, 2.9, 5.2];
  let at = 0, src = 0;
  const main: Clip[] = lens.map((l, i) => {
    const c: Clip = { id: `v${i + 1}`, name: '验收口播.mp4', source: talk, start: Math.round(at * S), src_in: Math.round((src % 25) * S), src_out: Math.round(((src % 25) + l) * S), visual: V(), audio: A() };
    at += l; src += l + 0.35;
    return c;
  });
  if (!many) {
    main[1]!.keyframes = { scale_x: [{ at: main[1]!.src_in + 600_000, value: 1 }, { at: main[1]!.src_in + 3_000_000, value: 1.2 }] };
    main[2]!.transition = { kind: 'dissolve', duration: 400_000 };
  }
  const total = Math.round(at * S);
  const cueTexts = ['大家好，我是星河租车的小李', '今天给大家介绍一下怎么租车最划算', '第一个办法', '提前三天预定', '我们的车都是准新车', '里程不超过2万公里', '一天只要88块', '取车的时候', '记得先拍照', '还车之前', '把油加满', '这样就不会多花冤枉钱'];
  const cueAt = [0.3, 3.4, 7.6, 9.2, 10.9, 12.8, 15.0, 17.2, 18.8, 20.6, 21.8, 23.2];
  const cues: Clip[] = many ? [] : cueTexts.map((text, i) => {
    const s = Math.round(cueAt[i]! * S), e = Math.round((cueAt[i + 1] ?? 25) * S) - 150_000;
    return { id: `s${i + 1}`, source: { type: 'cue', text }, start: s, src_in: 0, src_out: e - s };
  });
  const titles: [number, number, string][] = [[0.2, 3.2, '租车省钱看这里·提前预定，取还车有讲究'], [9.0, 11.2, '提前三天预定'], [12.6, 14.8, '准新车'], [15.1, 17.0, '一天88块'], [18.5, 20.5, '取车先拍照'], [21.6, 23.4, '还车加满油']];
  const tracks: Track[] = [
    { id: 'tA', kind: 'audio', name: '', clips: [{ id: 'a1', name: '清晨指弹吉他', source: { type: 'audio', path: 'media/music-清晨指弹吉他.m4a', duration: 120_000_000 }, start: 0, src_in: 0, src_out: total, audio: { ...A(), volume: 0.3 } }] },
    { id: 'tM', kind: 'video', main: true, name: '', clips: main },
    { id: 'tP', kind: 'text', name: '', clips: many ? [] : [{ id: 'p1', name: '进度条', source: { type: 'text', text: '进度条' }, start: 0, src_in: 0, src_out: total, visual: V() }] },
    { id: 'tT', kind: 'text', name: '', clips: many ? [] : titles.map(([a, b, text], i) => ({ id: `x${i + 1}`, source: { type: 'text', text, style: { ...TS(), size: 72, weight: 700, strokes: [{ color: '#000000', width: 0.06 }] } }, start: Math.round(a * S), src_in: 0, src_out: Math.round((b - a) * S), visual: V() })) },
    { id: 'tC', kind: 'caption', name: '', clips: cues, caption_style: { text: { ...TS(), size: 56, weight: 700, strokes: [{ color: '#000000', width: 0.08 }] }, transform: V().transform, anim: {}, balance: true, karaoke: 'sung' } },
  ];
  return { version: 1, name: '验收口播', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } }, settings: { magnet: true, linkage: true }, tracks, markers: [] };
}

export function pixelProject(): Project {
  const img = (id: string, path: string, x: number, y: number, s: number): Clip => ({ id, name: id, source: { type: 'image', path }, start: 0, src_in: 0, src_out: 4 * S, visual: { ...V(), transform: { ...V().transform, x, y, scale_x: s, scale_y: s } } });
  const words = ['一', '二', '三', '四'].map((text, i) => ({ text, start: i * S, end: (i + 1) * S }));
  return { version: 1, name: '像素', stage: { width: 360, height: 640, fps: { num: 30, den: 1 } }, settings: { magnet: true, linkage: true }, markers: [], tracks: [
    { id: 'tM', kind: 'video', main: true, name: '', clips: [img('p1', 'media/base.png', 0, 0, 0.5)] },
    { id: 'tG', kind: 'video', name: '', clips: [img('pg', 'media/green.png', -125, -250, 0.25)] },
    { id: 'tS', kind: 'video', name: '', clips: [img('ps', 'media/skin.png', 125, -250, 0.25)] },
    { id: 'tP', kind: 'video', name: '', clips: [{ ...img('pm', 'media/person.png', 135, 0, 0.2), matte: [{ from: 0, to: 4 * S, file: 'media/person-matte.png' }] } as Clip] },
    { id: 'tF', kind: 'video', name: '', clips: [{ ...img('pf', 'media/face.mp4', 0, -158, 1 / 3), source: { type: 'video', path: 'media/face.mp4', duration: 4 * S }, face_points: 'media/face-points.json' } as Clip] },
    { id: 'tT', kind: 'text', name: '', clips: [{ id: 'pt', source: { type: 'text', text: '字字字', style: { ...TS(), size: 60 } }, start: 0, src_in: 0, src_out: 4 * S, visual: { ...V(), transform: { ...V().transform, y: 220 } } }] },
    { id: 'tC', kind: 'caption', name: '', clips: [{ id: 'pc', source: { type: 'cue', text: '一二三四', words }, start: 0, src_in: 0, src_out: 4 * S }],
      caption_style: { text: { ...TS(), size: 56, weight: 700, strokes: [{ color: '#000000', width: 0.08 }] }, transform: { ...V().transform, y: 285 }, anim: {}, balance: true, karaoke: 'sung' } },
    { id: 'tQ', kind: 'video', name: '', clips: [{ ...img('pq', 'media/quad.png', 0, 0, 1), start: 10 * S }] },
    { id: 'tH', kind: 'video', name: '', clips: [{ ...img('ph', 'media/bands.png', 0, 0, 1), start: 15 * S }] },
    { id: 'tW', kind: 'video', name: '', clips: [{ ...img('pw', 'media/tones.png', 0, 0, 1), start: 20 * S }] },
  ] };
}

function fakePreview(project: () => Project, pv: string[], host: { pvError: string | null; levels?: Levels | null }) {
  let saved = 0;
  let at = 0, playing = false, last = 0, timer = 0, rate = 1, peeking = false;
  const subs = new Set<(s: { at: Us; playing: boolean; rate: number; peeking: boolean; error: string | null; levels: Levels | null }) => void>();
  const total = () => Math.max(0, ...project().tracks.filter((t) => t.kind !== 'caption').flatMap((t) => t.clips.map(end)));
  const emit = () => subs.forEach((f) => f({ at, playing, rate, peeking, error: host.pvError, levels: host.levels ?? null }));
  const tick = () => {
    const now = performance.now();
    if (playing && !peeking) { at = Math.max(0, Math.min(total(), at + (now - last) * 1000 * rate)); if ((rate > 0 && at >= total()) || (rate < 0 && at <= 0)) playing = false; }
    last = now; emit();
  };
  const ok = (name: string, f: () => void = () => {}) => async () => { pv.push(name); f(); tick(); };
  timer = window.setInterval(tick, 33);
  void timer;
  return {
    seek: async (t: Us) => { pv.push(`seek ${t}`); at = t; tick(); },
    play: ok('play', () => { if (at >= total()) at = 0; playing = true; last = performance.now(); }),
    pause: ok('pause', () => { playing = false; }),
    toggle: ok('toggle', () => { playing = !playing; last = performance.now(); }),
    scrub: async (t: Us) => { pv.push('scrub'); playing = false; at = t; tick(); },
    scrubEnd: ok('scrub_end'),
    onState: (cb: (s: { at: Us; playing: boolean; rate: number; peeking: boolean; error: string | null; levels: Levels | null }) => void) => { subs.add(cb); return () => { subs.delete(cb); }; },
    rate: async (r: number) => { if (r === 0) throw { code: 'invalid', message: '0 倍用暂停' }; pv.push(`rate ${r}`); rate = r < 0 ? Math.max(-2, Math.min(-0.5, r)) : Math.max(0.25, Math.min(4, r)); tick(); },
    peek: async (t: Us) => { pv.push('peek'); if (!peeking) saved = at; peeking = true; at = t; tick(); },
    peekEnd: async () => { pv.push('peek_end'); if (peeking) at = saved; peeking = false; tick(); },
    volume: async (v: number, m: boolean) => { if (!(v >= 0 && v <= 1)) throw { code: 'invalid', message: `预览音量要在 0 到 1 之间，给的是 ${v}` }; pv.push(`volume ${v} ${m}`); },
    uncrop: async (clip: string | null) => { pv.push(`uncrop ${clip ?? ''}`); },
    fullscreen: async (on: boolean) => { pv.push(`fullscreen ${on}`); return on; },
  };
}
