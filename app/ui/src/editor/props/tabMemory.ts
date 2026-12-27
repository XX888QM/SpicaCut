export type TabPlace = { tab: string; sub: Record<string, string> };

const places = new Map<string, Map<string, TabPlace>>();

export const recall = (draft: string, kind: string): TabPlace => places.get(draft)?.get(kind) ?? { tab: '', sub: {} };

export function remember(draft: string, kind: string, patch: Partial<TabPlace>) {
  const tabs = places.get(draft) ?? new Map<string, TabPlace>();
  tabs.set(kind, { ...recall(draft, kind), ...patch });
  places.set(draft, tabs);
}

export function forcedTab(before: string | undefined, now: string | undefined, tab: string): string | null {
  if (!now || now === before || (now === 'caption' && tab === 'cues')) return null;
  return 'text';
}
