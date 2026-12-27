import React from 'react';
import { ArrowDownUp, CheckSquare, ChevronLeft, Copy, Ellipsis, FolderInput, FolderPlus, FolderSearch, Folder as FolderIcon, History, PackageOpen, Package, Pencil, Pin, PinOff, Search, Trash2, Video, X, Upload } from 'lucide-react';
import { call, commandExists, toError, type Folder, type Folders, type ProjectInfo } from '../api';
import { DraftPoster } from './DraftPoster';
import { HistoryPanel } from '../shell/HistoryPanel';
import { useApp } from '../App';
import { useLang, useT, type Key } from '../i18n';
import { usDuration, when, type DraftSort } from '../lib/format';
import { openStudio } from '../studio/tools';
import { Btn, Dialog, IconBtn, Menu, MenuItem } from '../ui/kit';
import { OldDrafts } from './OldDrafts';
import { OpenPackDialog, PackDialog } from './Pack';
import { moveIds, readPins, toggleDraft, visibleDrafts } from './draftList';

const SORTS: { id: DraftSort; name: Key }[] = [
  { id: 'updated', name: 'home.sort.updated' },
  { id: 'created', name: 'home.sort.created' },
  { id: 'name', name: 'home.sort.name' },
];
const grid = 'm-0 grid list-none grid-cols-[repeat(auto-fill,minmax(clamp(172px,14vw,248px),1fr))] gap-x-4 gap-y-4 p-0';
const more = 'grid size-7 place-items-center rounded-md text-muted hover:bg-hover hover:text-fg aria-expanded:bg-hover aria-expanded:text-fg';

