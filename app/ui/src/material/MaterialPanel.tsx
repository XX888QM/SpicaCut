import React from 'react';
import { ArrowDownUp, Captions, ChevronDown, Clapperboard, FileText, FolderInput, FolderSearch, Import, Layers, ListFilter, Search, X } from 'lucide-react';
import { call, on, toError, type Fav, type FavKind, type LibraryItem, type LibraryTab, type MediaItem, type MissingMedia } from '../api';
import { DocsImport } from './DocsImport';
import { useApp } from '../App';
import { opsToAdd } from '../lib/ops';
import { Properties, useEd, useStore } from '../editor';
import { findClip } from '../editor/geom';
import { followText, isTextSource, leaveText, pickTab, type TabNav } from '../shell/panelState';
import type { Project } from '../api';
import { openStudio } from '../studio/tools';
import { Btn, IconBtn, Menu, MenuItem } from '../ui/kit';
import { LibraryCard, MediaCard, MissingCard, type StarProp } from './Cards';
import { SavedClips, useSavedClips } from '../editor/timeline/SavedClips';
import { sourceOps } from './sourceRange';
import { MediaPreview } from './MediaPreview';
import { ShotPicker } from './ShotPicker';
import { filters, matchesFilter, type ShotFilter } from './shotPlan';
import { MusicBar } from './MusicBar';
import { AiMake, CaptionMake } from './AiMake';
import { handled, type TalkAsk } from '../talk/TalkPanel';
import { TemplateDialog } from './TemplateDialog';
import type { TemplateFill } from '../api';
import { libText, TABS, TAB_NAMES, type PanelTab } from './tabs';
import { useLang, useT, type Key } from '../i18n';

const LIB_TABS: LibraryTab[] = ['audio', 'text', 'sticker', 'effect', 'transition', 'filter', 'animation', 'template'];
const EMPTY_QUERY = { group: '', search: '' };
const KINDS: { id: string; name: Key }[] = [{ id: '', name: 'material.panel.all' }, { id: 'video', name: 'material.panel.kindVideo' }, { id: 'image', name: 'material.panel.kindImage' }, { id: 'audio', name: 'material.panel.kindAudio' }];
let tid = 0;

export interface PanelAsk extends TalkAsk { tab: 'ai' | 'caption' }

