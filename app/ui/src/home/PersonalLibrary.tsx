import React from 'react';
import { FileVideo, FolderPlus, Plus, RefreshCw, Star, Unlink } from 'lucide-react';
import { useApp } from '../App';
import { call, toError, type ProjectInfo, type ShelfEntry } from '../api';
import { useT } from '../i18n';
import { bytes } from '../lib/format';
import { Btn, Dialog, IconBtn, Segmented } from '../ui/kit';
import { MaterialShelf } from './MaterialShelf';

type Detail = { tags: string; collection: string; note: string; stars: number };
type Links = { paths: string[]; folders: string[]; dates: Record<string, number>; details: Record<string, Detail> };
const initial: Links = { paths: [], folders: [], dates: {}, details: {} };
const field = 'h-8 min-w-0 rounded-md border border-line bg-well px-2 text-body text-fg';
const views = ['all', 'recent', 'unused', 'duplicates'] as const;

export function PersonalLibrary({ creating, onCreate }: { creating: boolean; onCreate: (path: string) => void }) {
  const t = useT();
  const { toast } = useApp();
  const [builtin, setBuiltin] = React.useState(false);
  const [links, setLinks] = React.useState<Links>();
  const [drafts, setDrafts] = React.useState<ProjectInfo[]>([]);
  const [entries, setEntries] = React.useState<ShelfEntry[]>();
  const [warnings, setWarnings] = React.useState<string[]>([]);
  const [selected, setSelected] = React.useState<ShelfEntry>();
  const [view, setView] = React.useState<typeof views[number]>('all');
  const [draft, setDraft] = React.useState('');
  const [search, setSearch] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [reload, setReload] = React.useState(0);
  const [error, setError] = React.useState('');
  const fail = React.useCallback((e: unknown) => toast(toError(e).message, true), [toast]);
  React.useEffect(() => {
    let live = true;
    setError('');
    setLinks(undefined);
    setEntries(undefined);
    setWarnings([]);
    const load = async () => {
      const [settings, list] = await Promise.all([call('settings_get'), call('project_list', { covers: false })]);
      if (!live) return;
      setDrafts(list);
      setDraft((id) => list.some((d) => d.id === id) ? id : '');
      setLinks({ ...initial, ...(settings.ui.mediaShelf as Partial<Links> | undefined) });
    };
    void load().catch((e) => { if (live) setError(toError(e).message); });
    const refresh = () => setReload((v) => v + 1);
    addEventListener('yx-projects-changed', refresh);
    return () => { live = false; removeEventListener('yx-projects-changed', refresh); };
  }, [reload]);
  const duplicates = view === 'duplicates';
  React.useEffect(() => {
    if (!links) return;
    let live = true;
    setEntries(undefined);
    setWarnings([]);
    setError('');
    void call('media_shelf', { paths: links.paths, folders: links.folders, duplicates }).then((r) => {
      if (live) { setEntries(r.entries); setWarnings(r.warnings); }
    }, (e) => { if (live) setError(toError(e).message); });
    return () => { live = false; };
  }, [links, duplicates]);
  const save = async (next: Links) => {
    setBusy(true);
    try {
      await call('settings_set', { patch: { ui: { mediaShelf: next } } });
      setLinks(next);
      if (selected) { toast(t('home.library.saved')); setSelected(undefined); }
    } catch (e) { fail(e); }
    finally { setBusy(false); }
  };
  const link = async (folder: boolean) => {
    if (!links || busy) return;
    setBusy(true);
    try {
      const added = folder ? [await call('dialog_pick_folder', { media: true })].filter((x): x is string => !!x) : await call('dialog_pick_media');
      if (!added.length) return;
      const key = folder ? 'folders' : 'paths';
      await save({ ...links, [key]: [...new Set([...links[key], ...added])], dates: { ...links.dates, ...Object.fromEntries(added.map((p) => [p, Date.now()])) } });
    } catch (e) { fail(e); }
    finally { setBusy(false); }
  };
  const added = (e: ShelfEntry) => Math.max(e.addedAt, links?.dates[e.path] ?? 0, ...(links?.folders ?? []).filter((p) => e.path.startsWith(p + '/')).map((p) => links?.dates[p] ?? 0));
  const shown = entries?.filter((e) => {
    const meta = links?.details[e.path];
    return (!draft || e.drafts.includes(draft)) && (view === 'all' || (view === 'recent' && added(e) >= Date.now() - 7 * 86400000) || (view === 'unused' && !e.usedBy.length) || (view === 'duplicates' && e.duplicate))
      && [e.name, meta?.tags, meta?.collection, meta?.note].join(' ').toLowerCase().includes(search.trim().toLowerCase());
  }).sort((a, b) => added(b) - added(a));
  const filtered = view !== 'all' || draft || search.trim();
  return (
    <>
      <div className="mb-4 flex flex-wrap items-center gap-2 border-b border-line pb-3">
        <h1 id="my-library-title" className="m-0 mr-2 text-title font-semibold">{t('home.nav.library')}</h1>
        <Segmented value={builtin ? 'builtin' : 'personal'} label={t('home.library.collections')} onChange={(v) => setBuiltin(v === 'builtin')}
          options={[{ value: 'personal', label: t('home.library.personal') }, { value: 'builtin', label: t('home.library.builtin') }]} />
        {!builtin && <div className="ml-auto flex items-center gap-2">
          <Btn tone="primary" disabled={!links || busy} onClick={() => void link(false)}><Plus size={14} aria-hidden />{t('home.library.add')}</Btn>
          <Btn disabled={!links || busy} onClick={() => void link(true)}><FolderPlus size={14} aria-hidden />{t('home.library.link')}</Btn>
          <IconBtn disabled={busy} onClick={() => setReload((x) => x + 1)} icon={RefreshCw} label={t('home.library.refresh')} />
        </div>}
      </div>
      {builtin ? <MaterialShelf tabs={['audio', 'text', 'sticker', 'effect', 'transition', 'filter']} title={t('home.library.builtin')} hint={t('home.library.hint')} /> : (
        <section aria-labelledby="my-library-title">
          {links?.folders.map((folder) => <div key={folder} className="mb-2 flex items-center gap-2 text-cap text-muted">
            <span className="truncate" title={folder}>{folder}</span>
            <IconBtn icon={Unlink} size={14} disabled={busy} label={t('home.library.unlink', { folder })} onClick={() => void save({ ...links, folders: links.folders.filter((f) => f !== folder) })} />
          </div>)}
          <div className="mb-3 flex flex-wrap items-center gap-1">
            {views.map((v) => <button type="button" key={v} aria-pressed={v === view} onClick={() => setView(v)} title={v === 'recent' ? t('home.library.recentHint') : undefined}
              className="h-8 rounded-md px-3 text-body text-muted hover:bg-hover aria-pressed:bg-selected aria-pressed:text-accent">{t(`home.library.${v}`)}</button>)}
            <select aria-label={t('home.library.filter')} className={field + ' max-w-44'} value={draft} onChange={(e) => setDraft(e.target.value)}>
              <option value="">{t('home.library.allProjects')}</option>{drafts.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
            </select>
            <input type="search" value={search} onChange={(e) => setSearch(e.target.value)} className={field + ' min-w-52 flex-1 placeholder:text-muted'} placeholder={t('home.library.search')} aria-label={t('home.library.search')} />
          </div>
          {warnings.length ? <p role="alert" className="text-cap break-all text-warn">{warnings.join(' · ')}</p> : null}
          {error ? <div role="alert" className="flex flex-wrap items-center gap-3 break-all text-err-text">{error}<Btn onClick={() => setReload((v) => v + 1)}>{t('common.retry')}</Btn></div>
            : !shown ? <p role="status" className="py-6 text-center text-muted">{t('home.library.loading')}</p>
            : !shown.length ? <div className="flex flex-col items-center gap-3 py-14 text-muted">
              <FileVideo size={26} aria-hidden />
              {t(filtered ? 'home.library.empty' : 'home.library.start')}
              {filtered && <Btn onClick={() => { setView('all'); setSearch(''); setDraft(''); }}>{t('home.library.reset')}</Btn>}
            </div> : <p className="mb-1 text-cap text-muted">{t('home.library.matches', { n: shown.length })}</p>}
          <ul className="m-0 list-none divide-y divide-line p-0">
            {shown?.map((e) => {
              const detail = links?.details[e.path];
              return <li key={e.path} className="flex items-center gap-3 py-2">
                <button type="button" disabled={busy} className="min-w-0 flex-1 rounded-md px-2 py-1 text-left hover:bg-hover" onClick={() => setSelected(e)} title={e.path}>
                  <span className="block truncate font-semibold">{e.name}</span><span className="block truncate text-cap text-muted">{e.path}</span>
                  {detail ? <span className="block truncate text-cap text-muted">{[detail.collection, detail.tags, detail.note].filter(Boolean).join(' · ')}</span> : null}
                </button>
                {detail?.stars ? <span className="flex items-center gap-1 text-warn"><Star size={14} aria-hidden />{detail.stars}</span> : null}
                <span className="text-cap text-muted tabular-nums">{e.missing ? t('home.library.missing') : bytes(e.size)}</span>
                <Btn disabled={creating || busy || e.missing} onClick={() => onCreate(e.path)}>{t('home.library.new')}</Btn>
              </li>;
            })}
          </ul>
          {selected && links ? <Dialog title={t('home.library.personal')} onClose={() => { if (!busy) setSelected(undefined); }} className="w-[420px]">
            <form className="flex flex-col gap-3 overflow-y-auto p-4" onSubmit={(e) => {
              e.preventDefault();
              const fields = new FormData(e.currentTarget);
              const value = (name: string) => String(fields.get(name) ?? '').trim();
              void save({ ...links, details: { ...links.details, [selected.path]: { tags: value('tags'), stars: Number(value('stars')), collection: value('collection'), note: value('note') } } });
            }}>
              <div className="break-all"><strong>{selected.name}</strong><p className="m-0 text-cap text-muted">{selected.path}</p></div>
              {(['tags', 'collection', 'note'] as const).map((k) => <label key={k} className="flex flex-col gap-1">{t(`home.library.${k}`)}<input className={field} name={k} defaultValue={links.details[selected.path]?.[k]} maxLength={512} /></label>)}
              <label className="flex items-center justify-between">{t('home.library.stars')}
                <select name="stars" className={field} defaultValue={links.details[selected.path]?.stars ?? 0}>{[0, 1, 2, 3, 4, 5].map((n) => <option key={n} value={n}>{n || t('home.library.noStars')}</option>)}</select>
              </label>
              <strong>{t('home.library.used')}</strong>
              {selected.usedBy.length ? drafts.filter((d) => selected.usedBy.includes(d.id)).map((d) => <a key={d.id} className="truncate text-accent" href={`#/edit/${d.id}`}>{d.name}</a>) : <span className="text-muted">{t('home.library.unused')}</span>}
              <div className="flex flex-wrap justify-end gap-2">
                <Btn disabled={selected.missing} onClick={() => void call('app_reveal', { path: selected.path }).catch(fail)}>{t('home.pack.reveal')}</Btn>
                <Btn type="submit" tone="primary" disabled={busy}>{t('home.library.save')}</Btn>
              </div>
            </form>
          </Dialog> : null}
        </section>
      )}
    </>
  );
}
