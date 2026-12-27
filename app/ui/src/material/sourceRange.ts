import type { MediaItem, Op, Project } from '../api/types.ts';
import { opsToAdd } from '../lib/ops.ts';

export function sourceRange(from: number | null, to: number | null, total: number): [number, number] | null {
  const a = from ?? 0, b = to ?? total;
  return Number.isSafeInteger(a) && Number.isSafeInteger(b) && a >= 0 && b > a && b <= total ? [a, b] : null;
}

export function sourceOps(project: Project, item: MediaItem, range: [number, number], at: number, overwrite: boolean, newId: () => string): Op[] {
  const ops = opsToAdd(project, { from: 'media', item }, at, newId);
  const target = item.kind === 'audio' ? project.tracks.find((t) => t.kind === 'audio' && !t.locked) : project.tracks.find((t) => t.main);
  const result = overwrite && target ? ops.filter((op) => op.op !== 'add_track') : ops;
  return result.map((op) => {
    if (op.op !== 'insert_clip' && op.op !== 'add_clip') return op;
    const clip = { ...op.clip as object, src_in: range[0], src_out: range[1] };
    return overwrite && target ? { op: 'overwrite_clip', track: target.id, at, clip } : { ...op, clip };
  });
}
