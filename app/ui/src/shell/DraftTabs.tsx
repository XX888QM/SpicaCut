import React from 'react';
import { X } from 'lucide-react';
import { call, type ProjectInfo } from '../api';
import { useApp } from '../App';
import { useEd, useStore } from '../editor';
import { findClip } from '../editor/geom';
import { activeTimeline } from '../editor/store';
import { useT } from '../i18n';
import { consumeSeek } from '../studio/tools';
import { stageRect } from './interfaceZoom';
import { previewAttach as attach } from './attachQueue';

type Position = { timeline: string | null; playhead: number; zoom: number; selection: string[]; left: number; top: number };
const tabs = new Map<string, { name: string; position?: Position }>();
let focusOnOpen: string | undefined;

export function syncDraftTabs(all: ProjectInfo[], current: string) {
  const byId = new Map(all.map((p) => [p.id, p]));
  for (const [id, tab] of tabs) {
    const p = byId.get(id);
    if (p) tab.name = p.name;
    else tabs.delete(id);
  }
  const p = byId.get(current);
  if (p && !tabs.has(current)) tabs.set(current, { name: p.name });
  return p;
}

export function useDraftStage(id: string) {
  const store = useStore();
  const ready = useEd((s) => !!s.project);
  const saved = React.useRef(tabs.get(id)?.position);
  const attached = React.useRef(false);
  const live = React.useRef(true);
  React.useLayoutEffect(() => {
    live.current = true;
    const tab = tabs.get(id);
    return () => {
      live.current = false;
      const { project, playhead, zoom, selection } = store.state;
      if (!tab || !project) return;
      const el = document.querySelector('.ed-tl-scroll');
      tab.position = { timeline: activeTimeline(project), playhead, zoom, selection, left: el?.scrollLeft ?? 0, top: el?.scrollTop ?? 0 };
    };
  }, [id, store]);
  const restorePlayhead = React.useCallback(() => {
    const project = store.state.project, p = saved.current;
    if (!live.current || attached.current || !project) return;
    attached.current = true;
    const at = consumeSeek(id) ?? (p && activeTimeline(project) === p.timeline ? p.playhead : undefined);
    if (at !== undefined) store.seek(at);
  }, [id, store]);

  React.useEffect(() => {
    const p = saved.current, project = store.state.project;
    if (!ready || !project) return;
    if (!store.backend.preview) restorePlayhead();
    if (!p || activeTimeline(project) !== p.timeline) return;
    store.set({ zoom: p.zoom, selection: p.selection.filter((clip) => findClip(project, clip)) });
    const frame = requestAnimationFrame(() => document.querySelector('.ed-tl-scroll')?.scrollTo(p.left, p.top));
    return () => cancelAnimationFrame(frame);
  }, [ready, store, restorePlayhead]);

  return (r: DOMRect) => {
    attach(() => call('preview_attach', { id, rect: stageRect(r) }).then(() => {
      if (store.backend.preview && r.width && r.height) restorePlayhead();
    }, () => {}));
  };
}

export function DraftTabs({ id, name }: { id: string; name: string }) {
  const t = useT();
  const { go } = useApp();
  const [ids, setIds] = React.useState(() => [...tabs.keys()]);
  const active = React.useRef<HTMLButtonElement>(null);
  React.useLayoutEffect(() => {
    active.current?.parentElement?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    if (focusOnOpen === id) active.current?.focus();
    focusOnOpen = undefined;
  }, [id, ids]);
  if (ids.length < 2) return null;

  const visit = (target: string, keyboard: boolean) => {
    if (target === id) { if (keyboard) active.current?.focus(); return; }
    if (keyboard) focusOnOpen = target;
    go(`#/edit/${target}`);
  };
  const close = (target: string, keyboard: boolean) => {
    const index = ids.indexOf(target);
    tabs.delete(target);
    const remaining = ids.filter((x) => x !== target);
    if (target === id) visit(remaining[Math.min(index, remaining.length - 1)]!, keyboard);
    else {
      if (keyboard) focusOnOpen = id;
      setIds(remaining);
    }
  };

  return (
    <nav aria-label={t('shell.tabs.open')} className="flex shrink-0 gap-1 overflow-x-auto bg-app px-1 py-1">
      {ids.map((key, i) => {
        const current = key === id;
        const title = current ? name : tabs.get(key)?.name;
        const label = t('shell.tabs.close', { name: title ?? '' });
        return (
          <div key={key} className={`flex h-7 shrink-0 items-center rounded-md pr-0.5 ${current ? 'bg-panel font-semibold text-accent' : 'text-muted hover:bg-hover hover:text-fg'}`}
            onKeyDown={(e) => {
              if (e.metaKey || e.altKey || e.ctrlKey || e.nativeEvent.isComposing) return;
              if (e.key === ' ') { e.stopPropagation(); return; }
              if (!['ArrowLeft', 'ArrowRight', 'Home', 'End', 'Delete', 'Backspace'].includes(e.key)) return;
              e.preventDefault();
              e.stopPropagation();
              if (e.key === 'Delete' || e.key === 'Backspace') { if (!e.repeat) close(key, true); return; }
              const next = e.key === 'Home' ? 0 : e.key === 'End' ? ids.length - 1 : (i + (e.key === 'ArrowLeft' ? -1 : 1) + ids.length) % ids.length;
              visit(ids[next]!, true);
            }}>
            <button type="button" data-draft-tab={key} ref={current ? active : undefined} aria-current={current ? 'page' : undefined}
              title={title} className="h-full max-w-48 truncate rounded-md px-2 text-body" onClick={(e) => visit(key, e.detail === 0)}>{title}</button>
            <button type="button" data-close-draft={key} aria-label={label} title={label} className="grid size-6 place-items-center rounded hover:bg-hover hover:text-fg"
              onClick={(e) => close(key, e.detail === 0)}><X size={14} aria-hidden /></button>
          </div>
        );
      })}
    </nav>
  );
}