export function MaterialPanel({ draftId, start, params, want, textId, pin, onTextEditing }: {
  draftId: string; start?: PanelTab; params: URLSearchParams; want: PanelAsk | null; textId?: string; pin?: string | null; onTextEditing: (editing: boolean) => void;
}) {
  const { toast } = useApp();
  const t = useT();
  const { lang } = useLang();
  const [nav, setNav] = React.useState<TabNav>({ tab: start ?? 'media', back: null });
  const tab = nav.tab;
  const [lib, setLib] = React.useState<Partial<Record<LibraryTab, LibraryItem[]>>>({});
  const [media, setMedia] = React.useState<MediaItem[] | null>(null);
  const [mediaError, setMediaError] = React.useState('');
  const textPanel = !!textId && tab === 'text';
  const [query, setQuery] = React.useState(EMPTY_QUERY);
  const [textQuery, setTextQuery] = React.useState(EMPTY_QUERY);
  const { group, search } = textPanel ? textQuery : query;
  const updateQuery = textPanel ? setTextQuery : setQuery;
  const setGroup = (group: string) => updateQuery({ group, search });
  const setSearch = (search: string) => updateQuery({ group, search });
  const [filter, setFilter] = React.useState<ShotFilter>('all');
  const [picking, setPicking] = React.useState(false);
  const [templates, setTemplates] = React.useState(false);
  const [visited, setVisited] = React.useState({ ai: start === 'ai', caption: start === 'caption' });
  const reset = React.useCallback(() => { setQuery(EMPTY_QUERY); setFilter('all'); setPicking(false); setTemplates(false); }, []);
  const pick = React.useCallback((next: PanelTab) => {
    if (next === 'ai' || next === 'caption') setVisited(prev => prev[next] ? prev : { ...prev, [next]: true });
    setNav((old) => pickTab(old, next));
    if (next === 'text' && textPanel) { setTemplates(false); setTextQuery(EMPTY_QUERY); }
    else reset();
  }, [reset, textPanel]);
  const followSelection = React.useEffectEvent(() => {
    const next = textId ? followText(nav) : leaveText(nav);
    if (textId || next !== nav) { setTemplates(false); setTextQuery(EMPTY_QUERY); }
    setNav(next);
  });
  React.useLayoutEffect(() => followSelection(), [textId]);
  const openTab = React.useEffectEvent((next: PanelTab) => {
    const { project, selection } = store.state, first = selection[0];
    if (next === 'text' && project && first && isTextSource(findClip(project, first)?.clip.source.type)) {
      setNav(followText); setTemplates(false); setTextQuery(EMPTY_QUERY);
    } else pick(next);
  });
  React.useEffect(() => {
    const show = (event: Event) => openTab((event as CustomEvent<PanelTab>).detail);
    addEventListener('yx-open-tab', show);
    return () => removeEventListener('yx-open-tab', show);
  }, []);
  const strip = React.useRef<HTMLDivElement>(null);
  const [visibleTabs, setVisibleTabs] = React.useState(6);
  const [sortNew, setSortNew] = React.useState(true);
  const openRequested = React.useEffectEvent((request: PanelAsk) => pick(request.tab));
  React.useEffect(() => { if (want) openRequested(want); }, [want]);
  const store = useStore();
  const project = useEd((s) => s.project) as Project | null;

  const [lost, setLost] = React.useState<MissingMedia[]>([]);
  const loadSeq = React.useRef(0);
  const loadMedia = React.useCallback(() => {
    const seq = ++loadSeq.current;
    void call('media_missing', { id: draftId }).then((v) => {
      if (seq !== loadSeq.current) return;
      setLost(v);
      dispatchEvent(new CustomEvent('yx-missing-media', { detail: v.map((x) => x.path) }));
    }, () => {});
    return call('media_list', { id: draftId }).then((v) => {
      if (seq === loadSeq.current) { setMedia(v); setMediaError(''); }
    }, (e) => { if (seq === loadSeq.current) setMediaError(toError(e).message); });
  }, [draftId]);
  const relink = async () => {
    try {
      const folder = await call('dialog_pick_folder');
      if (!folder) return;
      const r = await call('media_relink', { id: draftId, folder });
      const still = r.still.length ? t('material.lost.still', { names: r.still.join(t('material.lost.sep')) }) : '';
      toast(r.found.length ? t('material.lost.found', { n: r.found.length, still }) : t('material.lost.none', { still }), !r.found.length || r.still.length > 0);
      void loadMedia();
    } catch (e) { toast(toError(e).message, true); }
  };
  React.useEffect(() => {
    void loadMedia();
    const refresh = () => void loadMedia();
    addEventListener('focus', refresh);
    return () => { ++loadSeq.current; removeEventListener('focus', refresh); };
  }, [loadMedia]);
  React.useEffect(() => {
    const locate = (event: Event) => {
      const path = (event as CustomEvent<string>).detail;
      pick('media');
      requestAnimationFrame(() => {
        const card = [...document.querySelectorAll<HTMLElement>('[data-media-path]')].find((x) => x.dataset.mediaPath === path);
        if (!card) { toast(t('material.panel.noMatch'), true); return; }
        card.scrollIntoView({ block: 'nearest' });
        card.focus();
      });
    };
    addEventListener('yx-locate-media', locate);
    return () => removeEventListener('yx-locate-media', locate);
  }, [toast, t, pick]);
  const [favs, setFavs] = React.useState<Fav[]>([]);
  React.useEffect(() => { call('fav_list').then(setFavs, () => {}); }, []);
  const favKey = (kind: FavKind, it: MediaItem | LibraryItem) => (kind === 'media' ? `media:${(it as MediaItem).path}` : `${kind}:${(it as LibraryItem).id}`);
  const starred = new Set(favs.map((f) => f.key));
  const setFav = (kind: FavKind, it: MediaItem | LibraryItem, on: boolean) => call('fav_set', { kind, item: it, on }).then((v) => { setFavs(v); toast(on ? t('material.panel.favSaved') : t('material.panel.favRemoved')); }, (e) => toast(toError(e).message, true));
  const star = (kind: FavKind, it: MediaItem | LibraryItem): StarProp => { const on = starred.has(favKey(kind, it)); return { on, toggle: () => void setFav(kind, it, !on) }; };
  React.useEffect(() => {
    LIB_TABS.forEach((t) => call('library_list', { tab: t }).then((v) => setLib((o) => ({ ...o, [t]: v })), () => setLib((o) => ({ ...o, [t]: [] }))));
  }, []);

  const tabs = TABS.filter((t) => ((textId || nav.back) && t.id === 'text') || !LIB_TABS.includes(t.id as LibraryTab) || (lib[t.id as LibraryTab]?.length ?? 1) > 0);
  const overflow = visibleTabs < tabs.length;
  React.useLayoutEffect(() => {
    const list = strip.current!;
    const panel = list.parentElement!;
    const measure = () => {
      const width = panel.clientWidth - 8;
      if (width <= 0) return;
      const step = lang === 'en' ? 94 : 48;
      setVisibleTabs(width + 2 >= tabs.length * step ? tabs.length : Math.max(1, Math.floor((width - 28 + 2) / step)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    return () => observer.disconnect();
  }, [lang, tabs.length]);
  React.useEffect(() => {
    if (!tabs.some(item => item.id === tab)) { pick('media'); return; }
    strip.current?.querySelector('[aria-selected=true]')?.scrollIntoView({ inline: 'nearest', block: 'nearest' });
  }, [tab, tabs.length, lang, visibleTabs, pick]);
  const used = new Set(project?.tracks.flatMap((t) => t.clips.map((c) => String(c.source.path ?? ''))));

  const [using, setUsing] = React.useState<LibraryItem | null>(null);
  const add = async (d: Parameters<typeof opsToAdd>[1], fill?: TemplateFill) => {
    const p = store.state.project as Project | null;
    if (!p) return;
    try { await store.apply(opsToAdd(p, d, store.state.playhead, () => `t_ui${Date.now().toString(36)}${++tid}`, fill) as never); } catch (e) { toast((e as { message: string }).message, true); }
  };
  const addRange = async (m: MediaItem, range: [number, number], overwrite: boolean) => {
    const p = store.state.project as Project | null;
    if (!p) return;
    try { await store.apply(sourceOps(p, m, range, store.state.playhead, overwrite, () => `t_ui${Date.now().toString(36)}${++tid}`) as never); }
    catch (e) { toast(toError(e).message, true); }
  };
  const importSubtitle = async () => {
    try {
      const path = await store.backend.pickFile?.(['srt', 'vtt']);
      if (!path) return;
      const result = await store.runFeature('yunxin.caption-import', { path }, t('editor.cap.importing'), 'caption-import');
      const message = store.state.notes['caption-import']?.lines.join(' ');
      if (message) toast(message, !result);
    } catch (e) { toast(toError(e).message, true); }
  };
  const [skipped, setSkipped] = React.useState<{ path: string; message: string }[]>([]);
  React.useEffect(() => on('media:skipped', (s) => { if (s.id === draftId && s.items.length) setSkipped(s.items); }), [draftId]);
  const importMedia = async () => {
    try {
      const paths = await call('dialog_pick_media');
      if (!paths.length) return;
      setSkipped([]);
      const got = await call('media_import', { id: draftId, paths });
      toast(got.length ? t('material.panel.imported', { n: got.length }) : t('material.panel.importNone'), !got.length);
      void loadMedia();
    } catch (e) { toast((e as { message: string }).message, true); }
  };
  const [previewing, setPreviewing] = React.useState<MediaItem | null>(null);
  const importFolder = async () => {
    try {
      const dir = await call('dialog_pick_folder', { media: true });
      if (!dir) return;
      setSkipped([]);
      const got = await call('media_import', { id: draftId, paths: [dir] });
      toast(got.length ? t('material.panel.imported', { n: got.length }) : t('material.panel.folderEmpty'), !got.length);
      void loadMedia();
    } catch (e) { toast((e as { message: string }).message, true); }
  };
  const [doc, setDoc] = React.useState<string | null>(null);
  const importDoc = async () => {
    try { const p = await call('dialog_pick_doc'); if (p) { setSkipped([]); setDoc(p); } } catch (e) { toast(toError(e).message, true); }
  };
  const removeMedia = async (m: MediaItem) => {
    try { await call('media_remove', { id: draftId, path: m.path }); toast(t('material.panel.removed', { name: m.name })); void loadMedia(); } catch (e) { toast((e as { message: string }).message, true); }
  };
  const picked = React.useRef(false);
  React.useEffect(() => {
    const id = params.get('pick'), it = lib.template?.find((x) => x.id === id || x.ref === id);
    if (!it || !project || picked.current) return;
    picked.current = true;
    setUsing(it);
  });
  React.useEffect(() => { const on = () => void loadMedia(); addEventListener('yx-media-changed', on); return () => removeEventListener('yx-media-changed', on); }, [loadMedia]);

  const isLib = LIB_TABS.includes(tab as LibraryTab);
  const items = isLib ? lib[tab as LibraryTab] ?? [] : [];
  const favKinds = [...new Set(favs.map((f) => f.kind))];
  const groups = isLib ? [{ id: '', name: t('material.panel.all') }, ...[...new Set(items.map((i) => i.group))].map((g) => ({ id: g, name: libText(items.find((i) => i.group === g)!, lang).group }))]
    : tab === 'media' ? KINDS.map((k) => ({ id: k.id, name: t(k.name) }))
      : tab === 'fav' && favs.length ? [{ id: '', name: t('material.panel.all') }, ...favKinds.map((k) => ({ id: k, name: t(TAB_NAMES[k]) }))] : [];
  const q = search.trim(), needle = q.toLowerCase();
  const hit = (it: { name: string; name_en?: string }) => !q || it.name.toLowerCase().includes(needle) || !!it.name_en?.toLowerCase().includes(needle);
  const savedClips = useSavedClips().filter((s) => !group && hit(s));
  const shownFav = favs.filter((f) => (!group || f.kind === group) && hit(f.item));
  const shownLib = items.filter((i) => (!group || i.group === group) && hit(i));
  const filtered = (media ?? []).filter(m => matchesFilter(m, filter, used));
  const shownMedia = filtered.filter((m) => (!group || m.kind === group) && hit(m)).sort((a, b) => (sortNew ? b.addedAt - a.addedAt : a.name.localeCompare(b.name, lang, { numeric: true })));

  const count = (kind: string) => filtered.filter(m => !kind || m.kind === kind).length;
  React.useLayoutEffect(() => onTextEditing(textPanel && !templates), [textPanel, templates, onTextEditing]);
  const showLibrary = tab !== 'ai' && tab !== 'caption' && (!textPanel || templates);
  return (
    <div className="@container relative flex h-full min-h-0 flex-col">
      <div ref={strip} role="tablist" aria-label={t('material.panel.tablist')} className={`yx-media-tabs shrink-0 items-stretch gap-0.5 overflow-x-auto border-b border-[var(--dock-line)] p-1 ${overflow ? 'mr-7' : ''}`}
        style={{ gridAutoColumns: `calc((100% - ${(visibleTabs - 1) * 2}px) / ${visibleTabs})` }}
        onKeyDown={(e) => {
          const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
          if (!step && e.key !== 'Home' && e.key !== 'End') return;
          e.preventDefault();
          const i = tabs.findIndex((t) => t.id === tab), next = tabs[e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : (i + step + tabs.length) % tabs.length]!;
          pick(next.id);
          (e.currentTarget.querySelector(`[data-tab="${next.id}"]`) as HTMLElement | null)?.focus();
        }}>
        {tabs.map(({ id, name, icon: Icon }) => (
          <button key={id} type="button" role="tab" data-tab={id} aria-selected={id === tab} tabIndex={id === tab ? 0 : -1} onClick={() => pick(id)}
            className={`flex min-w-0 flex-col items-center justify-center gap-0.5 rounded-md py-1 text-cap whitespace-nowrap ${id === tab ? 'bg-selected font-semibold text-accent' : 'text-muted hover:bg-hover hover:text-fg'}`}>
            <Icon size={16} strokeWidth={1.75} aria-hidden />{t(name)}
          </button>
        ))}
      </div>
      {overflow && <div className="absolute top-1 right-0 z-10 flex h-11 items-center bg-raised">
        <Menu align="right" button={({ open, toggle, ref }) => (
          <button ref={ref} type="button" aria-label={t('material.panel.moreTabs')} title={t('material.panel.moreTabs')} aria-haspopup="menu" aria-expanded={open} onClick={toggle} className="grid h-full w-7 place-items-center rounded-md text-muted hover:bg-hover hover:text-fg"><ChevronDown size={15} aria-hidden /></button>
        )}>
          {close => tabs.map(item => <MenuItem key={item.id} checked={item.id === tab} onClick={() => { pick(item.id); close(); }}>{t(item.name)}</MenuItem>)}
        </Menu>
      </div>}
      {textPanel && <Properties pin={pin} textLibrary={{ open: templates, available: items.length > 0, setOpen: setTemplates }} />}
      {visited.ai && <React.Activity mode={tab === 'ai' ? 'visible' : 'hidden'}>
        <AiMake draftId={draftId} start={params.get('make') === 'talk' ? 'talk' : 'auto'} kind={params.get('kind')} media={media ?? []} onMedia={() => void loadMedia()}
          talk={want?.tab === 'ai' && want.n !== handled.talk ? want : null} onCar={() => { const it = lib.template?.find((x) => x.ref === 'make:car'); if (it) setUsing(it); else toast(t('material.panel.carMissing'), true); }} />
      </React.Activity>}
      {visited.caption && <React.Activity mode={tab === 'caption' ? 'visible' : 'hidden'}>
        <CaptionMake ask={want?.tab === 'caption' ? want : null} />
      </React.Activity>}
      {showLibrary && <div className="flex min-h-0 flex-1" role={textPanel ? 'tabpanel' : undefined} aria-label={textPanel ? t('material.tab.template') : undefined}>
        {groups.length && tab !== 'media' ? (
          <div role="group" aria-label={t('material.panel.groups')} className="flex w-[clamp(84px,5.5vw,108px)] shrink-0 flex-col gap-1 overflow-y-auto border-r border-[var(--dock-line)] p-1.5">
            {groups.map((g) => (
              <button key={g.id || 'all'} type="button" aria-pressed={g.id === group} onClick={() => setGroup(g.id)}
                className={`min-h-7 shrink-0 rounded-md px-2 py-1 text-left text-cap leading-4 ${g.id === group ? 'bg-[var(--nav-selected)] font-semibold text-accent' : 'text-muted hover:bg-hover hover:text-fg'}`}>{g.name}</button>
            ))}
          </div>
        ) : null}
        <div className="flex min-w-0 flex-1 flex-col">
                  <div className="flex shrink-0 flex-wrap items-center gap-1 px-2 py-1.5">
                    {tab === 'media' ? <Btn tone="plain" className="h-8 px-2.5" onClick={() => void importMedia()}><Import size={14} aria-hidden />{t('material.panel.import')}</Btn> : null}
                    {tab === 'media' && <IconBtn icon={FolderInput} onClick={() => void importFolder()} label={t('material.panel.importFolderAria')} title={t('material.panel.importFolderTitle')} />}
                    {tab === 'media' && <IconBtn icon={FileText} onClick={() => void importDoc()} label={t('material.panel.importDocAria')} title={t('material.panel.importDocTitle')} />}
                    {tab === 'media' && store.backend.pickFile && store.backend.feature && <IconBtn icon={Captions} label={t('editor.cap.import')} onClick={() => void importSubtitle()} />}
                    <div className="flex min-w-0 flex-[1_1_94px] items-center gap-1">
                    <label className="flex h-8 min-w-0 flex-1 items-center gap-1.5 rounded-md bg-well px-2 text-muted focus-within:outline-2 focus-within:outline-accent">
                      <Search size={13} aria-hidden />
                      <input type="search" value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('material.panel.search')} aria-label={t('material.panel.searchIn', { name: t(TAB_NAMES[tab]) })}
                        className="min-w-0 flex-1 bg-transparent text-cap text-fg outline-none placeholder:text-muted" />
                    </label>
                    {tab === 'media' && <Menu align="right" button={({ open, toggle, ref }) => (
                      <button ref={ref} type="button" onClick={toggle} aria-label={t('material.shots.filter')} title={t('material.shots.filter')} aria-haspopup="menu" aria-expanded={open}
                        className={`grid size-7 place-items-center rounded-md hover:bg-hover ${filter === 'all' ? 'text-muted hover:text-fg' : 'bg-selected text-accent'}`}><ListFilter size={15} aria-hidden /></button>
                    )}>
                      {close => filters.map(key => <MenuItem key={key} checked={filter === key} onClick={() => { setFilter(key); close(); }}>
                        {t(`material.shots.${key}`)}
                      </MenuItem>)}
                    </Menu>}
                    {tab === 'media' ? (
                      <Menu align="right" button={({ open, toggle, ref }) => (
                        <button ref={ref} type="button" onClick={toggle} aria-label={t('material.panel.sort')} title={t('material.panel.sort')} aria-haspopup="menu" aria-expanded={open} className="grid size-7 place-items-center rounded-md text-muted hover:bg-hover hover:text-fg"><ArrowDownUp size={14} aria-hidden /></button>
                      )}>
                        {(close) => (
                          <>
                            <MenuItem checked={!picking && sortNew} onClick={() => { setPicking(false); setSortNew(true); close(); }}>{t('material.panel.sortNew')}</MenuItem>
                            <MenuItem checked={!picking && !sortNew} onClick={() => { setPicking(false); setSortNew(false); close(); }}>{t('material.panel.sortName')}</MenuItem>
                            <MenuItem checked={picking} onClick={() => { setPicking(true); close(); }}>{t('material.shots.quality')}</MenuItem>
                          </>
                        )}
                      </Menu>
                    ) : null}
                    </div>
                  </div>
                  {tab === 'media' && <div className="flex shrink-0 flex-wrap items-center gap-1 px-2 pb-1.5">
                    <div role="group" aria-label={t('material.panel.groups')} className="flex min-w-0 flex-wrap gap-0.5">
                      {groups.map(g => <button key={g.id} type="button" aria-pressed={g.id === group} onClick={() => setGroup(g.id)}
                        className="inline-flex h-7 items-center gap-1 rounded-md px-1.5 text-cap text-muted hover:bg-hover hover:text-fg aria-pressed:bg-selected aria-pressed:font-semibold aria-pressed:text-accent">
                        {g.name}<span className="hidden tabular-nums @[390px]:inline">{count(g.id)}</span>
                      </button>)}
                    </div>
                    <div className="ml-auto flex items-center gap-0.5">
                      <Btn tone="quiet" className="h-7 px-1.5 text-cap aria-pressed:bg-selected aria-pressed:text-accent" aria-pressed={picking} aria-label={t('material.shots.pick')} title={t('material.shots.hint')} onClick={() => setPicking(!picking)}><Clapperboard size={14} aria-hidden />{t('material.shots.pick')}</Btn>
                      <Btn tone="quiet" className="h-7 px-1.5 text-cap" title={t('material.panel.brollHint')} onClick={() => openStudio('broll', { draftId, store })}><Layers size={14} aria-hidden />{t('material.panel.broll')}</Btn>
                    </div>
                    {filter !== 'all' && <Btn tone="quiet" className="h-7 px-1.5 text-cap text-accent" onClick={() => setFilter('all')} aria-label={t('material.shots.clear', { name: t(`material.shots.${filter}`) })}>
                      {t(`material.shots.${filter}`)}<X size={13} aria-hidden />
                    </Btn>}
                  </div>}
                  {tab === 'audio' ? <MusicBar /> : null}
                  <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
                    {tab === 'media' && lost.length ? (
                      <div role="alert" data-testid="media-lost" className="mb-2 flex items-center gap-2 rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-2.5 py-2 text-cap text-warn">
                        <p className="m-0 min-w-0 flex-1" title={lost.map((x) => x.path).join('\n')}>{t('material.lost.title', { n: lost.length })}</p>
                        <Btn tone="plain" className="h-6 shrink-0 px-2 text-cap" onClick={() => void relink()}><FolderSearch size={13} aria-hidden />{t('material.lost.relink')}</Btn>
                      </div>
                    ) : null}
                    {tab === 'media' && skipped.length ? (
                      <div role="alert" data-testid="media-skipped" className="mb-2 rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-2.5 py-2 text-cap text-warn">
                        <div className="flex items-start gap-2">
                          <p className="m-0 flex-1 font-semibold">{t('material.panel.skipped', { n: skipped.length })}</p>
                          <button type="button" aria-label={t('material.panel.skippedOk')} onClick={() => setSkipped([])} className="grid size-5 shrink-0 place-items-center rounded hover:bg-hover"><X size={12} aria-hidden /></button>
                        </div>
                        <ul className="m-0 mt-1 list-disc pl-4">{skipped.map((x) => <li key={x.path}><span className="font-semibold">{x.path.split('/').pop()}</span>{t('material.panel.colon')}{x.message}</li>)}</ul>
                      </div>
                    ) : null}
                    {tab === 'media' && mediaError && <div role="alert" className="mb-2 flex items-center gap-2 text-cap text-err-text">
                      <span className="min-w-0 flex-1 break-words">{mediaError}</span>
                      <Btn onClick={() => void loadMedia()}>{t('common.retry')}</Btn>
                    </div>}
                    {tab === 'media' && !media && !mediaError && <p role="status" className="py-4 text-center text-muted">{t('common.loading')}</p>}
                    {tab === 'media' && media?.length && (group || filter !== 'all') && !shownMedia.length && !q ? (
                      <div className="grid justify-items-center gap-2 py-4 text-muted">
                        <span>{filter === 'all' ? t('material.panel.emptyKind', { kind: groups.find(g => g.id === group)?.name ?? '' }) : t('material.shots.noMatch')}</span>
                        <Btn onClick={reset}>{t('material.panel.showAll')}</Btn>
                      </div>
                    ) : null}
                    {tab === 'fav' && <SavedClips clips={savedClips} />}
                    {tab === 'fav' ? (
                      !favs.length && !savedClips.length && !q ? (
                        <p className="m-0 px-2 py-10 text-center text-muted">{t('material.panel.favEmpty')}</p>
                      ) : (group ? [group] : favKinds).map((k) => {
                        const list = shownFav.filter((f) => f.kind === k);
                        return list.length ? (
                          <section key={k} aria-label={t('material.panel.favSection', { name: t(TAB_NAMES[k as FavKind]) })} className="mb-3">
                            <h3 className="m-0 mb-1.5 text-cap font-semibold text-muted">{t(TAB_NAMES[k as FavKind])}</h3>
                            <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,clamp(100px,7.5vw,136px)),1fr))] gap-x-2 gap-y-2.5 p-0">
                              {list.map((f) => f.missing ? <MissingCard key={f.key} name={f.kind === 'media' ? f.item.name.replace(/\.[^./]{1,5}$/, '') : libText(f.item as LibraryItem, lang).name} onRemove={() => void setFav(f.kind, f.item, false)} />
                                : f.kind === 'media' ? <MediaCard key={f.key} m={f.item as MediaItem} used={used.has((f.item as MediaItem).path)} star={star('media', f.item)} onAdd={() => void add({ from: 'media', item: f.item as MediaItem })} onPreview={() => setPreviewing(f.item as MediaItem)} />
                                  : <LibraryCard key={f.key} it={f.item as LibraryItem} star={star(f.kind, f.item)} onAdd={() => { const it = f.item as LibraryItem; if (it.kind === 'template') setUsing(it); else void add({ from: 'library', item: it }); }} addLabel={f.kind === 'template' ? t('material.panel.useTemplate') : undefined} />)}
                            </ul>
                          </section>
                        ) : null;
                      })
                    ) : tab === 'media' && media && !media.length && !q ? (
                      <button type="button" onClick={() => void importMedia()} className="flex min-h-32 w-full flex-col py-4 items-center justify-center gap-2 rounded-lg border border-dashed border-line-strong text-muted hover:border-[color-mix(in_srgb,var(--text)_34%,transparent)] hover:text-fg">
                        <Import size={26} strokeWidth={1.4} aria-hidden />
                        <strong className="text-sub font-semibold text-fg">{t('material.panel.emptyTitle')}</strong>
                        <span>{t('material.panel.emptyHint')}</span>
                      </button>
                    ) : tab === 'media' && picking && project && shownMedia.length ? (
                      <ShotPicker key={draftId} draftId={draftId} items={shownMedia} stage={project.stage} used={used} />
                    ) : (
                      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(100%,clamp(100px,7.5vw,136px)),1fr))] gap-x-2 gap-y-2.5 p-0">
                        {tab === 'media'
                          ? shownMedia.map((m) => <MediaCard key={m.path} m={m} used={used.has(m.path)} star={star('media', m)} onAdd={() => void add({ from: 'media', item: m })} onPreview={() => setPreviewing(m)} onRemove={() => void removeMedia(m)} />)
                          : shownLib.map((it) => <LibraryCard key={it.id} it={it} star={star(it.kind, it)} onAdd={() => (it.kind === 'template' ? setUsing(it) : void add({ from: 'library', item: it }))} addLabel={it.kind === 'template' ? t('material.panel.useTemplate') : undefined} />)}
                      </ul>
                    )}
                    {q && !(tab === 'media' ? shownMedia : tab === 'fav' ? [...shownFav, ...savedClips] : shownLib).length ? <p className="py-10 text-center text-muted">{t('material.panel.notFound', { q })}</p> : null}
                  </div>
        </div>
      </div>}
      {doc ? <DocsImport draftId={draftId} path={doc} at={store.state.playhead} onClose={() => setDoc(null)}
        onDone={(got) => { if (got.missing?.length) setSkipped([{ path: doc, message: t('material.panel.docMissing', { list: got.missing.join(t('material.tpl.sep')) }) }]); setDoc(null); void loadMedia(); toast(t(got.clips.length ? 'material.panel.docDonePlaced' : 'material.panel.docDone', { n: got.items.length })); }} /> : null}
      {previewing ? <MediaPreview m={previewing} draftId={draftId} onMarked={(path, k) => setMedia((list) => list && list.map((x) => (x.path === path ? { ...x, markIn: k.from ?? undefined, markOut: k.to ?? undefined } : x)))} onClose={() => setPreviewing(null)} onInsert={(m, range, overwrite) => addRange(m, range, overwrite)} /> : null}
      {using ? <TemplateDialog it={using} draftId={draftId} media={media ?? []} videoSecs={(() => { const c = project?.tracks.find((t) => t.main)?.clips.find((x) => x.source.type === 'video'); return c ? (c.src_out - (c.src_in ?? 0)) / 1e6 : undefined; })()} onMedia={() => void loadMedia()} onClose={() => setUsing(null)}
        onUse={(fill) => { const it = using; setUsing(null); void add({ from: 'library', item: it }, fill); }} /> : null}
    </div>
  );
}
