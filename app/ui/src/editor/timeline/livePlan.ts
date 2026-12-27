import { clipEnd, visibleRange } from '../geom.ts';
import type { Clip, Op, Project, ProjectChanged, Track } from '../types.ts';

export type Task = 'split' | 'trim' | 'delete' | 'move' | 'caption' | 'audio' | 'voice' | 'music' | 'effect' | 'sticker' | 'title' | 'insert' | 'speed' | 'volume' | 'grade' | 'transition' | 'edit' | 'marker' | 'keyframe' | 'cutRange';
export type Step = {
  kind: 'cut' | 'strike' | 'ring' | 'insert';
  task: Task; track: string; from: number; to: number; clip?: string; note?: string;
};
const MAX = 10;

function sample<T>(list: T[], n = MAX) {
  if (list.length <= n) return list;
  return Array.from({ length: n }, (_, i) => list[Math.round(i * (list.length - 1) / Math.max(1, n - 1))]!);
}

export function representatives(steps: Step[]): Step[] {
  if (steps.length <= MAX) return steps;
  const groups = new Map<string, Step[]>();
  for (const s of steps) {
    if (!groups.has(s.track)) groups.set(s.track, []);
    groups.get(s.track)!.push(s);
  }
  const lanes = sample([...groups.values()]).map(list => ({ list, n: 0 }));
  let left = MAX;
  while (left) for (const lane of lanes) {
    if (lane.n < lane.list.length) { lane.n++; if (!--left) break; }
  }
  return lanes.flatMap(({ list, n }) => sample(list, n));
}

function content(track: Track, c: Clip): Task {
  switch (c.source.type) {
    case 'cue': return 'caption';
    case 'audio': return /^dub\d+$/.test(track.id) ? 'voice' : /^music\d+$/.test(track.id) ? 'music' : 'audio';
    case 'effect': case 'sticker': return c.source.type;
    case 'text': return 'title';
    default: return track.kind === 'text' ? 'title' : 'insert';
  }
}

function editTask(op: Op): Task {
  switch (op.op) {
    case 'move': case 'trim': return op.op;
    case 'edit_cue': return 'caption';
    case 'set_speed': return 'speed';
    case 'add_transition': case 'remove_transition': return 'transition';
    case 'set_keyframe': case 'remove_keyframe': return op.prop === 'volume' ? 'volume' : 'keyframe';
    case 'set':
      if (/^\/(audio|keyframes)\/volume/.test(op.path)) return 'volume';
      if (/^\/visual\/(adjust|filter)/.test(op.path)) return 'grade';
      if (op.path.startsWith('/audio/')) return 'audio';
      if (op.path.startsWith('/source/text')) return 'title';
  }
  return 'edit';
}

function shifts(size: number) {
  const sums = new Float64Array(size + 1);
  return {
    add(i: number, duration: number) {
      for (let j = i + 1; j < sums.length; j += j & -j) sums[j]! += duration;
    },
    at(i: number) {
      let offset = 0;
      for (let j = i + 1; j > 0; j -= j & -j) offset += sums[j]!;
      return offset;
    },
  };
}

