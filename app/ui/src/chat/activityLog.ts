import type { Changed, McpActivity } from '../api/types.ts';
import { fmtTime } from './refs.ts';
import { t } from '../i18n/index.ts';
import { OPS } from './toolCard.ts';

export type FeedAction = McpActivity & { archived?: boolean };

export type Activity = Omit<FeedAction, 'source'> & {
  source: 'ai' | 'mcp' | 'mep';
  undoable?: boolean;
  cut?: [number, number];
  cues?: number;
  unsaved?: boolean;
};

export function mergeActivity(current: FeedAction[], incoming: FeedAction[]) {
  const items = new Map(current.map(row => [row.id, row]));
  for (const row of incoming) {
    const prev = items.get(row.id);
    if (!prev || prev.state === 'running' || (row.state !== 'running' && row.at > prev.at)) {
      items.set(row.id, row.archived && prev ? { ...row, archived: prev.archived } : row);
    }
  }
  return [...items.values()].sort((a, b) => b.at - a.at).slice(0, 100);
}

export function archiveEdits(rows: Activity[]) {
  return rows.map(row => row.archived ? row : { ...row, archived: true, undoable: false });
}

export function recordEdit(rows: Activity[], change: Changed, at: number): Activity[] {
  const { id, revision, project, by, ops, created, canUndo, unsaved } = change;
  const previous = rows.find(row => row.project === id && !row.archived);
  const older = previous?.undoable
    ? rows.map(row => row === previous ? { ...row, undoable: false } : row)
    : rows;
  if ((by !== 'ai' && by !== 'mcp') || !ops?.length || (previous && previous.revision! >= revision)) return older;
  const clips = new Set(project.tracks.flatMap(track => track.clips.map(c => c.id)));
  const clip = created.find(id => clips.has(id)) ?? ops.map(o => o.clip).find((id): id is string => typeof id === 'string' && clips.has(id));
  const cut = ops.find(o => o.op === 'cut_range');
  const cues = ops.find(o => o.op === 'set_cues')?.cues;
  const row: Activity = {
    id: `edit-${revision}-${at}`, source: by, project: id, action: 'apply', state: 'done', at, revision,
    count: ops.length, ops: ops.map(o => o.op), clip, undoable: change.undoStep === true && canUndo && !unsaved, unsaved,
    cut: typeof cut?.start === 'number' && typeof cut.end === 'number' ? [cut.start, cut.end] : undefined,
    cues: Array.isArray(cues) ? cues.length : undefined,
  };
  return [row, ...older].slice(0, 100);
}

export function activityRows(project: string, actions: FeedAction[], edits: Activity[]) {
  const rows = edits.filter(row => row.project === project);
  for (const action of actions) {
    if (action.project !== project) continue;
    const match = action.action === 'apply' && action.state === 'done' && action.revision !== undefined
      ? rows.findIndex(r => r.source === 'mcp' && r.id.startsWith('edit-') && r.revision === action.revision && r.archived === action.archived)
      : -1;
    const source = action.source ?? 'mcp';
    if (match !== -1) rows[match] = { ...rows[match]!, id: action.id, source, at: action.at, clip: rows[match]!.clip ?? action.clip };
    else rows.push({ ...action, source, undoable: false });
  }
  return rows.sort((a, b) => b.at - a.at).slice(0, 100);
}

export function activityTitle(row: Activity, features: Record<string, string>) {
  const n = row.count ?? 0;
  switch (row.action) {
    case 'create': return t('chat.activity.create');
    case 'open': return t('chat.tool.openProject');
    case 'import': return t('chat.activity.import', { n });
    case 'brief': return t('chat.activity.brief');
    case 'undo': return t('chat.tool.undo');
    case 'export': return t('chat.tool.export');
    case 'frames': return t('chat.activity.frames', { n });
    case 'run': return row.feature && Object.hasOwn(features, row.feature) ? features[row.feature] : t('chat.activity.run');
    case 'apply': {
      const counts = new Map<string, number>();
      for (const op of row.ops ?? []) {
        const label = Object.hasOwn(OPS, op) ? t(OPS[op]!) : t('chat.tool.timeline');
        counts.set(label, (counts.get(label) ?? 0) + 1);
      }
      const items = [...counts].map(([op, n]) => n > 1 ? t('chat.tool.opCount', { op, n }) : op);
      if (row.cut) {
        const range = row.cut.map(fmtTime).join('–');
        items.push(row.ops?.filter(op => op === 'cut_range').length === 1 ? range : t('chat.activity.firstCut', { range }));
      }
      if (row.cues !== undefined) items.push(t('chat.activity.cues', { n: row.cues }));
      if (n > (row.ops?.length ?? 0)) items.push(t('chat.activity.total', { n }));
      return items.join(t('chat.tool.sep')) || t('chat.tool.timeline');
    }
    default: return t('chat.activity.other');
  }
}
