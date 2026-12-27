import type { EditorStore } from '../editor/store.ts';
import type { Op, Project as EditorProject } from '../editor/types.ts';
import type { LibraryItem, Project } from '../api/types.ts';
import { clipLen, mainClipAt, opsToAdd } from '../lib/ops.ts';
import { t } from '../i18n/index.ts';

let nextTrack = 0;

export function auditionPlan(p: Project, item: LibraryItem, at: number, small: boolean) {
  const ops = opsToAdd(p, { from: 'library', item }, at, () => `t_trial${Date.now().toString(36)}_${++nextTrack}`);
  if (item.kind !== 'filter' && item.kind !== 'effect') {
    const transition = ops.find((op) => op.op === 'add_transition');
    const time = transition ? p.tracks.flatMap((track) => track.clips).find((c) => c.id === transition.clip)?.start ?? at : at;
    return { ops, times: [time], dynamic: false, step: 0 };
  }

  const main = mainClipAt(p, at);
  const clip = item.kind === 'filter' ? main : p.tracks.filter((track) => track.kind === 'video' && !track.hidden)
    .flatMap((track) => track.clips).find((c) => !c.disabled && c.start <= at && at < c.start + clipLen(c));
  if (!clip || clip.disabled) throw new Error(t('audition.noVideo'));
  const target = ops.find((op) => op.op === 'add_clip')?.track;
  if (p.tracks.some((track) => track.hidden && (item.kind === 'filter' ? track.main : track.id === target))) throw new Error(t('audition.hidden'));

  const step = small ? 160 : 100;
  const span = Math.min(clip.start + clipLen(clip) - at, (small ? 8 : 16) * step * 1000);
  const times = Array.from({ length: Math.ceil(span / (step * 1000)) }, (_, i) => at + i * step * 1000);
  return { ops, times, dynamic: true, step };
}

export async function applyAudition(store: EditorStore, start: { id?: string; project: EditorProject | null }, plan: ReturnType<typeof auditionPlan>) {
  if (!start.project || !start.id || store.backend.draftId?.() !== start.id || store.state.project !== start.project) return t('material.preview.changed');
  if (store.state.running || store.state.live) return t('audition.busy');
  const revision = await store.applyChecked(plan.ops as Op[], start.project);
  return revision === null ? t('audition.rejected') : null;
}
