import type { ExportJob, ExportOptions, ProjectInfo } from '../api/types.ts';
import { outSize } from '../shell/exportValues.ts';
import type { Resolution } from '../lib/format.ts';
import { groupIssues, type Result } from './preflight.ts';

export type BatchSettings = {
  folder: string; resolution: Resolution | ''; codec: 'h264' | 'hevc';
  quality: NonNullable<ExportOptions['quality']>; fps?: number; audio: boolean;
};

export function reviewSummary(result: Pick<Result, 'issues'>) {
  const groups = groupIssues(result.issues);
  return {
    count: groups.reduce((sum, group) => sum + group.list.length, 0),
    manual: groups.some((group) => group.group === 'manual'),
  };
}

export function batchOptions(draft: ProjectInfo, settings: BatchSettings): ExportOptions {
  const { folder, resolution, codec, quality, fps, audio } = settings;
  const name = (draft.name.trim() || draft.id).replace(/[/\\:\x00-\x1f]/g, '_');
  return {
    output: folder.replace(/\/+$/, '') + '/' + name + '.mp4', codec, quality, fps, audio,
    ...(resolution ? outSize(draft.width || 1, draft.height || 1, resolution, '') : {}),
  };
}

export function mergeJobs(list: ExportJob[], updates: ExportJob[], snapshot = false): ExportJob[] {
  const byId = new Map(list.map((j) => [j.job, j]));
  for (const j of updates) {
    const old = byId.get(j.job);
    if (old && j.state === 'running' && (old.state !== 'running' || (!old.queued && j.queued) || (snapshot && old.progress > j.progress))) continue;
    if (snapshot && old?.retryable === false && old.state !== 'running' && j.retryable) continue;
    byId.set(j.job, j);
  }
  return [...byId.values()];
}

export function orderJobs(list: ExportJob[]) {
  const chronological = [...list].sort((a, b) => Number(a.job.slice(1)) - Number(b.job.slice(1)) || (a.createdAt ?? 0) - (b.createdAt ?? 0));
  const active = chronological.filter((j) => j.state === 'running');
  return [...active, ...chronological.filter((j) => j.state !== 'running').reverse()];
}