export function script(before: Project, change: ProjectChanged) {
  const steps: Step[] = [], origin = new Map<string, { track: string; start: number }>();
  const ops = change.ops ?? [];
  if (!ops.length) return { steps, origin };
  const tracks = new Map(change.project.tracks.map(t => [t.id, t]));
  const after = new Map<string, { t: Track; c: Clip }>();
  type Range = { t: Track; i: number; from: number; to: number; offset: number; right?: Range };
  const old = new Map<string, Range>();
  for (const t of before.tracks) t.clips.forEach((c, i) => old.set(c.id, { t, i, from: c.start, to: clipEnd(c), offset: 0 }));
  const added = new Map<string, Map<number, Clip>>();
  for (const t of change.project.tracks) {
    const fresh = new Map<number, Clip>();
    for (const c of t.clips) {
      after.set(c.id, { t, c });
      if (!old.has(c.id)) fresh.set(c.start, c);
    }
    added.set(t.id, fresh);
  }
  const pending = new Map<string, Clip[]>();
  const removed = new Set(ops.flatMap(op => op.op === 'delete' ? op.clips : []));
  const transient: string[] = [];
  const order = new Map(change.created.map((id, i) => [id, i]));
  for (let i = change.created.length - 1; i >= 0; i--) {
    const id = change.created[i]!, hit = after.get(id);
    if (!hit && removed.has(id)) transient.push(id);
    if (!hit) continue;
    if (!pending.has(hit.t.id)) pending.set(hit.t.id, []);
    pending.get(hit.t.id)!.push(hit.c);
  }
  function take(track: string, start: number, id?: string) {
    const fresh = added.get(track), queue = pending.get(track);
    let c = id ? after.get(id)?.c : fresh?.get(start);
    while (!id && !c && queue?.length) {
      const next = queue.pop()!;
      if (fresh?.has(next.start)) c = next;
    }
    if (c) fresh?.delete(c.start);
    return c;
  }

  function rightPart(track: string, at: number) {
    const queue = pending.get(track), fresh = added.get(track);
    while (queue?.length && !fresh?.has(queue.at(-1)!.start)) queue.pop();
    const right = queue?.at(-1), gone = transient.at(-1);
    if (gone && (!right || order.get(gone)! < order.get(right.id)!)) return transient.pop();
    return take(track, at, right?.id)?.id;
  }

  const gaps = new Map<Track, ReturnType<typeof shifts>>();
  function close({ t, i, right }: Range, duration: number) {
    if (!gaps.has(t)) gaps.set(t, shifts(t.clips.length));
    gaps.get(t)!.add(i + 1, duration);
    for (let r = right; r; r = r.right) r.offset += duration;
  }
  const marks = new Map(change.project.markers?.map(m => [m.id, m.at]));
  const main = change.project.tracks.find(t => t.main) ?? change.project.tracks.find(t => t.kind === 'video');
  const cuts = sample(ops.flatMap((o, i) => o.op === 'cut_range' ? [i] : []));
  const inserted = new Set(ops.flatMap(o => o.op === 'insert_clip' ? [o.track] : []));
  if (cuts.length && change.by !== 'ui') {
    const times = [...new Set([...added.values()].flatMap(m => [...m.keys()]))].sort((a, b) => a - b);
    const shift = shifts(times.length), seams = new Map<number, number>();
    for (let j = ops.length - 1; j >= 0; j--) {
      const op = ops[j]!;
      if (op.op !== 'cut_range') continue;
      let lo = 0, hi = times.length;
      while (lo < hi) {
        const m = (lo + hi) >>> 1;
        if (times[m]! + shift.at(m) < op.start) lo = m + 1; else hi = m;
      }
      if (lo === times.length) continue;
      if (times[lo]! + shift.at(lo) === op.start) seams.set(times[lo]!, lo);
      shift.add(lo, op.end - op.start);
    }
    for (const t of before.tracks) {
      if (t.locked || inserted.has(t.id)) continue;
      for (const [time, c] of added.get(t.id) ?? []) {
        const i = seams.get(time);
        if (i == null) continue;
        const start = time + shift.at(i);
        const [a] = visibleRange(t.clips, start, start);
        const prev = t.clips[a];
        if (prev && prev.start < start && clipEnd(prev) > start) {
          origin.set(c.id, { track: t.id, start });
          added.get(t.id)!.delete(time);
        }
      }
    }
  }
  const seen = new Set<string>();
  ops.forEach((op, index) => {
    const note = change.notes?.[index] || undefined;
    function target(id: string, task?: Task) {
      const hit = after.get(id);
      if (!hit || seen.has(id)) return;
      const { t, c } = hit;
      seen.add(id);
      steps.push({ kind: task ? 'ring' : 'insert', task: task ?? content(t, c), track: t.id, from: c.start, to: clipEnd(c), clip: id, note });
    }
    switch (op.op) {
      case 'cut_range': {
        if (!cuts.includes(index)) return;
        let { start, end } = op;
        for (let j = index - 1; j >= 0; j--) {
          const prev = ops[j]!;
          if (prev.op !== 'cut_range') continue;
          if (start >= prev.start) start += prev.end - prev.start;
          if (end > prev.start) end += prev.end - prev.start;
        }
        let seam = op.start;
        if (change.by === 'ui') for (let j = index + 1; j < ops.length; j++) {
          const next = ops[j]!;
          if (next.op === 'cut_range' && seam > next.start) seam = Math.max(next.start, seam - (next.end - next.start));
        }
        for (const t of before.tracks) {
          if (t.locked) continue;
          const [a, b] = visibleRange(t.clips, start + 1, end - 1);
          if (a >= b) continue;
          if (change.by !== 'ui' && inserted.has(t.id) && t.clips[a]!.start < start && clipEnd(t.clips[a]!) > end) {
            const right = rightPart(t.id, op.start);
            if (right && after.has(right)) origin.set(right, { track: t.id, start: end });
          }
          if (change.by === 'ui') steps.push({ kind: 'cut', task: 'cutRange', track: t.id, from: seam, to: seam, note });
          else steps.push({ kind: 'strike', task: 'cutRange', track: t.id, from: Math.max(start, t.clips[a]!.start), to: Math.min(end, clipEnd(t.clips[b - 1]!)), note });
        }
        return;
      }
      case 'delete':
        if (change.by === 'ui') return;
        for (const id of op.clips) {
          const r = old.get(id);
          if (!r) continue;
          steps.push({ kind: 'strike', task: 'delete', track: r.t.id, from: r.from, to: r.to, note });
          old.delete(id);
          if (op.ripple || (r.t.main && before.settings.magnet)) close(r, r.to - r.from);
        }
        return;
      case 'split': case 'trim': {
        if (op.op === 'trim' && change.by === 'ui') {
          const hit = after.get(op.clip);
          if (hit) {
            const at = op.edge === 'end' ? clipEnd(hit.c) : hit.c.start;
            steps.push({ kind: 'cut', task: 'trim', track: hit.t.id, clip: op.clip, from: at, to: at, note });
          }
          return;
        }
        const r = old.get(op.clip);
        if (!r) return;
        const at = (op.op === 'split' ? op.at : op.to) + r.offset + (gaps.get(r.t)?.at(r.i) ?? 0);
        if (at <= r.from || at >= r.to) { if (op.op === 'trim') target(op.clip, 'trim'); return; }
        const track = r.t.id;
        if (op.op === 'split') {
          steps.push({ kind: 'cut', task: 'split', track, from: at, to: at, note });
          const right = rightPart(track, op.at);
          if (right) {
            r.right = { ...r, from: at };
            old.set(right, r.right);
            if (after.has(right)) origin.set(right, { track, start: at });
          }
          r.to = at;
          return;
        }
        const head = op.edge === 'start', from = head ? r.from : at, to = head ? at : r.to;
        steps.push({ kind: 'strike', task: 'trim', track, from, to, note });
        if (head) r.from = at; else r.to = at;
        if (op.ripple || (r.t.main && before.settings.magnet)) {
          if (head) r.offset += to - from;
          close(r, to - from);
        }
        return;
      }
      case 'add_clip': case 'insert_clip': case 'overwrite_clip': case 'add_cue': {
        const c = op.op === 'add_cue' ? take(op.track, op.cue.start, op.id)
          : take(op.track, op.op === 'add_clip' ? op.clip.start : op.at, op.clip.id);
        if (c) target(c.id);
        return;
      }
      case 'set_cues':
        for (const c of sample(tracks.get(op.track)?.clips ?? [])) target(c.id);
        return;
      case 'set_track': {
        const t = tracks.get(op.track);
        if (t?.clips[0]) target(t.clips[0].id, t.kind === 'caption' ? 'caption' : 'edit');
        return;
      }
      case 'add_marker': case 'set_marker': case 'rename_marker': {
        const at = op.op === 'add_marker' ? op.at : marks.get(op.marker);
        if (main && at != null) steps.push({ kind: 'ring', task: 'marker', track: main.id, from: at, to: at, note });
        return;
      }
      default:
        if ('clip' in op && typeof op.clip === 'string') target(op.clip, editTask(op));
    }
  });
  return { steps: representatives(steps), origin };
}
