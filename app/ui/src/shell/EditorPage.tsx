import React from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { call, inTauri, on, type ProjectInfo } from '../api';
import { useApp } from '../App';
import { ChatPanel } from '../chat/ChatPanel';
import { EditorProvider, Player, Properties, Timeline, dropHitAt, dropMedia, dropTimeAt, useEd, useStore, type ClipRef, type EditorAction } from '../editor';
import type { LayoutKind } from '../editor/player/ViewerHeader';
import { editorTakesDrop } from '../editor/drop';
import { findClip } from '../editor/geom';
import { MaterialPanel, type PanelAsk } from '../material/MaterialPanel';
import type { PanelTab } from '../material/tabs';
import { ArrowLeftRight, Columns3, GalleryVerticalEnd, PanelRight, RotateCcw, Sparkles } from 'lucide-react';
import { Card, IconBtn, Menu, MenuItem } from '../ui/kit';
import { StudioBridge } from '../studio/Studio';
import { fitWorkspace, readWorkspace, saveWorkspace, type Workspace } from '../theme/workspace';
import { dropScale } from './interfaceZoom';
import { syncDraftTabs, useDraftStage } from './DraftTabs';
import { editorBackend } from './backend';
import { ExportDialog } from './ExportDialog';
import { isTextSource, mediaReveal, pinnedClip } from './panelState';
import { TopBar } from './TopBar';
import { t as tr, useT } from '../i18n/index.ts';

type Dimension = 'materialW' | 'propsW' | 'timelineH' | 'chatW';

function Splitter({ field, size, set, left, label }: {
  field: Dimension; size: { min: number; max: number; value: number }; set: (n: number) => void; left?: boolean; label: string;
}) {
  const t = useT();
  const horizontal = field === 'timelineH';
  const drag = React.useRef<{ origin: number; start: number; scale: number } | null>(null);
  const axis = (e: React.PointerEvent) => horizontal ? e.clientY : e.clientX;
  const { min, max, value } = size;
  const resize = (n: number) => set(Math.round(Math.max(min, Math.min(max, n))));
  const sign = left ? 1 : -1;
  return (
    <div role="separator" data-resize={field} aria-orientation={horizontal ? 'horizontal' : 'vertical'} aria-label={label}
      aria-valuemin={min} aria-valuemax={max} aria-valuenow={value} title={t('shell.workspace.drag', { label })} tabIndex={0}
      className={`yx-splitter ${horizontal ? 'inset-x-0 -top-2 h-3 cursor-row-resize' : 'inset-y-0 w-3 cursor-col-resize ' + (left ? '-right-2' : '-left-2')}`}
      onKeyDown={(e) => {
        const keys = horizontal ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight'];
        const index = keys.indexOf(e.key);
        if (index < 0 && !['Home', 'End', 'Enter'].includes(e.key)) return;
        e.preventDefault(); e.stopPropagation();
        if (e.key === 'Enter') set(0);
        else if (index < 0) resize(e.key === 'Home' ? min : max);
        else resize(value + (index ? 1 : -1) * sign * (e.shiftKey ? 48 : 12));
      }}
      onDoubleClick={() => set(0)}
      onPointerDown={(e) => {
        if (e.button !== 0 || !e.isPrimary) return;
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        drag.current = { origin: axis(e), start: value, scale: el.getBoundingClientRect().width / el.offsetWidth || 1 };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (d && e.currentTarget.hasPointerCapture(e.pointerId)) resize(d.start + sign * (axis(e) - d.origin) / d.scale);
      }}
      onLostPointerCapture={() => { drag.current = null; }} />
  );
}

