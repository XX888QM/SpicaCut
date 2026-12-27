import React from 'react';
import { FolderInput } from 'lucide-react';
import { call, toError, type StorageInfo } from '../api';
import { useT } from '../i18n';
import { Btn, Dialog } from '../ui/kit';
import { bytes } from '../lib/format';

export function StorageLocation() {
  const t = useT();
  const [info, setInfo] = React.useState<StorageInfo>();
  const [home, setHome] = React.useState<string | null>(null);
  const [moving, setMoving] = React.useState(false);
  const [message, setMessage] = React.useState('');
  const fail = (e: unknown) => setMessage(toError(e).message);
  const load = () => call('storage_info').then(setInfo, fail);
  React.useEffect(() => { void load(); }, []);
  const move = async () => {
    if (!home || moving) return;
    setMoving(true);
    try {
      const r = await call('storage_move', { home });
      setMessage(r.left.length ? t('settings.location.left', { n: r.left.length }) : t('settings.location.done', { n: r.drafts, size: bytes(r.bytes) }));
      dispatchEvent(new Event('yx-projects-moved'));
      await load();
    } catch (e) { fail(e); }
    finally { setMoving(false); setHome(null); }
  };
  return (
    <section data-testid="project-location" className="mb-5 rounded-lg bg-raised px-4 py-3">
      <div className="flex items-center gap-4">
        <div className="min-w-0 flex-1">
          <strong>{t('settings.location.title')}</strong>
          <p className="m-0 mt-1 text-cap break-all text-muted">{info?.projectsDir}</p>
          {info?.free != null && info.total != null ? <span className="text-cap text-muted tabular-nums">{t('settings.location.free', { free: bytes(info.free), total: bytes(info.total) })}</span> : null}
        </div>
        {location.hash.startsWith('#/edit/') ? <span className="max-w-36 text-cap text-muted">{t('settings.location.editor')}</span> :
          <Btn disabled={!info || moving} onClick={() => void call('dialog_pick_folder').then(setHome, fail)}><FolderInput size={14} aria-hidden />{t('settings.location.change')}</Btn>}
      </div>
      {info ? <details className="mt-2 text-cap">
        <summary className="cursor-pointer py-1">{t('settings.location.list', { n: info.drafts.length })}</summary>
        <ul className="m-0 max-h-44 list-none overflow-y-auto p-0 text-muted">
          {info.drafts.map((d) => <li key={d.id} className="flex justify-between gap-2 py-1"><span className="truncate" title={d.name}>{d.name}</span><span className="shrink-0 tabular-nums">{bytes(d.size)}</span></li>)}
          <li className="flex justify-between py-1"><span>{t('settings.location.trash')}</span>{bytes(info.trash)}</li>
        </ul>
      </details> : null}
      {message ? <p role="status" className="mb-0 text-cap break-all">{message}</p> : null}
      {home ? <Dialog title={t('settings.location.ask')} onClose={() => { if (!moving) setHome(null); }} className="w-[440px]">
        <div className="p-4">
          <p className="mt-0 break-all">{home}</p>
          <p className="text-muted">{t('settings.location.warn')}</p>
          <div className="flex justify-end gap-2">
            <Btn disabled={moving} onClick={() => setHome(null)}>{t('common.cancel')}</Btn>
            <Btn disabled={moving} tone="primary" onClick={() => void move()}>{t(moving ? 'settings.location.moving' : 'settings.location.move')}</Btn>
          </div>
        </div>
      </Dialog> : null}
    </section>
  );
}