export function Drafts({ onImport }: { onImport: () => Promise<void> }) {
  const t = useT();
  const { lang } = useLang();
  const { toast } = useApp();
  const [list, setList] = React.useState<ProjectInfo[] | null>(null);
  const [fs, setFs] = React.useState<Folders>({ folders: [], placed: {} });
  const [pins, setPins] = React.useState(new Set<string>());
  const [error, setError] = React.useState('');
  const [inside, setInside] = React.useState<string | null>(null);
  const [search, setSearch] = React.useState('');
  const [sort, setSort] = React.useState<DraftSort>('updated');
  const [selected, setSelected] = React.useState<string[]>([]);
  const [removing, setRemoving] = React.useState<ProjectInfo[] | null>(null);
  const [moving, setMoving] = React.useState<ProjectInfo[] | null>(null);
  const [naming, setNaming] = React.useState<{ folder?: Folder } | null>(null);
  const [old, setOld] = React.useState(false);
  const [packing, setPacking] = React.useState<ProjectInfo | null>(null);
  const [recovering, setRecovering] = React.useState<ProjectInfo | null>(null);
  const [opening, setOpening] = React.useState(false);
  const [busy, setBusy] = React.useState(false);
  const [can, setCan] = React.useState({ old: false, copy: false, pack: false, folders: false, pins: false, recover: false });
  const anchor = React.useRef<string | undefined>(undefined);
  const input = React.useRef<HTMLInputElement>(null);
  const request = React.useRef(0);
  const q = search.trim();
  const { shown, counts, folders, here } = React.useMemo(() => visibleDrafts(list ?? [], fs, inside, q, sort, pins), [list, fs, inside, q, sort, pins, lang]);
  const visible = shown.map((d) => d.id);
  const checked = new Set(selected);
  const chosen = shown.filter((d) => checked.has(d.id));
  const chosenIds = chosen.map((d) => d.id);
  const all = chosen.length > 0 && chosen.length === shown.length;
  const clear = () => { anchor.current = undefined; setSelected([]); };
  const toggle = (id: string, shift: boolean) => {
    const start = shift ? anchor.current : undefined;
    const next = toggleDraft(visible, selected, id, start);
    anchor.current = next.length ? start ?? id : undefined;
    setSelected(next);
  };
  const load = React.useCallback(async () => {
    const current = ++request.current;
    try {
      const [projects, meta, settings] = await Promise.allSettled([call('project_list', { covers: false }), call('folder_list'), call('settings_get')]);
      if (request.current !== current) return;
      if (projects.status === 'rejected') throw projects.reason;
      const data = meta.status === 'fulfilled' ? meta.value : { folders: [], placed: {} };
      const warnings: string[] = [];
      if (meta.status === 'rejected' && !/folder_list.*not found/i.test(toError(meta.reason).message)) warnings.push(toError(meta.reason).message);
      if (settings.status === 'rejected') warnings.push(toError(settings.reason).message);
      setCan((c) => ({ ...c, folders: meta.status === 'fulfilled', pins: settings.status === 'fulfilled' }));
      setList(projects.value);
      setFs(data);
      setPins(readPins(settings.status === 'fulfilled' ? settings.value.ui.pinnedDrafts : undefined));
      setInside((id) => data.folders.some((f) => f.id === id) ? id : null);
      const live = new Set(projects.value.map((d) => d.id));
      setSelected((ids) => ids.filter((id) => live.has(id)));
      setError(warnings.join(' '));
    } catch (e) {
      if (request.current === current) { setError(toError(e).message); setList(null); clear(); }
    }
  }, []);
  React.useEffect(() => {
    void load();
    const refresh = () => { clear(); void load(); };
    addEventListener('yx-projects-changed', refresh);
    return () => { ++request.current; removeEventListener('yx-projects-changed', refresh); };
  }, [load]);
  React.useEffect(() => {
    void Promise.all([commandExists('old_drafts_list'), commandExists('project_duplicate'), commandExists('pack_plan'), commandExists('history_recover')])
      .then(([o, c, p, r]) => setCan((v) => ({ ...v, old: o, copy: c, pack: p, recover: r })));
  }, []);
  const [target, setTarget] = React.useState<string>();
  const badge = React.useRef<HTMLSpanElement>(null);
  const drag = React.useRef<{ x: number; y: number; id: string; moved: boolean } | null>(null);
  const preventOpen = React.useRef(false);
  const cancelDrag = () => {
    drag.current = null;
    if (badge.current) badge.current.hidden = true;
    setTarget(undefined);
  };
  React.useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (busy || document.querySelector('main[inert]') || e.defaultPrevented || e.isComposing || document.querySelector('[role=dialog],[role=menu]')) return;
      const key = e.key.toLowerCase();
      if ((e.target as HTMLElement)?.closest?.('input:not([type=checkbox]),textarea,select,[contenteditable]')) return;
      if ((e.metaKey || e.ctrlKey) && key === 'f') {
        e.preventDefault();
        clear();
        requestAnimationFrame(() => { input.current?.focus(); input.current?.select(); });
        return;
      }
      if ((e.metaKey || e.ctrlKey) && key === 'a' && shown.length) { e.preventDefault(); setSelected(visible); }
      if (key === 'escape') {
        if (drag.current) cancelDrag();
        else if (chosen.length) clear();
        else if (search) setSearch('');
        else setInside(null);
      }
    };
    addEventListener('keydown', keys);
    addEventListener('blur', cancelDrag);
    return () => { removeEventListener('keydown', keys); removeEventListener('blur', cancelDrag); };
  });

  const act = async (work: () => Promise<void>) => {
    if (busy) return false;
    setBusy(true);
    try { await work(); return true; }
    catch (e) { toast(toError(e).message, true); return false; }
    finally { setBusy(false); }
  };
  const pin = (id: string) => act(async () => {
    const next = new Set(pins);
    if (next.has(id)) next.delete(id); else next.add(id);
    await call('settings_set', { patch: { ui: { pinnedDrafts: [...next] } } });
    setPins(next);
  });
  const remove = (drafts: ProjectInfo[]) => act(async () => {
    setRemoving(null);
    const failed: string[] = [];
    let message = '';
    for (const d of drafts) {
      try { await call('project_delete', { id: d.id }); }
      catch (e) { failed.push(d.id); message = toError(e).message; }
    }
    clear();
    setSelected(failed);
    if (failed.length) toast(t('home.drafts.failedMany', { n: failed.length, message }), true);
    else toast(drafts.length === 1 ? t('home.drafts.trashed', { name: drafts[0]!.name }) : t('home.drafts.trashedMany', { n: drafts.length }));
    await load();
  });
  const duplicate = (d: ProjectInfo) => act(async () => {
    const c = await call('project_duplicate', { id: d.id });
    toast(t('home.drafts.copied', { name: c.name }));
    await load();
  });
  const rename = (d: ProjectInfo, name: string) => {
    if (!name.trim() || name.trim() === d.name) return;
    void act(async () => { await call('project_rename', { id: d.id, name: name.trim() }); await load(); });
  };
  const move = (ids: string[], folder: string | null) => act(async () => {
    const changed = moveIds(ids, fs, folder);
    if (!changed.length) return;
    setFs(await call('folder_move', { ids: changed, folder }));
    toast(t('home.drafts.moved', { n: changed.length, folder: folder ? folders.get(folder)!.name : t('home.drafts.title') }));
    clear();
    setMoving(null);
  });
  const folderAt = (e: React.PointerEvent) => document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-folder-id]')?.dataset.folderId;
  const dragTargets = !here && !q && fs.folders.length > 0;
  const moveSelection = moving?.map((d) => d.id) ?? [];
  const from = new Set(moveSelection.map((id) => folders.get(fs.placed[id] ?? '')?.id ?? null));

  return (
    <section aria-labelledby="drafts-title" aria-busy={busy || (!list && !error)} className="mt-3">
      <div className="sticky top-0 z-20 mb-3 flex flex-wrap items-center gap-1 bg-page py-2">
        <h2 id="drafts-title" className="m-0 mr-auto flex min-w-0 items-center gap-1 text-sub font-semibold">
          {q ? t('home.drafts.results', { n: shown.length }) : here ? <>
            <IconBtn icon={ChevronLeft} label={t('home.drafts.backToLocal')} onClick={() => { clear(); setInside(null); }} />
            <span className="max-w-[22vw] truncate" title={here.name}>{here.name}</span>
            <span className="text-cap font-normal text-muted">{shown.length}</span>
          </> : list ? t('home.drafts.titleCount', { n: list.length }) : t('home.drafts.title')}
        </h2>
        {chosen.length ? <>
          <Btn tone="quiet" disabled={busy} onClick={() => { openStudio('jobs', { draftIds: chosenIds }); clear(); }}><Upload size={15} aria-hidden />{t('home.drafts.export')}</Btn>
          {can.folders && <Btn tone="quiet" disabled={busy} onClick={() => setMoving(chosen)}><FolderInput size={15} aria-hidden />{t('home.drafts.moveTo')}</Btn>}
          <Btn tone="danger" disabled={busy} onClick={() => setRemoving(chosen)}><Trash2 size={14} aria-hidden />{t('home.drafts.deleteSelected', { n: chosen.length })}</Btn>
          <Btn onClick={clear} disabled={busy}>{t('common.cancel')}</Btn>
        </> : <>
          <div className="flex h-8 w-[clamp(176px,18vw,280px)] items-center gap-2 rounded-md border border-line bg-well px-2 text-muted focus-within:border-accent">
            <Search size={14} aria-hidden />
            <input ref={input} type="search" value={search} onChange={(e) => { clear(); setSearch(e.target.value); }} placeholder={t('home.drafts.search')} aria-label={t('home.drafts.search')}
              onKeyDown={(e) => { if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); setSearch(''); e.currentTarget.blur(); } }}
              className="min-w-0 flex-1 appearance-none bg-transparent text-body text-fg outline-none placeholder:text-muted" />
            {search && <button type="button" title={t('home.drafts.clearSearch')} aria-label={t('home.drafts.clearSearch')} className="grid size-6 place-items-center rounded hover:bg-hover hover:text-fg" onClick={() => { setSearch(''); input.current?.focus(); }}><X size={14} aria-hidden /></button>}
          </div>
          {can.folders && !here && !q && <Btn tone="quiet" title={t('home.drafts.newFolder')} disabled={busy || !list} onClick={() => setNaming({})}>
            <FolderPlus size={16} aria-hidden /><span className="max-[1000px]:sr-only">{t('home.drafts.newFolder')}</span>
          </Btn>}
          {can.pack && <IconBtn icon={PackageOpen} label={t('home.drafts.openPack')} onClick={() => setOpening(true)} />}
          {can.old && <IconBtn icon={History} label={t('home.drafts.openOld')} onClick={() => setOld(true)} />}
          <Menu align="right" button={({ open, toggle, ref }) => (
            <button ref={ref} type="button" onClick={toggle} aria-haspopup="menu" aria-expanded={open} className="flex h-8 items-center gap-1.5 rounded-md px-2 text-body text-muted hover:bg-hover hover:text-fg">
              <ArrowDownUp size={15} aria-hidden />{t(SORTS.find((s) => s.id === sort)!.name)}
            </button>
          )}>
            {(close) => SORTS.map((s) => <MenuItem key={s.id} checked={s.id === sort} onClick={() => { setSort(s.id); close(); }}>{t(s.name)}</MenuItem>)}
          </Menu>
        </>}
        {shown.length > 0 && <IconBtn icon={CheckSquare} label={t(all ? 'home.drafts.deselectAll' : 'home.drafts.selectAll')} active={all} disabled={busy} onClick={() => all ? clear() : setSelected(visible)} />}
      </div>
      {error ? <div role="alert" className="flex flex-wrap items-center gap-3 py-6 text-err-text"><span className="break-all">{error}</span><Btn onClick={() => void load()}>{t('common.retry')}</Btn></div>
        : !list ? <p role="status" className="text-muted">{t('common.loading')}</p> : null}
      {list && dragTargets && (
        <ul inert={busy} aria-label={t('home.drafts.folders')} className={`${grid} mb-5`}>
          {fs.folders.map((f) => <FolderRow key={f.id} folder={f} count={counts.get(f.id) ?? 0} active={target === f.id} onOpen={() => { clear(); setInside(f.id); }}
            onRename={() => setNaming({ folder: f })} onDelete={() => void act(async () => {
              setFs(await call('folder_delete', { folder: f.id }));
              toast(t('home.drafts.folderDeleted', { name: f.name }));
            })} />)}
        </ul>
      )}
      <span ref={badge} hidden className="pointer-events-none fixed z-40 rounded-md border border-line-strong bg-overlay px-2 py-1 text-cap text-fg" />
      {list && !shown.length ? (
        <div className={`flex flex-col items-center gap-3 py-14 text-center text-muted ${list.length || q || here ? 'mx-auto max-w-md' : 'rounded-xl border border-dashed border-line-strong bg-well'}`}>
          {q ? <Search size={26} aria-hidden /> : <Video size={28} strokeWidth={1.5} aria-hidden />}
          <p className="m-0 break-all">{q ? t('home.drafts.noMatch', { q }) : here ? t('home.drafts.folderEmpty') : list.length ? t('home.drafts.allInFolders') : t('home.drafts.empty')}</p>
          {q ? <Btn onClick={() => setSearch('')}>{t('home.drafts.clearSearch')}</Btn> : here ? <Btn onClick={() => setInside(null)}>{t('home.drafts.backToLocal')}</Btn>
            : !list.length && <Btn disabled={busy} onClick={() => void act(onImport)}><FolderInput size={16} aria-hidden />{t('home.drafts.import')}</Btn>}
        </div>
      ) : list && (
        <ul aria-label={t('home.drafts.list')} className={grid} inert={busy}
          onPointerDown={(e) => {
            preventOpen.current = false;
            const item = (e.target as Element).closest<HTMLElement>('[data-draft-hit]');
            const id = item?.dataset.draftHit;
            if (e.button !== 0 || !dragTargets || !item || !id) return;
            if (e.isTrusted) item.setPointerCapture(e.pointerId);
            drag.current = { id, x: e.clientX, y: e.clientY, moved: false };
          }}
          onPointerMove={(e) => {
            const d = drag.current;
            if (!d || (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 6)) return;
            d.moved = true;
            preventOpen.current = true;
            if (badge.current) {
              const node = badge.current;
              node.hidden = false;
              node.textContent = t('home.drafts.moveMany', { n: checked.has(d.id) ? chosenIds.length : 1 });
              node.style.left = Math.min(e.clientX + 12, innerWidth - node.offsetWidth - 8) + 'px';
              node.style.top = Math.min(e.clientY + 10, innerHeight - node.offsetHeight - 8) + 'px';
            }
            const main = e.currentTarget.closest('main');
            if (main && e.clientY < main.getBoundingClientRect().top + 64) main.scrollBy(0, -24);
            setTarget(folderAt(e));
          }}
          onPointerUp={(e) => {
            const d = drag.current;
            cancelDrag();
            if (!d?.moved) return;
            const folder = folderAt(e);
            if (folder && folders.has(folder)) void move(checked.has(d.id) ? chosenIds : [d.id], folder);
          }}
          onPointerCancel={cancelDrag} onLostPointerCapture={cancelDrag}
          onClickCapture={(e) => {
            if (preventOpen.current && e.detail) { e.preventDefault(); e.stopPropagation(); }
            preventOpen.current = false;
          }}>
          {shown.map((d) => <DraftCard key={d.id} d={d} selected={checked.has(d.id)} selecting={!!chosen.length}
            folder={q ? folders.get(fs.placed[d.id] ?? '') : undefined} pinned={pins.has(d.id)} onPin={can.pins ? () => void pin(d.id) : undefined}
            toggle={(shift) => toggle(d.id, shift)} onRemove={() => setRemoving([d])} onDuplicate={can.copy ? () => void duplicate(d) : undefined}
            onRecover={can.recover ? () => setRecovering(d) : undefined}
            onRename={(n) => rename(d, n)} onMove={can.folders ? () => setMoving([d]) : undefined} onPack={can.pack ? () => setPacking(d) : undefined} />)}
        </ul>
      )}
      {removing && (
        <Dialog title={t('home.drafts.deleteTitle')} onClose={() => setRemoving(null)} className="w-[380px]">
          <p className="m-0 break-all p-4 text-muted">{removing.length === 1 ? t('home.drafts.deleteBody', { name: removing[0]!.name }) : t('home.drafts.deleteMany', { n: removing.length })}</p>
          {removing.length > 1 && <ul className="mx-4 mb-4 max-h-44 list-none overflow-y-auto bg-well p-2">{removing.map((d) => <li key={d.id} className="break-all py-0.5">{d.name}</li>)}</ul>}
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn data-autofocus onClick={() => setRemoving(null)}>{t('home.drafts.cancel')}</Btn>
            <Btn tone="danger" onClick={() => void remove(removing)}>{t('home.drafts.delete')}</Btn>
          </div>
        </Dialog>
      )}
      {moving && !naming && (
        <Dialog title={t('home.drafts.moveMany', { n: moving.length })} onClose={() => { if (!busy) setMoving(null); }} className="w-[380px]">
          <div className="flex min-h-0 flex-col gap-1 overflow-y-auto p-3">
            {moving.length === 1 && <span className="break-all px-2 py-1 text-muted">{moving[0]!.name}</span>}
            {[null, ...fs.folders].filter((f) => from.size > 1 || !from.has(f?.id ?? null)).map((f) => (
              <Btn key={f?.id ?? 'top'} tone="quiet" disabled={busy} className="shrink-0 justify-start" onClick={() => void move(moveSelection, f?.id ?? null)}>
                {f ? <FolderIcon size={15} aria-hidden /> : <FolderInput size={15} aria-hidden />}<span className="truncate">{f?.name ?? t('home.drafts.topLevel')}</span>
              </Btn>
            ))}
            <Btn className="shrink-0" disabled={busy} onClick={() => setNaming({})}><FolderPlus size={15} aria-hidden />{t('home.drafts.newFolder')}</Btn>
          </div>
        </Dialog>
      )}
      {naming && <FolderName folder={naming.folder} busy={busy} onClose={() => setNaming(null)}
        onSave={(name) => act(async () => {
          const next = naming.folder ? await call('folder_rename', { folder: naming.folder.id, name }) : await call('folder_create', { name });
          setFs(next);
        })} />}
      {old && <OldDrafts onClose={() => setOld(false)} onImported={() => void load()} />}
      {packing && <PackDialog d={packing} onClose={() => setPacking(null)} />}
      {recovering && <HistoryPanel id={recovering.id} onClose={() => setRecovering(null)} onRecovered={() => {
        clear();
        setInside(null);
        setSearch('');
        void load();
      }} />}
      {opening && <OpenPackDialog onClose={() => setOpening(false)} onOpened={() => void load()} />}
    </section>
  );
}

