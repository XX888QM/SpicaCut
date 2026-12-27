import * as React from 'react';
import { Floating } from './Floating';
import { Bot, ChevronRight, Ellipsis, Plus } from 'lucide-react';
import { findClip } from '../geom';
import { activeTimeline, useEd, useStore } from '../store';
import type { Project, Timeline, Track } from '../types';
import { t, useT } from '../../i18n/index.ts';

export const TL_DRAG = 'application/x-yunxin-timeline';
const MAX = 20;
let dragged: string | null = null;
export const draggedTab = () => dragged;

const listOf = (p: Project): Timeline[] => (p.timelines?.length ? p.timelines : [{ id: '', name: t('editor.tabs.default') }]);
const newId = () => `tl${Date.now().toString(36)}`;

const tracksOf = (p: Project, id: string): Track[] | null => {
  const t = p.timelines?.find((x) => x.id === id);
  return t ? (t.body ? t.body.tracks : p.tracks) : null;
};
function reaches(p: Project, tracks: Track[], target: string, seen: Set<string>): boolean {
  return tracks.some((t) => t.clips.some((c) => {
    if (c.timeline === target) return true;
    if (c.timeline) return !seen.has(c.timeline) && !!seen.add(c.timeline) && reaches(p, tracksOf(p, c.timeline) ?? [], target, seen);
    return c.source.type === 'compound' && reaches(p, c.source.tracks, target, seen);
  }));
}
export function whyNotNest(p: Project, id: string): string | null {
  const me = activeTimeline(p), it = p.timelines?.find((t) => t.id === id);
  if (!it || !me) return t('editor.tabs.notFound');
  if (id === me) return t('editor.tabs.notSelf');
  if (reaches(p, it.body?.tracks ?? [], me, new Set())) return t('editor.tabs.loop', { name: it.name });
  if (!(it.body?.tracks ?? []).some((t) => t.clips.length)) return t('editor.tabs.empty', { name: it.name });
  return null;
}

export function TimelinePlus() {
  const store = useStore();
  const t = useT();
  const [open, setOpen] = React.useState<HTMLButtonElement | null>(null);
  const full = useEd((s) => (s.project?.timelines?.length ?? 1) >= MAX);
  const go = (op: 'add_timeline' | 'duplicate_timeline') => { setOpen(null); void store.apply([{ op, id: newId() }]); };
  return (
    <div className="ed-pop-wrap">
      <button type="button" className="ed-tb-btn" aria-label={t('editor.tabs.new')} title={full ? t('editor.tabs.max', { n: MAX }) : t('editor.tabs.new')} disabled={full}
        aria-haspopup="menu" aria-expanded={!!open} onClick={(e) => setOpen(open ? null : e.currentTarget)} data-testid="tl-new"><Plus size={16} strokeWidth={1.75} /></button>
      {open && (
        <Floating at={open} onClose={() => setOpen(null)} data-testid="tl-new-menu">
          <button role="menuitem" type="button" onClick={() => go('add_timeline')}>{t('editor.tabs.newBlank')}</button>
          <button role="menuitem" type="button" onClick={() => go('duplicate_timeline')}>{t('editor.tabs.duplicateCurrent')}</button>
        </Floating>
      )}
    </div>
  );
}

type Menu = { id: string; x: number; y: number };

export function useCompoundPath() {
  const store = useStore();
  const project = useEd((s) => s.project);
  const [path, setPath] = React.useState<string[]>([]);
  const busy = React.useRef(false);
  const current = activeTimeline(project);
  const valid = !!project && current === path.at(-1) && path.every((id, i) =>
    id === current || tracksOf(project, id)?.some((tr) => tr.clips.some((c) => c.timeline === path[i + 1])));
  React.useEffect(() => {
    if (path.length && !valid) setPath((prev) => prev === path ? [] : prev);
  }, [valid, path]);

  const enter = async (clipId: string) => {
    const p = store.state.project;
    if (!p || busy.current || store.state.live) return;
    const hit = findClip(p, clipId);
    if (!hit || hit.clip.source.type !== 'compound') return;
    const { clip, track } = hit;
    const me = activeTimeline(p);
    const to = clip.timeline ?? newId();
    if (clip.timeline) {
      const body = tracksOf(p, to);
      if (!me || !body) return store.say(t('editor.tabs.notFound'));
      if (to === me || reaches(p, body, me, new Set())) return store.say(t('editor.tabs.notSelf'));
    } else {
      if (track.locked) return store.say(t('editor.store.locked'));
      if ((p.timelines?.length ?? 1) >= MAX) return store.say(t('editor.tabs.max', { n: MAX }));
    }
    busy.current = true;
    try {
      await store.apply([clip.timeline ? { op: 'switch_timeline', timeline: to } : { op: 'open_compound', clip: clip.id, id: to }]);
      const after = store.state.project;
      if (!after || activeTimeline(after) !== to) return;
      const parent = me ?? after.timelines?.find((x) => x.body?.tracks.some((tr) => tr.clips.some((c) => c.id === clip.id && c.timeline === to)))?.id;
      if (parent) setPath([...(valid && me === current ? path : [parent]), to]);
    } finally { busy.current = false; }
  };
  const back = async (id: string) => {
    if (!valid || busy.current || store.state.live || project !== store.state.project || !path.includes(id) || current === id) return;
    busy.current = true;
    try {
      await store.apply([{ op: 'switch_timeline', timeline: id }]);
      if (activeTimeline(store.state.project) === id) setPath(path.slice(0, path.indexOf(id) + 1));
    } finally { busy.current = false; }
  };
  return { enter, back, path: valid ? path : [] };
}