export function EditorPage({ draftId, params }: { draftId: string; params: URLSearchParams }) {
  const { toast } = useApp();
  const t = useT();
  const [info, setInfo] = React.useState<ProjectInfo | null>(null);
  const [missing, setMissing] = React.useState('');
  const [appName, setAppName] = React.useState(t('home.product'));
  React.useEffect(() => { call('app_info').then((a) => setAppName(a.name), () => {}); }, []);
  React.useEffect(() => {
    let live = true;
    call('project_list', { editing: draftId, covers: false }).then((all) => {
      if (!live) return;
      const p = syncDraftTabs(all, draftId);
      if (p) setInfo(p); else setMissing(tr('editor.page.missing'));
    }, (e: { message: string }) => { if (live) setMissing(e.message); });
    return () => { live = false; };
  }, [draftId]);
  React.useEffect(() => {
    if (!info?.temporary) return;
    const saved = ({ id }: { id: string }) => {
      if (id === draftId) setInfo(old => old && { ...old, temporary: false });
    };
    const imported = on('media:imported', saved);
    const edited = on('project:changed', saved);
    return () => { imported(); edited(); };
  }, [draftId, info?.temporary]);
  React.useEffect(() => { if (info) document.title = `${info.name} - ${appName}`; }, [info?.name, appName]); // eslint-disable-line react-hooks/exhaustive-deps
  const backend = React.useMemo(() => (info ? editorBackend(draftId, info.dir) : null), [draftId, info?.dir]); // eslint-disable-line react-hooks/exhaustive-deps

  if (missing) return (
    <div className="grid h-full place-items-center bg-app text-muted">
      <div className="text-center">
        <p>{missing}</p>
        <a href="#/home" className="text-accent">{t('editor.page.home')}</a>
      </div>
    </div>
  );
  if (!info || !backend) return <div className="h-full bg-app" aria-busy="true" />;
  return (
    <EditorProvider backend={backend} onAction={(a) => window.dispatchEvent(new CustomEvent('yx-editor-action', { detail: a }))}>
      <StudioBridge draftId={draftId} />
      <Layout info={info} setInfo={setInfo} params={params} toast={toast} />
    </EditorProvider>
  );
}

