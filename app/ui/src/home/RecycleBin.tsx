import React from 'react';
import { RotateCcw, Trash2, Video } from 'lucide-react';
import { useT } from '../i18n';
import { call, fileSrc, on, toError, type TrashedProject } from '../api';
import { useApp } from '../App';
import { bytes, when } from '../lib/format';
import { Btn, Dialog } from '../ui/kit';

export function RecycleBin() {
  const t = useT();
  const { toast } = useApp();
  const [list, setList] = React.useState<TrashedProject[] | null>(null);
  const [auto, setAuto] = React.useState(false);
  const [asking, setAsking] = React.useState<{ one?: TrashedProject; items: TrashedProject[] }>();
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState('');
  const [kept, setKept] = React.useState<string[]>([]);
  const request = React.useRef(0);
  const load = React.useCallback(async () => {
    const id = ++request.current;
    try {
      const rows = await call('project_trash_list');
      if (id === request.current) { setList(rows); setError(''); }
    } catch (e) {
      if (id === request.current) { setList(null); setError(toError(e).message); }
    }
  }, []);
  React.useEffect(() => {
    void load();
    const refresh = () => { setAsking(undefined); void load(); };
    addEventListener('yx-projects-changed', refresh);
    let active = true;
    void call('settings_get').then((s) => { if (active) setAuto(s.storage?.autoEmptyBin === true); }, (e) => toast(toError(e).message, true));
    const off = on('settings:changed', (s) => { active = false; setAuto(s.storage?.autoEmptyBin === true); });
    return () => { ++request.current; active = false; off(); removeEventListener('yx-projects-changed', refresh); };
  }, [load, toast]);
  const run = async (restore?: TrashedProject) => {
    if (busy || (!restore && !asking)) return;
    setBusy(true);
    setKept([]);
    setAsking(undefined);
    try {
      if (restore) {
        await call('project_restore', { id: restore.id });
        toast(t('home.trash.restored', { name: restore.name }));
      } else if (asking) {
        const result = await call('project_purge', { ids: asking.items.map((d) => d.id) });
        if (result.deleted.length) toast(t('home.trash.purged', { n: result.deleted.length, size: bytes(result.freed) }));
        setKept(result.kept.map((k) => t('home.trash.keptOne', { name: k.name, users: k.usedBy.join(t('home.trash.sep')) })));
      }
    } catch (e) { toast(toError(e).message, true); }
    finally { await load(); setBusy(false); }
  };
  const size = (rows: TrashedProject[]) => bytes(rows.reduce((n, d) => n + d.size, 0));
  return (
    <section aria-labelledby="bin-title" aria-busy={busy}>
      <div className="flex flex-wrap items-center gap-3 border-b border-line pb-3">
        <h1 id="bin-title" className="m-0 text-title font-semibold">{t('home.nav.trash')}</h1>
        {!!list?.length && <>
          <span className="text-muted tabular-nums">{t('home.trash.total', { n: list.length, size: size(list) })}</span>
          <Btn className="ml-auto" tone="danger" disabled={busy} onClick={() => setAsking({ items: list })}><Trash2 size={14} aria-hidden />{t('home.trash.emptyAll')}</Btn>
        </>}
      </div>
      <p className="my-3 text-muted">{t('home.trash.hint')} {auto ? t('home.trash.autoOn') : ''}</p>
      {kept.length > 0 && <div role="alert" className="my-3 break-all text-warn">{kept.map((message, i) => <p key={i}>{message}</p>)}</div>}
      {error ? <div role="alert" className="flex flex-wrap items-center gap-3 break-all text-err-text">{error}<Btn onClick={() => void load()}>{t('common.retry')}</Btn></div> :
        busy || !list ? <p role="status" className="text-muted">{t(busy ? 'home.trash.pending' : 'common.loading')}</p> :
        !list.length && <div className="flex flex-col items-center gap-3 py-16 text-muted"><Trash2 size={26} aria-hidden />{t('home.trash.empty')}</div>}
      <ul className="m-0 list-none divide-y divide-line p-0">
        {list?.map((d) => (
          <li key={d.id} data-trashed={d.name} className="flex items-center gap-3 py-2.5">
            <div className="grid aspect-video w-20 shrink-0 place-items-center overflow-hidden rounded-md bg-raised">
              {d.cover ? <img src={fileSrc(d.cover)} alt="" loading="lazy" className="h-full w-full object-contain" /> : <Video size={18} aria-hidden className="text-muted" />}
            </div>
            <div className="min-w-0 flex-1">
              <p className="m-0 truncate font-medium" title={d.name}>{d.name}</p>
              <p className="m-0 text-cap text-muted">{t('home.trash.deletedAt', { when: when(d.deletedAt) })}<span className="ml-3 tabular-nums">{t('home.trash.size', { size: bytes(d.size) })}</span></p>
            </div>
            <Btn disabled={busy} onClick={() => void run(d)}><RotateCcw size={14} aria-hidden />{t('home.trash.restore')}</Btn>
            <Btn disabled={busy} tone="quiet" aria-label={t('home.trash.purgeLabel', { name: d.name })} onClick={() => setAsking({ one: d, items: [d] })}><Trash2 size={14} aria-hidden />{t('home.trash.purge')}</Btn>
          </li>
        ))}
      </ul>
      {asking && (
        <Dialog title={asking.one ? t('home.trash.purge') : t('home.trash.askAll')} onClose={() => setAsking(undefined)} className="w-[440px]">
          <div className="flex min-h-0 flex-col gap-2 overflow-y-auto p-4">
            {asking.one && <strong className="break-all">{t('home.trash.askOne', { name: asking.one.name })}</strong>}
            <p className="m-0 text-fg">{asking.one ? t('home.trash.askOneBody', { size: bytes(asking.one.size) }) : t('home.trash.askAllBody', { n: asking.items.length, size: size(asking.items) })}</p>
            {!asking.one && <ul className="m-0 max-h-36 shrink-0 list-none overflow-y-auto bg-well p-2">{asking.items.map((d) => <li key={d.id} className="break-all">{d.name}</li>)}</ul>}
            <p className="m-0 text-cap text-muted">{t('home.trash.onlyOwn')}</p>
          </div>
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn data-autofocus onClick={() => setAsking(undefined)}>{t('common.cancel')}</Btn>
            <Btn tone="danger" onClick={() => void run()}>{asking.one ? t('home.trash.purge') : t('home.trash.emptyAll')}</Btn>
          </div>
        </Dialog>
      )}
    </section>
  );
}