function FolderRow({ folder, count, active, onOpen, onRename, onDelete }: {
  folder: Folder; count: number; active: boolean; onOpen: () => void; onRename: () => void; onDelete: () => void;
}) {
  const t = useT();
  const row = React.useRef<HTMLLIElement>(null);
  const label = t('home.drafts.folderMore', { name: folder.name });
  return (
    <li ref={row} data-folder-id={folder.id} className={`flex h-10 items-center gap-1 rounded-md border pr-1 pl-3 ${active ? 'border-accent bg-selected' : 'border-line bg-raised hover:bg-overlay'}`}>
      <button type="button" onClick={onOpen} aria-label={t('home.drafts.openFolder', { name: folder.name })} title={folder.name} className="flex min-w-0 flex-1 items-center gap-2 self-stretch text-left">
        <FolderIcon size={17} strokeWidth={1.75} aria-hidden className="shrink-0 text-muted" />
        <span className="flex-1 truncate">{folder.name}</span><span className="text-cap text-muted tabular-nums">{count}</span>
      </button>
      <Menu contextTarget={row} align="right" button={({ open, toggle, ref }) => (
        <button ref={ref} type="button" onClick={toggle} aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} className={more}><Ellipsis size={16} aria-hidden /></button>
      )}>
        {(close) => <>
          <MenuItem icon={Pencil} onClick={() => { close(); onRename(); }}>{t('home.drafts.rename')}</MenuItem>
          <MenuItem icon={Trash2} danger onClick={() => { close(); onDelete(); }}>{t('home.drafts.deleteFolder')}</MenuItem>
        </>}
      </Menu>
    </li>
  );
}