function Layout({ info, setInfo, params, toast }: { info: ProjectInfo; setInfo: (p: ProjectInfo) => void; params: URLSearchParams; toast: (t: string, bad?: boolean) => void }) {
  const t = useT();
  const id = info.id;
  const reportStage = useDraftStage(id);
  const [exporting, setExporting] = React.useState(params.get('export') === '1');
  const [ask, setAsk] = React.useState<{ text: string; n: number } | null>(null);
  const [refer, setRefer] = React.useState<{ clips: ClipRef[]; n: number } | null>(null);
  const [want, setWant] = React.useState<PanelAsk | null>(null);
  const area = React.useRef<HTMLDivElement>(null);
  const [win, setWin] = React.useState(() => ({ w: innerWidth - 8, h: innerHeight - 48 }));
  React.useLayoutEffect(() => {
    const el = area.current!;
    const measure = () => setWin({ w: el.clientWidth, h: el.clientHeight });
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    measure();
    return () => observer.disconnect();
  }, []);
  const [saved, setPrefs] = React.useState(() => {
    const p = readWorkspace(localStorage, innerWidth);
    if (params.has('chat')) p.chat = params.get('chat') === '1';
    if (params.has('tab')) {
      p.media = true;
      const room = fitWorkspace(innerWidth - 8, innerHeight - 48, p);
      if (!room.canMedia) p.chat = false;
      if (!room.pair && p.props) p.props = null;
    }
    return p;
  });
  const change = React.useCallback((patch: Partial<Workspace>) => {
    setPrefs((p) => ({ ...p, ...patch }));
    saveWorkspace(localStorage, patch);
  }, []);
  const project = useEd((s) => s.project);
  const first = useEd((s) => s.selection[0]);
  const source = project && first ? findClip(project, first)?.clip.source.type : undefined;
  const liveTextId = isTextSource(source) ? first : undefined;
  const liveInspect = !!source && !liveTextId;
  let textId = liveTextId;
  let inspect = liveInspect;
  const liveClip = source ? first : undefined;
  let clip = liveClip;
  const [textPane, setTextPane] = React.useState<'media' | 'chat' | 'hidden'>('media');
  const [textEditing, setTextEditing] = React.useState(false);
  React.useLayoutEffect(() => setTextPane('media'), [liveTextId]);
  let prefs = inspect ? saved : { ...saved, media: textId ? textPane !== 'hidden' : saved.media, props: false };
  let fit = fitWorkspace(win.w, win.h, prefs);
  if (textId && textPane === 'media' && prefs.chat && !fit.canMedia) {
    prefs = { ...prefs, chat: false };
    fit = fitWorkspace(win.w, win.h, prefs);
  }
  const [held, setHeld] = React.useState<{ prefs: Workspace; fit: typeof fit; inspect: boolean; textId: string | undefined; clip: string | undefined } | null>(null);
  if (held) ({ prefs, fit, inspect, textId, clip } = held);
  const pin = pinnedClip(held && { clip, text: !!textId }, { clip: liveClip, text: !!liveTextId });
  const hold = React.useEffectEvent((target: Element) => {
    setHeld({ prefs, fit, inspect, textId, clip });
    if (target.closest('.ed-stage')) return 2;
    if (saved.viewerLayout === 'standard' || !target.closest('[data-clip-id][data-kind=compound]') ||
        target.closest('[data-edge], [data-trans], [data-kf], [data-volume-key]')) return 0;
    const next = fitWorkspace(win.w, win.h, saved);
    return fit.gridTemplate !== next.gridTemplate || prefs.chat !== saved.chat ? 4 : 0;
  });
  React.useLayoutEffect(() => {
    const el = area.current!;
    let down: PointerEvent | null = null;
    let clickThreshold = 0;
    let timer: number | undefined;
    const release = () => {
      window.clearTimeout(timer);
      down = null;
      setHeld(null);
    };
    const start = (e: PointerEvent) => {
      if (e.button !== 0 || (!e.isPrimary && e.pointerType === 'touch')) return;
      if (!(e.target instanceof Element) || !e.target.closest('.ed-stage-wrap, .ed-tl-scroll')) return release();
      window.clearTimeout(timer);
      down = e;
      clickThreshold = hold(e.target);
    };
    const end = (e: PointerEvent) => {
      if (!down || e.pointerId !== down.pointerId) return;
      if (e.type === 'pointerup' && Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < clickThreshold) {
        down = null;
        timer = window.setTimeout(release, 500);
      } else release();
    };
    const controller = new AbortController();
    const options = { capture: true, signal: controller.signal };
    el.addEventListener('pointerdown', start, options);
    window.addEventListener('pointerup', end, options);
    window.addEventListener('pointercancel', end, options);
    window.addEventListener('lostpointercapture', end, options);
    window.addEventListener('blur', release, { signal: controller.signal });
    window.addEventListener('dblclick', release, { signal: controller.signal });
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, []);
  const store = useStore();
  const openMedia = () => {
    const { project: now, selection } = store.state;
    const picked = now && selection[0] ? findClip(now, selection[0])?.clip.source.type : undefined;
    const patch = mediaReveal(isTextSource(picked), fit, prefs.props);
    if (patch === 'text-pane') return setTextPane('media');
    if (patch) change(patch);
  };
  const revealMedia = React.useEffectEvent(openMedia);
  React.useEffect(() => {
    const show = () => revealMedia();
    addEventListener('yx-open-tab', show);
    addEventListener('yx-locate-media', show);
    return () => {
      removeEventListener('yx-open-tab', show);
      removeEventListener('yx-locate-media', show);
    };
  }, []);
  React.useEffect(() => {
    if (!fit.showMedia) dispatchEvent(new Event('yx-material-hidden'));
  }, [fit.showMedia]);
  const openChat = (chat: boolean) => {
    if (liveTextId && textPane !== 'hidden') setTextPane(chat ? 'chat' : 'media');
    change({ chat });
  };
  const setProps = (props: boolean | null) => {
    if (liveTextId) {
      if (props === false) setTextPane('hidden');
      else dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
      return;
    }
    if (liveInspect) change({ props, ...(props && !fit.canProps && { chat: false }) });
  };
  const focus = useEd((s) => s.focus);
  React.useEffect(() => {
    if (!focus) return;
    if (!liveInspect) store.set({ focus: null });
    else if (!held && !fit.showProps) change({ props: true, ...(!fit.canProps && { chat: false }) });
  }, [focus, held, liveInspect, fit.showProps, fit.canProps, change, store]);
  const setKind = (viewerLayout: LayoutKind) => {
    if (viewerLayout !== 'standard' && !fit.showMedia && !fit.showProps) openMedia();
    change({ viewerLayout });
  };
  const askAi = React.useCallback((text: string) => setAsk((a) => ({ text, n: (a?.n ?? 0) + 1 })), []);

  React.useLayoutEffect(() => {
    const f = (e: Event) => {
      const a = (e as CustomEvent<EditorAction>).detail;
      if (a.kind === 'refer') { setRefer((r) => ({ clips: a.clips, n: (r?.n ?? 0) + 1 })); return; }
      if (a.kind === 'talk' || a.kind === 'captions') { revealMedia(); setWant({ tab: a.kind === 'talk' ? 'ai' : 'caption', n: Date.now() }); return; }
      if (a.kind === 'export') { setExporting(true); return; }
      const say: Partial<Record<EditorAction['kind'], string>> = { beats: tr('editor.page.askBeats'), tts: tr('editor.page.askTts') };
      if (say[a.kind]) askAi(say[a.kind]!);
      else if (a.kind !== 'crop') console.warn('[editor] unhandled action', a);
    };
    addEventListener('yx-editor-action', f);
    return () => removeEventListener('yx-editor-action', f);
  }, [askAi]);

  React.useEffect(() => on('menu', ({ action }) => {
    if (document.querySelector('[aria-modal=true], [data-testid=cover-designer]')) return;
    if (action === 'export') setExporting(true);
    if (action === 'import_media') void call('dialog_pick_media').then((paths) => {
      if (!paths.length) return [];
      revealMedia();
      return call('media_import', { id, paths });
    }).then(() => dispatchEvent(new Event('yx-media-changed')), (e: { message: string }) => toast(e.message, true));
  }), [id, toast]);

  React.useEffect(() => {
    if (!inTauri) return;
    let live = true;
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (!live || e.payload.type !== 'drop' || !e.payload.paths.length || !editorTakesDrop(document)) return;
      const k = dropScale(), x = e.payload.position.x / k, y = e.payload.position.y / k, at = dropTimeAt(store, x, y), spot = dropHitAt(store, x, y);
      const docs = at === null ? [] : e.payload.paths.filter((p) => /\.(pdf|pptx|ppsx|ppt|pps|key)$/i.test(p));
      const rest = e.payload.paths.filter((p) => !docs.includes(p));
      if (at === null) revealMedia();
      if (docs.length) void store.importDocs(docs, at!);
      if (rest.length) void call('media_import', { id, paths: rest }).then((got) => { if (!live) return; dispatchEvent(new Event('yx-media-changed')); if (got.length) toast(tr('editor.page.imported', { n: got.length })); if (at !== null && got.length) void dropMedia(store, got, x, y, spot ?? { at, hit: { track: null, band: 'body' } }); }, (err: { message: string }) => toast(err.message, true));
    });
    return () => { live = false; void un.then((f) => f()); };
  }, [id, toast, store]);

  const rename = async (name: string) => {
    try { setInfo(await call('project_rename', { id, name })); } catch (e) { toast((e as { message: string }).message, true); }
  };

  const workspace = (
    <Menu align="right" className="min-w-56" button={({ open, toggle, ref }) =>
      <IconBtn ref={ref} data-testid="workspace-menu" icon={Columns3} label={t('shell.workspace.title')} active={open} onClick={toggle} aria-haspopup="menu" aria-expanded={open} />}>
      {(close) => <>
        <MenuItem data-panel="media" icon={GalleryVerticalEnd} multiple checked={fit.showMedia}
          onClick={() => { close(); if (!fit.showMedia) openMedia(); else if (textId) setTextPane('hidden'); else change({ media: false }); }}>{t('editor.page.media')}</MenuItem>
        {inspect && <MenuItem data-panel="props" icon={PanelRight} multiple checked={fit.showProps}
          onClick={() => { close(); setProps(!fit.showProps); }}>{t('editor.page.props')}</MenuItem>}
        <MenuItem data-panel="chat" icon={Sparkles} multiple checked={prefs.chat}
          onClick={() => { close(); openChat(!prefs.chat); }}>{t('chat.panel.title')}</MenuItem>
        <div role="separator" className="my-1 border-t border-line" />
        <MenuItem data-testid="workspace-swap" icon={ArrowLeftRight} disabled={!fit.showMedia || !fit.showProps}
          title={t('shell.workspace.swapHint')} onClick={() => { close(); change({ swapped: !prefs.swapped }); }}>{t('shell.workspace.swap')}</MenuItem>
        <MenuItem data-testid="workspace-reset" icon={RotateCcw} onClick={() => {
          close();
          const defaults = readWorkspace(null, win.w + 8);
          setTextPane('media');
          change(defaults);
          toast(t('shell.workspace.resetDone'));
        }}>{t('shell.workspace.reset')}</MenuItem>
      </>}
    </Menu>
  );

  return (
    <div className="flex h-full flex-col">
      <TopBar id={id} name={info.name} temporary={info.temporary} onRename={(n) => void rename(n)} chatOpen={prefs.chat} onChat={() => openChat(!prefs.chat)}
        workspace={workspace} onExport={() => setExporting(true)} />
      <div ref={area} className="mx-1 mb-1 flex min-h-0 flex-1 gap-[var(--gap)]">
        <div className="ed-workspace" data-layout={fit.kind} style={{ gridTemplate: fit.gridTemplate }}>
          <div className="ed-workspace-media relative" style={{ display: fit.showMedia ? undefined : 'none' }}>
            <Card label={t('editor.page.media')}><div className="h-full"><MaterialPanel draftId={id} start={(params.get('tab') as PanelTab) || undefined} params={params} want={want} textId={textId} pin={pin} onTextEditing={setTextEditing} /></div></Card>
            <Splitter field="materialW" left={fit.mediaLeft} size={fit.media} set={(materialW) => change({ materialW })} label={t('editor.page.resizeMedia')} />
          </div>
          <div className="ed-workspace-stage">
            <Card label={t('editor.player.title')} className="flex-1" see><Player layout={{ kind: fit.kind, setKind, props: textId ? fit.showMedia && textEditing : fit.showProps, setProps }} onStageRect={reportStage} /></Card>
          </div>
          {fit.showProps && inspect && <div className="ed-workspace-props relative" style={{ width: 'auto' }}>
            <Card label={t('editor.page.props')}><Properties pin={pin} /></Card>
            <Splitter field="propsW" left={fit.propsLeft} size={fit.inspector} set={(propsW) => change({ propsW })} label={t('shell.workspace.resizeProps')} />
          </div>}
          <div className="ed-workspace-time relative">
            <Splitter field="timelineH" size={fit.timeline} set={(timelineH) => change({ timelineH })} label={t('editor.page.resizeTimeline')} />
            <Card label={t('editor.page.timeline')} className="flex-1"><div className="flex h-full flex-col"><Timeline /></div></Card>
          </div>
        </div>
        <div style={{ width: prefs.chat ? fit.chat.value : 44 }} className="relative flex shrink-0 flex-col">
          {prefs.chat && <Splitter field="chatW" size={fit.chat} set={(chatW) => change({ chatW })} label={t('editor.page.resizeChat')} />}
          <ChatPanel draftId={id} showActivity={params.get('activity') === '1'} open={prefs.chat} onOpen={openChat} ask={ask} refer={refer} />
        </div>
      </div>
      {exporting ? <ExportDialog info={info} onClose={() => setExporting(false)} /> : null}
    </div>
  );
}
