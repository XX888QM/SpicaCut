import React from 'react';
import { CircleAlert, CircleCheck, Loader2, LocateFixed, Undo2 } from 'lucide-react';
import { call, on } from '../api';
import { useApp } from '../App';
import { useEd, useStore } from '../editor/store';
import { findClip } from '../editor/geom';
import { useT } from '../i18n';
import { Btn } from '../ui/kit';
import { activityRows, activityTitle, archiveEdits, mergeActivity, recordEdit, type Activity, type FeedAction } from './activityLog';

const Feed = React.createContext<{ actions: FeedAction[]; edits: Activity[]; failed: boolean; retry: () => void }>({
  actions: [], edits: [], failed: false, retry: () => {},
});

export function ActivityProvider({ project, children }: { project?: string; children: React.ReactNode }) {
  const [actions, setActions] = React.useState<FeedAction[]>([]);
  const [edits, setEdits] = React.useState<Activity[]>([]);
  React.useLayoutEffect(() => {
    setEdits(archiveEdits);
    setActions(old => old.map(row => ({ ...row, archived: true })));
  }, [project]);
  const [failed, setFailed] = React.useState(false);
  const [attempt, retry] = React.useReducer(n => n + 1, 0);
  React.useEffect(() => {
    let live = true;
    const changed = on('project:changed', change => {
      const at = Date.now();
      setEdits(old => recordEdit(old, change, at));
    });
    const activity = on('mcp:activity', event => setActions(old => mergeActivity(old, [event])));
    Promise.all([changed.ready, activity.ready]).then(async () => {
      if (!live) return;
      const recent = await call('mcp_activity');
      if (live) {
        setActions(old => mergeActivity(old, recent.map(row => ({ ...row, archived: true }))));
        setFailed(false);
      }
    }).catch(() => { if (live) setFailed(true); });
    return () => { live = false; changed(); activity(); };
  }, [attempt]);
  return <Feed.Provider value={{ actions, edits, failed, retry }}>{children}</Feed.Provider>;
}

export function useActivity(project: string) {
  const { actions, edits, failed, retry } = React.useContext(Feed);
  const rows = React.useMemo(() => activityRows(project, actions, edits), [project, actions, edits]);
  return { rows, failed, retry };
}

function EditActions({ row, busy }: { row: Activity; busy: boolean }) {
  const t = useT();
  const store = useStore();
  const { toast } = useApp();
  const blocked = useEd(s => !!s.live || !!s.running);
  const project = useEd(s => s.project);
  const clip = row.clip && project ? findClip(project, row.clip)?.clip : undefined;
  const [pending, setPending] = React.useState(false);
  const locate = () => {
    if (!clip || project !== store.state.project) return;
    store.pause();
    store.select(clip.id);
    store.seek(clip.start);
    const scroll = document.querySelector('.ed-tl-scroll');
    if (scroll) scroll.scrollLeft = Math.max(0, clip.start / 1e6 * store.state.zoom - 48);
    requestAnimationFrame(() => document.querySelector(`[data-clip-id="${CSS.escape(clip.id)}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' }));
  };
  const undo = async () => {
    if (!row.undoable || row.revision === undefined || pending) return;
    setPending(true);
    const result = await store.undoChecked(row.revision);
    setPending(false);
    if (result === 'undone') toast(t('chat.activity.undone'));
    if (result === 'stale') toast(t('chat.activity.stale'), true);
    if (result === 'failed') toast(t('chat.activity.undoFailed'), true);
  };
  if (!row.undoable && !clip) return null;
  return <div className="mt-1.5 flex flex-wrap gap-1">
    {clip && <Btn data-testid="activity-locate" disabled={blocked || pending} className="h-7 px-2 text-cap" onClick={locate}>
      <LocateFixed size={13} aria-hidden />{t('chat.activity.locate')}
    </Btn>}
    {row.undoable && <Btn data-testid="activity-undo" disabled={blocked || busy || pending} className="h-7 px-2 text-cap" onClick={() => void undo()}>
      <Undo2 size={13} aria-hidden />{t('chat.activity.undo')}
    </Btn>}
  </div>;
}

export function ActivityList({ feed, busy, features }: {
  feed: ReturnType<typeof useActivity>; busy: boolean; features: Record<string, string>;
}) {
  const t = useT();
  return <>
    <div className="min-h-0 flex-1 overflow-y-auto px-3" aria-live="polite">
      {feed.failed && <div role="alert" className="mt-3 flex items-center gap-2 text-cap text-err-text">
        <span>{t('chat.activity.error')}</span><Btn onClick={feed.retry}>{t('chat.panel.reconnect')}</Btn>
      </div>}
      {!feed.rows.length && !feed.failed && <div className="flex min-h-full flex-col justify-center py-5">
        <h3 className="m-0 text-sub font-semibold">{t('chat.activity.empty')}</h3>
        <p className="mt-2 mb-0 text-body leading-relaxed text-muted">{t('chat.activity.hint')}</p>
      </div>}
      <ol data-testid="activity-list" className="m-0 list-none divide-y divide-line p-0">
        {feed.rows.map(row => <li key={row.id} data-source={row.source} data-revision={row.revision} data-mcp-action={row.source !== 'ai' ? row.action : undefined} data-state={row.state}
          className="flex items-start gap-2 py-3">
          {row.state === 'running' ? <Loader2 size={15} aria-hidden className="mt-0.5 shrink-0 text-accent motion-safe:animate-spin" />
            : row.state === 'failed' || row.unsaved ? <CircleAlert size={15} aria-hidden className="mt-0.5 shrink-0 text-err" />
              : <CircleCheck size={15} aria-hidden className="mt-0.5 shrink-0 text-ok" />}
          <div className="min-w-0 flex-1">
            <p className="m-0 text-body font-medium [overflow-wrap:anywhere]">{activityTitle(row, features)}</p>
            <div className="mt-1 flex flex-wrap items-center gap-x-2 text-cap text-muted">
              <span>{t(row.source === 'ai' ? 'chat.start' : row.source === 'mep' ? 'chat.file.title' : 'chat.activity.external')}</span>
              <span className={row.unsaved || row.state === 'failed' ? 'text-err-text' : row.state === 'running' ? 'text-accent' : ''}>
                {row.unsaved ? t('chat.activity.unsaved') : t(`chat.activity.${row.state}`)}
              </span>
              <time className="ml-auto tabular-nums">{new Date(row.at).toLocaleTimeString('en-GB')}</time>
            </div>
            {(row.clip || row.undoable) && <EditActions row={row} busy={busy || feed.failed} />}
          </div>
        </li>)}
      </ol>
    </div>
  </>;
}