export function TimelineTabs({ navigation }: { navigation: ReturnType<typeof useCompoundPath> }) {
  const store = useStore();
  const t = useT();
  const project = useEd((s) => s.project);
  const [renaming, setRenaming] = React.useState<string | null>(null);
  const [menu, setMenu] = React.useState<Menu | null>(null);
  const [asking, setAsking] = React.useState<Menu | null>(null);
  const [dragging, setDragging] = React.useState<string | null>(null);
  const [dropAt, setDropAt] = React.useState<number | null>(null);
  const row = React.useRef<HTMLDivElement>(null);
  const crumbs = React.useRef<HTMLElement>(null);
  React.useLayoutEffect(() => {
    if (crumbs.current) crumbs.current.scrollLeft = crumbs.current.scrollWidth;
  }, [navigation.path.length]);
  if (!project || (project.timelines?.length ?? 0) < 2) return null;
  const list = listOf(project), me = activeTimeline(project);
  const active = list.find((x) => x.id === me);
  const apply = store.apply;
  const rename = (tl: Timeline, name: string) => {
    setRenaming(null);
    const clean = name.trim();
    if (clean && clean !== tl.name) void apply([{ op: 'rename_timeline', timeline: tl.id, name: clean.slice(0, 40) }]);
  };
  const placeAt = (x: number) => {
    const boxes = [...(row.current?.querySelectorAll<HTMLElement>('[data-tl-tab]') ?? [])].map((el) => el.getBoundingClientRect());
    const at = boxes.findIndex((b) => x < b.left + b.width / 2);
    return at < 0 ? boxes.length : at;
  };
  const reorder = (id: string, at: number) => {
    const from = list.findIndex((x) => x.id === id);
    const to = Math.max(0, Math.min(list.length - 1, at - (from < at ? 1 : 0)));
    if (from >= 0 && to !== from) void apply([{ op: 'move_timeline', timeline: id, to }]);
  };
  const nest = (id: string) => {
    const why = whyNotNest(project, id);
    if (why) return store.say(why);
    void apply([{ op: 'nest_timeline', timeline: id, at: store.state.playhead }]);
  };
  const m = menu && list.find((x) => x.id === menu.id);
  const gone = asking && list.find((x) => x.id === asking.id);
  return (
    <div className="ed-tabs-row">
      {navigation.path.length > 1 && <nav ref={crumbs} className="ed-tl-aim" data-testid="compound-path" aria-label={t('editor.tabs.path')}
        style={{ maxWidth: '40%', overflowX: 'auto', scrollbarWidth: 'none' }}>
        {navigation.path.map((id) => {
          const name = list.find((x) => x.id === id)!.name;
          return id === me ? <span key={id} aria-current="page">{name}</span> : <React.Fragment key={id}>
            <button type="button" title={t('editor.tabs.return', { name })} aria-label={t('editor.tabs.return', { name })}
              style={{ flex: 'none', maxWidth: 144, overflow: 'hidden', textOverflow: 'ellipsis', height: '100%' }}
              data-return-to={id} onClick={() => void navigation.back(id)}>{name}</button>
            <ChevronRight size={13} aria-hidden style={{ flexShrink: 0 }} />
          </React.Fragment>;
        })}
      </nav>}
      <div role="tablist" aria-label={t('editor.tabs.list')} className="ed-tl-tabs" ref={row} data-testid="tl-tabs"
        onDragOver={(e) => { if (!dragging) return; e.preventDefault(); e.dataTransfer.dropEffect = 'move'; const at = placeAt(e.clientX); if (at !== dropAt) setDropAt(at); }}
        onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropAt(null); }}
        onDrop={(e) => { if (!dragging || dropAt === null) return; e.preventDefault(); reorder(dragging, dropAt); setDragging(null); setDropAt(null); }}>
        {list.map((tl, i) => {
          const on = tl.id === me;
          return (
            <div key={tl.id} className="ed-tl-tab" data-tl-tab={tl.id} data-on={on ? '' : undefined} data-drop={dropAt === i ? '' : undefined} data-dragging={dragging === tl.id ? '' : undefined}
              draggable={renaming !== tl.id}
              onDragStart={(e) => { dragged = tl.id; setDragging(tl.id); e.dataTransfer.effectAllowed = 'copyMove'; e.dataTransfer.setData(TL_DRAG, tl.id); }}
              onDragEnd={() => { dragged = null; setDragging(null); setDropAt(null); }}
              onContextMenu={(e) => { e.preventDefault(); setMenu({ id: tl.id, x: e.clientX, y: e.clientY }); }}>
              {renaming === tl.id ? (
                <input autoFocus defaultValue={tl.name} maxLength={40} aria-label={t('editor.tabs.name')} className="ed-tl-tab-name" data-testid="tl-rename"
                  onFocus={(e) => e.currentTarget.select()} onBlur={(e) => rename(tl, e.currentTarget.value)}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (e.key === 'Enter' && !e.nativeEvent.isComposing) e.currentTarget.blur();
                    else if (e.key === 'Escape') setRenaming(null);
                  }} />
              ) : (
                <button type="button" role="tab" aria-selected={on} title={t(on ? 'editor.tabs.tipOn' : 'editor.tabs.tipOff', { name: tl.name })}
                  onClick={(e) => { if (!on && e.detail < 2) void apply([{ op: 'switch_timeline', timeline: tl.id }]); }} onDoubleClick={() => setRenaming(tl.id)}>
                  <span>{tl.name}</span><span aria-hidden className="ed-tl-tab-bold">{tl.name}</span>
                </button>
              )}
              <button type="button" className="ed-tl-tab-more" aria-label={t('editor.tabs.menuOf', { name: tl.name })} aria-haspopup="menu" data-testid="tl-tab-menu"
                onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); setMenu({ id: tl.id, x: r.left, y: r.bottom + 4 }); }}><Ellipsis size={14} /></button>
            </div>
          );
        })}
        {dropAt === list.length && <i className="ed-tl-tab-end" aria-hidden />}
      </div>
      {active && <span className="ed-tl-aim" style={{ maxWidth: '35%' }} title={t('editor.tabs.aimTip')}>
        <Bot size={13} strokeWidth={1.75} style={{ flexShrink: 0 }} />
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{t('editor.tabs.aim', { name: active.name })}</span>
      </span>}
      {m && menu && (
        <Pop at={menu} label={t('editor.tl.quoted', { name: m.name })} onClose={() => setMenu(null)} testid="tl-menu">
          <button role="menuitem" type="button" disabled={list.length >= MAX} onClick={() => { setMenu(null); void apply([{ op: 'add_timeline', id: newId() }]); }}>{t('editor.tabs.new')}</button>
          <button role="menuitem" type="button" onClick={() => { setMenu(null); setRenaming(m.id); }}>{t('common.rename')}</button>
          <button role="menuitem" type="button" disabled={list.length >= MAX} onClick={() => { setMenu(null); void apply([{ op: 'duplicate_timeline', timeline: m.id, id: newId() }]); }}>{t('editor.tabs.duplicate')}</button>
          <button role="menuitem" type="button" disabled={!!whyNotNest(project, m.id)} title={whyNotNest(project, m.id) ?? t('editor.tabs.nestTip')}
            onClick={() => { setMenu(null); nest(m.id); }}>{t('editor.tabs.nest')}</button>
          <button role="menuitem" type="button" className="ed-danger" onClick={() => { setMenu(null); setAsking(menu); }}>{t('common.delete')}</button>
        </Pop>
      )}
      {gone && asking && (
        <Pop at={asking} label={t('editor.tabs.deleteOf', { name: gone.name })} onClose={() => setAsking(null)} testid="tl-delete" box>
          <b>{t('editor.tabs.deleteAsk', { name: gone.name })}</b>
          <p>{t('editor.tabs.deleteAbout')}</p>
          <div className="ed-coverbox-row">
            <button type="button" onClick={() => setAsking(null)}>{t('common.cancel')}</button>
            <button type="button" className="ed-coverbox-go ed-danger-go" data-testid="tl-delete-go" onClick={() => {
              setAsking(null);
              if (list.length < 2) return store.say(t('editor.tabs.lastOne'));
              void apply([{ op: 'remove_timeline', timeline: gone.id }]);
            }}>{t('common.delete')}</button>
          </div>
        </Pop>
      )}
    </div>
  );
}

function Pop({ at, label, onClose, children, testid, box }: { at: Menu; label: string; onClose: () => void; children: React.ReactNode; testid: string; box?: boolean }) {
  return (
    <Floating at={at} onClose={onClose} className={box ? 'ed-coverbox ed-tl-ask' : ''} role={box ? 'alertdialog' : 'menu'} aria-label={label} data-testid={testid}>
      {children}
    </Floating>
  );
}
