import type { Project } from '../editor/types.ts';
import type { EditorStore } from '../editor/store.ts';

export function captionTargets(project: Project, selection: string[]) {
  const selected = new Set(selection);
  const sources = new Map<string, string[]>();
  for (const track of project.tracks) {
    if (!selected.size && !track.main) continue;
    for (const { id, source } of track.clips) {
      if (selected.size && !selected.has(id)) continue;
      if (source.type !== 'video' && source.type !== 'audio') continue;
      const ids = sources.get(source.path) ?? [];
      ids.push(id);
      sources.set(source.path, ids);
    }
  }
  if (!sources.size) return selected.size ? [] : [{ listen: undefined, clips: [] as string[] }];
  return Array.from(sources, ([path, ids]) => selected.size ? { listen: ids[0], clips: ids } : { listen: path, clips: [] as string[] });
}

export function captionInput(selection: string[], clips: string[]) {
  if (!selection.length) return {};
  if (!clips.length) return null;
  return clips.length === 1 ? { clip: clips[0] } : { clips };
}

export interface CaptionPlan {
  project: Project | null;
  selection: string[];
  draft?: string;
  script: string;
  lang: 'zh' | 'zh-en';
}

export function currentCaptionPlan(store: EditorStore, plan: CaptionPlan, active: CaptionPlan | null) {
  return plan === active && !!plan.project && store.state.project === plan.project && store.state.selection === plan.selection
    && store.backend.draftId?.() === plan.draft && !store.state.live;
}