function FolderName({ folder, busy, onClose, onSave }: { folder?: Folder; busy: boolean; onClose: () => void; onSave: (name: string) => Promise<boolean> }) {
  const t = useT();
  const [name, setName] = React.useState(folder?.name ?? '');
  const save = async () => { if (name.trim() && (await onSave(name.trim()))) onClose(); };
  return (
    <Dialog title={folder ? t('home.drafts.renameFolder') : t('home.drafts.newFolder')} onClose={() => { if (!busy) onClose(); }} className="w-[380px]">
      <form className="flex flex-col gap-3 p-4" onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <input data-autofocus value={name} onChange={(e) => setName(e.target.value)} maxLength={40} placeholder={t('home.drafts.folderPlaceholder')} aria-label={t('home.drafts.folderName')}
          className="h-8 rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none placeholder:text-muted focus:border-accent" />
        <div className="flex justify-end gap-2">
          <Btn disabled={busy} onClick={onClose}>{t('home.drafts.cancel')}</Btn>
          <Btn tone="primary" type="submit" disabled={busy || !name.trim()}>{folder ? t('home.drafts.renamed') : t('home.drafts.created')}</Btn>
        </div>
      </form>
    </Dialog>
  );
}

function DraftCard({ d, folder, pinned, onPin, selecting, selected, toggle, onRemove, onDuplicate, onRecover, onRename, onMove, onPack }: {
  d: ProjectInfo; folder?: Folder; pinned: boolean; onPin?: () => void; selecting: boolean; selected: boolean;
  toggle: (shift: boolean) => void; onRemove: () => void; onDuplicate?: () => void; onRecover?: () => void; onRename: (name: string) => void; onMove?: () => void; onPack?: () => void;
}) {
  const t = useT();
  const { toast } = useApp();
  const [editing, setEditing] = React.useState(false);
  const card = React.useRef<HTMLLIElement>(null);
  const label = t('home.drafts.more', { name: d.name });
  const select = t('home.drafts.select', { name: d.name });
  const body = (
    <>
      <span className={`relative block aspect-video overflow-hidden rounded-md bg-raised transition-colors group-hover:bg-overlay ${selected ? 'outline-2 outline-offset-1 outline-accent' : ''}`}>
        <DraftPoster key={d.modifiedAt} draft={d} />
        {pinned && <span title={t('home.drafts.pinned')} className="absolute top-1.5 right-1.5 rounded bg-scrim/65 p-1 text-on-scrim"><Pin size={13} aria-hidden /></span>}
        {!!d.duration && <span className="absolute right-1.5 bottom-1.5 rounded bg-scrim/65 px-1.5 text-cap text-on-scrim tabular-nums">{usDuration(d.duration)}</span>}
      </span>
      <span className="mt-1.5 block truncate pr-8 font-medium" title={d.name}>{d.name}</span>
      <span className="flex items-center gap-1.5 text-cap text-muted">
        <span className="shrink-0">{when(d.modifiedAt)}</span>
        {!folder && !!d.duration && d.width && d.height ? <span className="truncate tabular-nums">{d.width} × {d.height}</span> : null}
        {folder && <><FolderIcon size={12} aria-hidden className="shrink-0" /><span className="truncate" title={folder.name}>{folder.name}</span></>}
      </span>
    </>
  );
  return (
    <li ref={card} data-draft-id={d.id} className="group relative min-w-0">
      <input type="checkbox" aria-label={select} title={t('home.drafts.howSelect')} checked={selected}
        onChange={(e) => toggle((e.nativeEvent as MouseEvent).shiftKey)}
        className={`absolute top-2 left-2 z-10 size-4 cursor-pointer accent-[var(--accent)] ${selecting ? '' : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100'}`} />
      {selecting ? (
        <button type="button" data-draft-hit={d.id} className="block w-full rounded-md text-left" aria-label={select} aria-pressed={selected} onClick={(e) => toggle(e.shiftKey)}>{body}</button>
      ) : (
        <a href={`#/edit/${d.id}`} draggable={false} data-draft-hit={d.id} aria-label={t('home.drafts.open', { name: d.name })} className="block rounded-md text-fg no-underline"
          onClick={(e) => { if (e.metaKey || e.ctrlKey || e.shiftKey) { e.preventDefault(); toggle(e.shiftKey); } }}>{body}</a>
      )}
      {editing && <input autoFocus defaultValue={d.name} aria-label={t('home.drafts.nameField')} maxLength={60}
        onFocus={(e) => e.currentTarget.select()}
        onBlur={(e) => { setEditing(false); onRename(e.target.value); }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === 'Enter') e.currentTarget.blur();
          if (e.key === 'Escape') { e.currentTarget.value = d.name; e.currentTarget.blur(); }
        }}
        className="absolute bottom-4 left-0 h-6 w-[calc(100%-2rem)] min-w-0 rounded bg-well px-1.5 text-body text-fg outline-1 outline-accent" />}
      <div className="absolute right-0 bottom-3">
        <Menu contextTarget={card} align="right" button={({ open, toggle, ref }) => (
          <button ref={ref} type="button" onClick={toggle} aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} className={more}><Ellipsis size={16} aria-hidden /></button>
        )}>
          {(close) => <>
            <MenuItem icon={Pencil} onClick={() => { close(); setEditing(true); }}>{t('home.drafts.rename')}</MenuItem>
            {onPin && <MenuItem icon={pinned ? PinOff : Pin} onClick={() => { close(); onPin(); }}>{t(pinned ? 'home.drafts.unpin' : 'home.drafts.pin')}</MenuItem>}
            {onDuplicate && <MenuItem icon={Copy} onClick={() => { close(); onDuplicate(); }}>{t('home.drafts.duplicate')}</MenuItem>}
            {onRecover && <MenuItem icon={History} onClick={() => { close(); onRecover(); }}>{t('home.drafts.recover')}</MenuItem>}
            {onMove && <MenuItem icon={FolderInput} onClick={() => { close(); onMove(); }}>{t('home.drafts.moveTo')}</MenuItem>}
            <MenuItem icon={FolderSearch} onClick={() => { close(); void call('app_reveal', { path: d.dir }).catch((e) => toast(toError(e).message, true)); }}>{t('home.pack.reveal')}</MenuItem>
            {onPack && <MenuItem icon={Package} onClick={() => { close(); onPack(); }}>{t('home.drafts.pack')}</MenuItem>}
            <MenuItem icon={Trash2} danger onClick={() => { close(); onRemove(); }}>{t('home.drafts.delete')}</MenuItem>
          </>}
        </Menu>
      </div>
    </li>
  );
}
