import type { Folders, ProjectInfo } from '../api/types.ts';
import { pickDrafts, type DraftSort } from '../lib/format.ts';

export function visibleDrafts(list: ProjectInfo[], fs: Folders, inside: string | null, search: string, sort: DraftSort, pinned: Set<string>) {
  const folders = new Map(fs.folders.map((f) => [f.id, f]));
  const here = folders.get(inside ?? '');
  const counts = new Map<string, number>();
  for (const d of list) {
    const id = fs.placed[d.id];
    if (id) counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  const q = search.trim();
  const shown = pickDrafts(list, q, sort)
    .filter((d) => q || folders.get(fs.placed[d.id] ?? '') === here)
    .sort((a, b) => Number(pinned.has(b.id)) - Number(pinned.has(a.id)));
  return { shown, counts, folders, here };
}

export function toggleDraft(visible: string[], selected: string[], id: string, anchor?: string) {
  const from = anchor ? visible.indexOf(anchor) : -1;
  const to = visible.indexOf(id);
  const next = new Set(selected);
  if (from >= 0 && to >= 0) {
    for (const item of visible.slice(Math.min(from, to), Math.max(from, to) + 1)) next.add(item);
  } else if (next.has(id)) next.delete(id);
  else next.add(id);
  return visible.filter((item) => next.has(item));
}

export function readPins(value: unknown): Set<string> {
  return new Set(Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string' && !!v) : []);
}

export function moveIds(ids: string[], fs: Folders, folder: string | null) {
  const valid = new Set(fs.folders.map((f) => f.id));
  return ids.filter((id) => (valid.has(fs.placed[id] ?? '') ? fs.placed[id] : null) !== folder);
}
